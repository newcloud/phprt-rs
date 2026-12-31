//! 构建统计：写进批次日志目录，给 phprt-logview 和事后分析用。
//!
//! - `steps.tsv`：每条命令一行（表头见 [`STEPS_HEADER`]）。CPU 时间和最大 RSS 用 `wait4` 取，
//!   包含整棵已回收的子进程树；`CPU ÷ 墙钟` 就是这一步平均用了几个核。
//! - `system.tsv`：构建期间每秒一行整机 CPU 忙碌率、已用内存、在跑节点数（表头见
//!   [`SYSTEM_HEADER`]）。
//!
//! 统计写不进去时不影响构建，静默跳过。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const STEPS_FILE: &str = "steps.tsv";
const SYSTEM_FILE: &str = "system.tsv";
const STEPS_HEADER: &str = "node\tstep\tstart_s\twall_s\tuser_s\tsys_s\tmax_rss_mb\texit\n";
const SYSTEM_HEADER: &str = "time_s\tcpu_busy_pct\tmem_used_mb\tnodes_running\n";

/// 一次 `run_with` 的统计，跟着调用链往下传（不放全局：同一进程里可能同时有几次
/// `run_with`，比如测试）。Drop 时停掉采样线程。
pub(crate) struct Stats {
    dir: Option<PathBuf>,
    epoch: Instant,
    lock: Mutex<()>,
    running: Arc<AtomicUsize>,
    stop: Option<Arc<AtomicBool>>,
}

impl Drop for Stats {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Stats {
    /// `dir` 为 None 时什么都不写。同一批次可能有多次 `run_with`（比如 runtime-lib 和产品），
    /// 文件追加写，只有新建时写表头。
    pub(crate) fn start(dir: Option<&Path>, sample_system: bool) -> Stats {
        let mut stats = Stats {
            dir: None,
            epoch: Instant::now(),
            lock: Mutex::new(()),
            running: Arc::new(AtomicUsize::new(0)),
            stop: None,
        };
        let Some(dir) = dir else {
            return stats;
        };
        if fs::create_dir_all(dir).is_err() {
            return stats;
        }
        let steps = dir.join(STEPS_FILE);
        if !steps.exists() {
            let _ = fs::write(&steps, STEPS_HEADER);
        }
        stats.dir = Some(dir.to_path_buf());
        if sample_system {
            let stop = Arc::new(AtomicBool::new(false));
            start_sampler(
                dir.join(SYSTEM_FILE),
                stats.epoch,
                stats.running.clone(),
                stop.clone(),
            );
            stats.stop = Some(stop);
        }
        stats
    }

    /// 节点运行期间计数（`system.tsv` 的在跑节点数）。
    pub(crate) fn node(&self) -> NodeRunning {
        self.running.fetch_add(1, Ordering::Relaxed);
        NodeRunning(self.running.clone())
    }

    /// 运行命令并记一行 `steps.tsv`。没有开统计时等同 `command.status()`。
    pub(crate) fn run_command(
        &self,
        command: &mut Command,
        node: &str,
        step: &str,
    ) -> std::io::Result<ExitStatus> {
        let Some(dir) = &self.dir else {
            return command.status();
        };
        let started = Instant::now();
        let child = command.spawn()?;
        let (status, usage) = wait_with_usage(child.id() as libc::pid_t)?;
        let line = format!(
            "{}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{}\t{}\n",
            node.replace(['\t', '\n'], " "),
            step.replace(['\t', '\n'], " "),
            started.duration_since(self.epoch).as_secs_f64(),
            started.elapsed().as_secs_f64(),
            timeval(usage.ru_utime),
            timeval(usage.ru_stime),
            usage.ru_maxrss / 1024,
            status.code().unwrap_or(-1),
        );
        let _held = self.lock.lock().unwrap();
        if let Ok(mut file) = OpenOptions::new().append(true).open(dir.join(STEPS_FILE)) {
            let _ = file.write_all(line.as_bytes());
        }
        Ok(status)
    }
}

pub(crate) struct NodeRunning(Arc<AtomicUsize>);

impl Drop for NodeRunning {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn wait_with_usage(pid: libc::pid_t) -> std::io::Result<(ExitStatus, libc::rusage)> {
    use std::os::unix::process::ExitStatusExt;
    let mut raw = 0;
    // SAFETY: rusage 是纯数据结构，全零是合法初值；wait4 只写这两个出参。
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: pid 是刚 spawn 的子进程，只在这里回收一次。
        let r = unsafe { libc::wait4(pid, &mut raw, 0, &mut usage) };
        if r == pid {
            return Ok((ExitStatus::from_raw(raw), usage));
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

fn timeval(t: libc::timeval) -> f64 {
    t.tv_sec as f64 + t.tv_usec as f64 / 1e6
}

fn start_sampler(path: PathBuf, epoch: Instant, running: Arc<AtomicUsize>, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let new = !path.exists();
        let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
            return;
        };
        if new {
            let _ = file.write_all(SYSTEM_HEADER.as_bytes());
        }
        let mut prev = read_cpu();
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(1));
            let now = read_cpu();
            let busy = match (prev, now) {
                (Some((t0, i0)), Some((t1, i1))) if t1 > t0 => {
                    100.0 * (1.0 - (i1 - i0) as f64 / (t1 - t0) as f64)
                }
                _ => 0.0,
            };
            prev = now;
            let _ = writeln!(
                file,
                "{:.0}\t{:.0}\t{}\t{}",
                epoch.elapsed().as_secs_f64(),
                busy,
                mem_used_mb().unwrap_or(0),
                running.load(Ordering::Relaxed)
            );
        }
    });
}

/// `/proc/stat` 第一行：(总时间片, 空闲时间片)，空闲含 iowait。
fn read_cpu() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let fields: Vec<u64> = text
        .lines()
        .next()?
        .split_whitespace()
        .skip(1)
        .filter_map(|x| x.parse().ok())
        .collect();
    let idle = fields.get(3)? + fields.get(4).copied().unwrap_or(0);
    Some((fields.iter().sum(), idle))
}

/// 已用内存 = MemTotal - MemAvailable（不含可回收的页缓存）。
fn mem_used_mb() -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let get = |key: &str| -> Option<u64> {
        text.lines()
            .find(|line| line.starts_with(key))?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    };
    Some((get("MemTotal:")? - get("MemAvailable:")?) / 1024)
}
