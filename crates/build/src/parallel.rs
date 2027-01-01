//! 分层并发：节点按依赖并发构建，整机编译任务总数由一个共享 make jobserver 限制。
//!
//! - 节点就绪（`after` 全部完成）即可启动，同时最多 [`Tier::nodes`] 个；产品节点
//!   （`exclusive`）独占：别的节点都结束才开始，它在跑时不启动别的节点。
//! - 启动次序：本节点耗时 + 后面最长链长的先跑（关键链优先），耗时取上次记录。
//! - 编译闸门：同时最多 [`Tier::make_slots`] 个非产品节点处在 make / build 命令里，
//!   等待者按关键链长短排队；configure / install 等不受限。
//! - 让核（[`Tier::serial_reserve`]）：configure / phpize 运行期间扣 1 个令牌，make 降到 nice 10。

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::{Ctx, Handler, Outcome, Step, Summary, Tier, run_step};
use anyhow::{Context, Result, bail};

/// 没有上次记录的节点按 10 秒估。
const DEFAULT_SECS: u64 = 10;

/// 本次运行的令牌池：`run` 开始时建，结束时清掉（fifo 文件一起删）。
static POOL: Mutex<Option<Arc<Pool>>> = Mutex::new(None);

fn pool() -> Option<Arc<Pool>> {
    POOL.lock().unwrap().clone()
}

/// 共享 jobserver 的两种形式：匿名管道（所有 make 都认）和命名 fifo（make 4.4+、ninja 1.13+ 认）。
enum Pool {
    Pipe(jobserver::Client),
    Fifo { path: PathBuf, file: File },
}

impl Pool {
    /// 每个加入的 make 自带一个免费令牌，同时最多 `make_slots` 个 make（产品独占时只有 1 个），
    /// 所以放 `parallel - make_slots` 个令牌，总并发不超过 `parallel`。
    fn new(kind: &crate::Jobserver, parallel: usize, tier: Tier) -> Result<Self> {
        let tokens = parallel.saturating_sub(tier.make_slots).max(1);
        match kind {
            crate::Jobserver::Pipe => Ok(Pool::Pipe(
                jobserver::Client::new(tokens).context("建不了 make jobserver")?,
            )),
            crate::Jobserver::Fifo { dir } => {
                fs::create_dir_all(dir).with_context(|| format!("建不了 {}", dir.display()))?;
                let path = dir.join(format!("{}.fifo", fifo_hash(dir)));
                let _ = fs::remove_file(&path);
                let c_path = std::ffi::CString::new(path.as_os_str().as_bytes())
                    .context("fifo 路径里有 NUL")?;
                // SAFETY: c_path 是以 NUL 结尾的合法路径。
                if unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) } != 0 {
                    return Err(std::io::Error::last_os_error())
                        .with_context(|| format!("建不了 jobserver fifo {}", path.display()));
                }
                // 读写方式打开：自己一直持有一端，fifo 里的令牌不会因为没有读者 / 写者丢掉，
                // 读也不会遇到 EOF。
                let mut file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&path)
                    .with_context(|| format!("打不开 jobserver fifo {}", path.display()))?;
                file.write_all(&vec![b'+'; tokens])
                    .context("往 jobserver fifo 写令牌失败")?;
                Ok(Pool::Fifo { path, file })
            }
        }
    }

    /// 子进程环境：`MAKEFLAGS` / `MFLAGS` / `CARGO_MAKEFLAGS` 换成这个池；管道形式还要继承 fd。
    fn configure(&self, command: &mut std::process::Command) {
        match self {
            Pool::Pipe(client) => client.configure_make(command),
            Pool::Fifo { path, .. } => {
                let value = format!("-j --jobserver-auth=fifo:{}", path.display());
                for key in ["MAKEFLAGS", "MFLAGS", "CARGO_MAKEFLAGS"] {
                    command.env(key, &value);
                }
            }
        }
    }

    /// 阻塞地拿一个令牌。
    fn acquire(&self) -> std::io::Result<()> {
        match self {
            Pool::Pipe(client) => client.acquire_raw(),
            Pool::Fifo { file, .. } => {
                let mut byte = [0u8; 1];
                (&*file).read_exact(&mut byte)
            }
        }
    }

    fn release(&self) -> std::io::Result<()> {
        match self {
            Pool::Pipe(client) => client.release_raw(),
            Pool::Fifo { file, .. } => (&*file).write_all(b"+"),
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        if let Pool::Fifo { path, .. } = self {
            let _ = fs::remove_file(&*path);
        }
    }
}

