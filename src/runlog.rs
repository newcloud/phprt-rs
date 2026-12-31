//! 批次日志：每次会产生构建日志的运行（install / build / update / add / remove）
//! 都把全部日志收进一个目录，一个任务一个目录。
//!
//! 目录在 `<build-dir>/logs/` 下：`build-dir` 按 `phprt.toml` 的 `local_build_dir` /
//! `global_build_dir`（以及 `--build-dir`）确定，默认 `.phprt/build`。环境变量
//! `PHPRT_LOG_ROOT` 可覆盖这个根。批次目录的默认名是 `<命令行哈希前 8 位>-<时间>`，
//! 任务名就是命令行本身；`--log-batch <名字>` 时目录和任务名都用 `<名字>`。
//! 开了批次后：
//!
//! - 本次 stdout / stderr 由 tee 同时写进 `console.log`，子进程的输出也经过它；
//! - 各节点的构建日志写进同一目录，文件名规则不变（见 `build::step_log`）；
//! - `batch.json` 记录任务名、命令行、起止时间和退出码，退出时补全。
//!
//! `phprt-logview`（`crates/logview`）只盯这个根目录。`--image` 转发时宿主把批次
//! 目录挂进容器、用 `PHPRT_LOG_DIR` 告诉容器里的 phprt；容器只写构建日志，
//! console 由宿主 tee（容器输出会流经宿主的 stderr）。

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use sha2::Digest;

/// 根目录覆盖：不用 `<build-dir>/logs` 时设置。
pub const ENV_ROOT: &str = "PHPRT_LOG_ROOT";
/// 直接指定批次目录；`--image` 转发时宿主把它传进容器，容器里的日志写进宿主开的批次。
pub const ENV_DIR: &str = "PHPRT_LOG_DIR";
/// 设为 `0` 时不 tee console；宿主转发到容器时设置，容器输出已经流经宿主的 tee。
pub const ENV_CONSOLE: &str = "PHPRT_LOG_CONSOLE";
/// console 输出的 tee 目标。
pub const CONSOLE: &str = "console.log";
/// 批次元数据。
pub const META: &str = "batch.json";

/// tee 每次读取的字节数。
const CHUNK: usize = 64 * 1024;
/// 收尾时等 pump 读完的最长时间；子进程都已退出时立刻读到 EOF。
const DRAIN: Duration = Duration::from_secs(1);

const RUNNING: &str = "running";
const OK: &str = "ok";
const FAILED: &str = "failed";

/// `batch.json` 的内容；退出时补上 `end` / `status` / `exit_code`。
#[derive(Debug, Clone, Serialize)]
pub struct Meta {
    /// 任务名：`--log-batch` 的值，没传时是命令行本身。
    pub name: String,
    pub argv: Vec<String>,
    pub pid: u32,
    /// 开始时间，Unix 秒。
    pub start: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
    /// `running` / `ok` / `failed`。
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// 批次目录的绝对路径。
    pub dir: String,
}

struct Batch {
    dir: PathBuf,
    meta: Meta,
    /// 收尾时取出来停掉；停过就是 None。
    tee: Mutex<Option<Tee>>,
}

static BATCH: OnceLock<Batch> = OnceLock::new();

/// 根目录：`PHPRT_LOG_ROOT` 优先，否则用调用方给的 `<build-dir>/logs`。
fn root_from(env_root: Option<PathBuf>, default_root: PathBuf) -> PathBuf {
    env_root.unwrap_or(default_root)
}

fn root(default_root: PathBuf) -> PathBuf {
    let env_root = std::env::var_os(ENV_ROOT)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    root_from(env_root, default_root)
}

/// 批次名只能是一个目录名：非空，不是 `.` / `..`，不含路径分隔符和控制字符。
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