/// fifo 文件名：进程号 + 纳秒时间 + 目录的 sha256 前 16 位，只用于本次运行。
fn fifo_hash(dir: &Path) -> String {
    use sha2::Digest;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let text = format!("{}\n{nanos}\n{}", std::process::id(), dir.display());
    let digest = sha2::Sha256::digest(text.as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// 关键链长度：本节点耗时 + 依赖它的节点里最长的那条。
/// 产品独占：实际要等所有不依赖它的节点结束，按这些节点都是它的前置算。
fn chain_rank(steps: &[Step], times: &BTreeMap<String, u64>) -> Vec<u64> {
    let n = steps.len();
    let dur: Vec<u64> = steps
        .iter()
        .map(|step| times.get(&step.tag).copied().unwrap_or(DEFAULT_SECS).max(1))
        .collect();
    let mut after: Vec<Vec<usize>> = steps
        .iter()
        .map(|step| step.after.iter().copied().filter(|&d| d < n).collect())
        .collect();
    for x in (0..n).filter(|&i| steps[i].exclusive) {
        let mut below = vec![false; n];
        below[x] = true;
        // 依赖产品的节点在 plan 顺序里都排在产品之后。
        for i in x + 1..n {
            if after[i].iter().any(|&d| below[d]) {
                below[i] = true;
            }
        }
        after[x] = (0..n).filter(|&i| !below[i]).collect();
    }
    let mut rank = dur.clone();
    // 反复松弛直到稳定；节点数是几百个，代价可以忽略。
    for _ in 0..n {
        let mut changed = false;
        for i in 0..n {
            for &d in &after[i] {
                let want = dur[d] + rank[i];
                if want > rank[d] {
                    rank[d] = want;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    rank
}

/// 编译闸门和让核的运行期状态：一次 `run` 设置一次。
struct Control {
    tier: Tier,
    /// `--parallel`；份额 = parallel / make_slots。
    parallel: usize,
    rank: Vec<u64>,
    /// 正在 make 的节点数、等待者（步骤下标）。
    gate: Mutex<(usize, Vec<usize>)>,
    cond: Condvar,
}

static CONTROL: Mutex<Option<Arc<Control>>> = Mutex::new(None);

fn control() -> Option<Arc<Control>> {
    CONTROL.lock().unwrap().clone()
}

/// 一条命令运行期间持有的资源：结束时让出 make 名额、还回扣下的令牌。
pub(crate) struct CommandGuard {
    gate: Option<Arc<Control>>,
    reserve: Option<Arc<AtomicBool>>,
    /// 走份额时替编译工具拿着的令牌，命令结束还回。
    share: Option<(Arc<Pool>, usize)>,
}

impl Drop for CommandGuard {
    fn drop(&mut self) {
        if let Some(control) = self.gate.take() {
            control.gate.lock().unwrap().0 -= 1;
            control.cond.notify_all();
        }
        if let Some(done) = self.reserve.take() {
            done.store(true, Ordering::Relaxed);
        }
        if let Some((pool, held)) = self.share.take() {
            for _ in 0..held {
                let _ = pool.release();
            }
        }
    }
}

fn is_make(label: &str) -> bool {
    matches!(label, "make" | "build")
}

/// 走份额时的份额：编译步骤、工具不认当前池、写了 `fallback_arg` 才有。份额 = parallel / make_slots，
/// 不超过池里的令牌数 + 1。
fn fallback_share(
    use_: &crate::JobserverUse,
    joins: bool,
    make: bool,
    control: &Control,
) -> Option<usize> {
    if joins || !make || use_.fallback_arg.is_none() {
        return None;
    }
    let tokens = control
        .parallel
        .saturating_sub(control.tier.make_slots)
        .max(1);
    Some(share_of(control.parallel, control.tier).min(tokens + 1))
}

/// 份额：`parallel / make_slots`，最少 1。
pub(crate) fn share_of(parallel: usize, tier: Tier) -> usize {
    (parallel / tier.make_slots.max(1)).max(1)
}

/// 走份额时命令要追加的参数（`{share}` 换成份额）；不走份额时 None。
pub(crate) fn fallback_arg(step: &Step, label: &str) -> Option<String> {
    let (pool, control) = (pool()?, control()?);
    let joins = match &*pool {
        Pool::Pipe(_) => step.jobserver.pipe,
        Pool::Fifo { .. } => step.jobserver.fifo,
    };
    let share = fallback_share(&step.jobserver, joins, is_make(label), &control)?;
    let template = step.jobserver.fallback_arg.as_deref()?;
    Some(template.replace("{share}", &share.to_string()))
}

fn is_serial(label: &str) -> bool {
    matches!(label, "configure" | "phpize")
}

/// 命令开始前调用：接上 jobserver，按档位过编译闸门、给单线程步骤让核。
/// 串行构建时什么都不做。
pub(crate) fn before_command(
    step: &Step,
    index: usize,
    label: &str,
    command: &mut std::process::Command,
) -> CommandGuard {
    let mut guard = CommandGuard {
        gate: None,
        reserve: None,
        share: None,
    };
    let (Some(pool), Some(control)) = (pool(), control()) else {
        return guard;
    };
    // 覆盖 step.env 里的 MAKEFLAGS=-jN；cmake 的并行度交给 make / ninja 的 jobserver。
    command.env_remove("CMAKE_BUILD_PARALLEL_LEVEL");
    let joins = match &*pool {
        Pool::Pipe(_) => step.jobserver.pipe,
        Pool::Fifo { .. } => step.jobserver.fifo,
    };
    let share = fallback_share(&step.jobserver, joins, is_make(label), &control);
    if share.is_some() {
        // 编译工具不认这个池：不传池参数（免得它打警告），按份额跑。
        for key in ["MAKEFLAGS", "MFLAGS", "CARGO_MAKEFLAGS"] {
            command.env_remove(key);
        }
    } else {
        pool.configure(command);
    }
    if is_make(label) && !step.exclusive {
        enter_gate(&control, index);
        guard.gate = Some(control.clone());
    }
    if let Some(share) = share {
        // 节点自己占一个名额（和 make 自带的免费令牌一样），再从池里拿 份额 - 1 个。
        let mut held = 0;
        for _ in 1..share {
            if pool.acquire().is_err() {
                break;
            }
            held += 1;
        }
        guard.share = Some((pool.clone(), held));
    }
    if control.tier.serial_reserve {
        if is_make(label) {
            use std::os::unix::process::CommandExt;
            // SAFETY: pre_exec 里只调用 async-signal-safe 的 setpriority。
            unsafe {
                command.pre_exec(|| {
                    libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                    Ok(())
                });
            }
        } else if is_serial(label) {
            guard.reserve = Some(hold_token(pool));
        }
    }
    guard
}

fn enter_gate(control: &Control, index: usize) {
    let mut state = control.gate.lock().unwrap();
    state.1.push(index);
    loop {
        let best = state.1.iter().copied().max_by_key(|&i| {
            (
                control.rank.get(i).copied().unwrap_or(0),
                std::cmp::Reverse(i),
            )
        });
        if state.0 < control.tier.make_slots && best == Some(index) {
            state.1.retain(|&i| i != index);
            state.0 += 1;
            control.cond.notify_all();
            return;
        }
        state = control.cond.wait(state).unwrap();
    }
}

/// 从池里扣 1 个令牌直到 `done`。jobserver 0.1.35 对 `Client::new` 建的匿名 pipe
/// 不支持 `try_acquire`（`unix.rs` 第 293～300 行返回 Unsupported），所以起线程阻塞地拿；
/// 令牌都在 make 手里时要等某个编译结束才拿得到，拿到时命令已结束就立刻还回。
fn hold_token(pool: Arc<Pool>) -> Arc<AtomicBool> {
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    std::thread::spawn(move || {
        if pool.acquire().is_err() {
            return;
        }
        while !flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = pool.release();
    });
    done
}

/// 分层并发执行。一个节点失败后不再启动新节点，等正在跑的结束后返回第一个错误。
pub(crate) fn run(
    steps: &[Step],
    ctx: Ctx<'_>,
    handler: Option<&dyn Handler>,
    parallel: usize,
    tier: Tier,
    times: &BTreeMap<String, u64>,
    jobserver: &crate::Jobserver,
) -> Result<Summary> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Waiting,
        Running,
        Done,
    }
    *POOL.lock().unwrap() = Some(Arc::new(Pool::new(jobserver, parallel, tier)?));
    let rank = chain_rank(steps, times);
    let mut order: Vec<usize> = (0..steps.len()).collect();
    order.sort_by(|a, b| rank[*b].cmp(&rank[*a]).then(a.cmp(b)));
    *CONTROL.lock().unwrap() = Some(Arc::new(Control {
        tier,
        parallel,
        rank,
        gate: Mutex::new((0, Vec::new())),
        cond: Condvar::new(),
    }));

    let mut state = vec![State::Waiting; steps.len()];
    let mut started: Vec<Option<Instant>> = vec![None; steps.len()];
    let mut summary = Summary::default();
    let mut first_err: Option<anyhow::Error> = None;
    let (tx, rx) = mpsc::channel::<(usize, Result<Outcome>)>();
    std::thread::scope(|scope| {
        let mut running = 0usize;
        let mut exclusive_running = false;
        loop {
            if first_err.is_none() {
                for &index in &order {
                    if running >= tier.nodes || exclusive_running {
                        break;
                    }
                    let step = &steps[index];
                    if state[index] != State::Waiting
                        || !step
                            .after
                            .iter()
                            .all(|&d| state.get(d) == Some(&State::Done))
                        || (step.exclusive && running > 0)
                    {
                        continue;
                    }
                    state[index] = State::Running;
                    started[index] = Some(Instant::now());
                    running += 1;
                    exclusive_running = step.exclusive;
                    let tx = tx.clone();
                    scope.spawn(move || {
                        let _ = tx.send((index, run_step(step, index, ctx, handler)));
                    });
                }
            }
            if running == 0 {
                break;
            }
            let Ok((index, result)) = rx.recv() else {
                break;
            };
            running -= 1;
            if steps[index].exclusive {
                exclusive_running = false;
            }
            state[index] = State::Done;
            match result {
                Ok(Outcome::Built) => {
                    summary.built += 1;
                    if let Some(t0) = started[index] {
                        summary
                            .took
                            .insert(steps[index].tag.clone(), t0.elapsed().as_secs());
                    }
                }
                Ok(Outcome::Skipped) => summary.skipped += 1,
                Ok(Outcome::Reused) => summary.reused += 1,
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
    });
    *CONTROL.lock().unwrap() = None;
    // 让核线程可能还拿着池的引用：它们还完令牌就退出，fifo 在最后一个引用释放时删。
    *POOL.lock().unwrap() = None;
    if let Some(err) = first_err {
        return Err(err);
    }
    if let Some(index) = state.iter().position(|s| *s != State::Done) {
        bail!(
            "{} 的前置步骤没有完成，调度卡住（依赖成环？）",
            steps[index].tag
        );
    }
    Ok(summary)
}