/// 开始一个批次：建目录、写 `batch.json`、开始 tee。一个进程只开一个批次。
///
/// `name` 是 `--log-batch` 的值；没传时任务名是命令行本身（`argv[1..]`），
/// 目录名是 `<命令行哈希前 8 位>-<时间>`。
pub fn start(name: Option<&str>, argv: &[String], default_root: PathBuf) -> Result<()> {
    if BATCH.get().is_some() {
        return Ok(());
    }
    let args = argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
    let (name, dir_name) = match name {
        Some(name) => {
            if !valid_name(name) {
                bail!("--log-batch 只能是一个目录名（非空、不含 /）：{name:?}");
            }
            (name.to_owned(), name.to_owned())
        }
        None => (
            args.clone(),
            format!("{}-{}", short_hash(&args), timestamp()),
        ),
    };
    let dir = match std::env::var_os(ENV_DIR).filter(|value| !value.is_empty()) {
        // 宿主转发进容器时直接指定；目录已由宿主建好。
        Some(dir) => PathBuf::from(dir),
        None => root(default_root).join(&dir_name),
    };
    fs::create_dir_all(&dir).with_context(|| format!("建不了批次日志目录 {}", dir.display()))?;
    // 绝对路径：batch.json、错误信息里的「日志:」和容器挂载都用它。
    let dir =
        fs::canonicalize(&dir).with_context(|| format!("读不到批次日志目录 {}", dir.display()))?;
    let meta = Meta {
        name,
        argv: argv.to_vec(),
        pid: std::process::id(),
        start: now(),
        end: None,
        status: RUNNING,
        exit_code: None,
        dir: dir.display().to_string(),
    };
    write_meta(&dir, &meta)?;
    let tee = if console_enabled() {
        Tee::start(&dir.join(CONSOLE))?
    } else {
        Tee::attached()
    };
    let _ = BATCH.set(Batch {
        dir,
        meta,
        tee: Mutex::new(Some(tee)),
    });
    Ok(())
}

/// 当前批次的目录；没开 `--log-batch` 时为 None。
pub fn dir() -> Option<&'static Path> {
    BATCH.get().map(|batch| batch.dir.as_path())
}

/// 结束批次：还原 stdio、等 `console.log` 写完、补上退出状态。
/// 没开批次时什么都不做；进程退出前必须调用，否则 `batch.json` 一直是 `running`。
pub fn finish(exit_code: i32) {
    let Some(batch) = BATCH.get() else {
        return;
    };
    let tee = batch.tee.lock().ok().and_then(|mut tee| tee.take());
    if let Some(tee) = tee {
        tee.stop();
    }
    let mut meta = batch.meta.clone();
    meta.end = Some(now());
    meta.status = if exit_code == 0 { OK } else { FAILED };
    meta.exit_code = Some(exit_code);
    // 进程正在退出，写不了也只能忽略。
    let _ = write_meta(&batch.dir, &meta);
}

fn console_enabled() -> bool {
    std::env::var(ENV_CONSOLE).as_deref() != Ok("0")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|passed| passed.as_secs())
        .unwrap_or(0)
}

/// 命令行的 SHA-256 前 8 位，做默认目录名。
fn short_hash(text: &str) -> String {
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 本地时间 `YYYYmmdd-HHMMSS`，做默认目录名。
fn timestamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

fn write_meta(dir: &Path, meta: &Meta) -> Result<()> {
    let path = dir.join(META);
    // 先写临时文件再改名：查看器任何时候读到的都是完整 JSON。
    let tmp = dir.join(format!("{META}.tmp"));
    let text = serde_json::to_vec_pretty(meta)?;
    fs::write(&tmp, text).with_context(|| format!("写不了 {}", path.display()))?;
    fs::rename(&tmp, &path).with_context(|| format!("写不了 {}", path.display()))
}

/// stdout / stderr 的 tee：把 fd 1、2 换成管道，pump 线程把收到的字节同时写进
/// 日志文件和原来的目标（终端、agent 的管道）。收尾时换回原 fd，pump 读到 EOF 后结束。
struct Tee {
    /// 原来的 fd 1 / 2 的副本，收尾时用 dup2 换回去。
    restore: Vec<OwnedFd>,
    /// 每个 pump 线程结束时发信号。
    done: Vec<Receiver<()>>,
}

impl Tee {
    fn start(log: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(log)
            .with_context(|| format!("写不了 {}", log.display()))?;
        let mut restore = Vec::new();
        let mut done = Vec::new();
        for fd in [1, 2] {
            // F_DUPFD_CLOEXEC：副本不给子进程，子进程只需要继承换过的 fd 本身。
            let original = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
            if original < 0 {
                bail!("复制 fd {fd} 失败: {}", std::io::Error::last_os_error());
            }
            let original = unsafe { OwnedFd::from_raw_fd(original) };
            let mut fds = [0; 2];
            if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                bail!("建不了 tee 管道: {}", std::io::Error::last_os_error());
            }
            let read = unsafe { OwnedFd::from_raw_fd(fds[0]) };
            let write = unsafe { OwnedFd::from_raw_fd(fds[1]) };
            // dup2 换掉 fd 本身；换过后它不再 CLOEXEC，子进程照常继承。
            if unsafe { libc::dup2(write.as_raw_fd(), fd) } < 0 {
                bail!("替换 fd {fd} 失败: {}", std::io::Error::last_os_error());
            }
            drop(write);
            let restore_fd = original
                .try_clone()
                .with_context(|| format!("复制 fd {fd} 失败"))?;
            let forward = File::from(original);
            let log = file.try_clone()?;
            let (sent, received) = mpsc::channel();
            thread::Builder::new()
                .name("phprt-log-tee".to_owned())
                .spawn(move || pump(File::from(read), log, forward, sent))
                .context("起不了 tee 线程")?;
            restore.push(restore_fd);
            done.push(received);
        }
        Ok(Self { restore, done })
    }

    /// 不 tee：`--image` 转发后的容器里，console 由宿主记录。
    fn attached() -> Self {
        Self {
            restore: Vec::new(),
            done: Vec::new(),
        }
    }

    /// 还原 stdio 并等 pump 读完；子进程都已退出时管道立刻 EOF。
    fn stop(self) {
        let Self { restore, done } = self;
        // Rust 的 stdout 按行缓冲，没换行的尾巴还在缓冲里，先送进管道再换回 fd。
        let _ = std::io::stdout().flush();
        for (index, original) in restore.iter().enumerate() {
            unsafe {
                libc::dup2(original.as_raw_fd(), index as i32 + 1);
            }
        }
        drop(restore);
        for done in done {
            let _ = done.recv_timeout(DRAIN);
        }
    }
}

/// 把读到的字节同时写进日志文件和原来的输出目标；读端关闭后通知 `done`。
/// 原目标写不了（如 agent 已关掉读端）不影响日志文件。
fn pump(
    mut input: impl Read,
    mut log: impl Write,
    mut forward: impl Write,
    done: mpsc::Sender<()>,
) {
    let mut buf = [0u8; CHUNK];
    while let Ok(n) = input.read(&mut buf)
        && n > 0
    {
        let _ = forward.write_all(&buf[..n]);
        let _ = log.write_all(&buf[..n]);
    }
    let _ = log.flush();
    let _ = done.send(());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn batch_name_must_be_a_single_directory() {
        assert!(valid_name("phptestredis"));
        assert!(valid_name("php 8.5"));
        assert!(valid_name("中文批次"));
        for bad in ["", ".", "..", "a/b", "a\\b", "a\nb"] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn root_prefers_env_over_build_logs() {
        let default = PathBuf::from("/p/.phprt/build/logs");
        assert_eq!(
            root_from(Some(PathBuf::from("/tmp/logs")), default.clone()),
            PathBuf::from("/tmp/logs")
        );
        assert_eq!(root_from(None, default.clone()), default);
    }

    #[test]
    fn default_dir_name_is_hash_of_args_plus_time() {
        assert_eq!(short_hash("install php@8.5").len(), 8);
        assert_ne!(short_hash("install php@8.5"), short_hash("install php@8.6"));
        assert_eq!(short_hash("install php@8.5"), short_hash("install php@8.5"));
        let stamp = timestamp();
        assert_eq!(stamp.len(), 15, "{stamp}");
        assert_eq!(&stamp[8..9], "-", "{stamp}");
    }

    #[test]
    fn pump_writes_log_and_forward_then_signals_done() {
        let mut log = Vec::new();
        let mut forward = Vec::new();
        let (sent, received) = mpsc::channel();
        pump(
            Cursor::new(b"hello\n".to_vec()),
            &mut log,
            &mut forward,
            sent,
        );
        assert_eq!(log, b"hello\n");
        assert_eq!(forward, b"hello\n");
        assert!(received.try_recv().is_ok());
    }

    #[test]
    fn pump_keeps_logging_when_forward_target_fails() {
        // agent 已关掉读端时原目标写不了，日志文件照常写，线程照常结束。
        let mut log = Vec::new();
        let (sent, received) = mpsc::channel();
        pump(
            Cursor::new(b"still logged\n".to_vec()),
            &mut log,
            FailingSink,
            sent,
        );
        assert_eq!(log, b"still logged\n");
        assert!(received.try_recv().is_ok());
    }

    /// 写了就报错的输出目标。
    struct FailingSink;
    impl Write for FailingSink {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from_raw_os_error(libc::EBADF))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::from_raw_os_error(libc::EBADF))
        }
    }
}
