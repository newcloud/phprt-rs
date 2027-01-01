use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use phprt_ui::{Mode, Tracker};
use sha2::{Digest, Sha256};

mod parallel;
mod stats;

/// 一步构建命令。命令参数由上层展开好，这里不再做占位符替换。
#[derive(Debug, Clone)]
pub enum Cmd {
    /// 直接执行程序，参数逐个传，不经过 shell。
    Program { program: String, args: Vec<String> },
    /// 交给 `sh -c`，用于 `make install` 这类 recipe 写成整行的命令。
    Shell(String),
}

impl Cmd {
    /// 展示用的一行命令：参数逐个 shell 引用，不经过 shell 执行。
    pub fn display(&self) -> String {
        match self {
            Cmd::Program { program, args } => {
                let mut out = shell_quote(program);
                for arg in args {
                    out.push(' ');
                    out.push_str(&shell_quote(arg));
                }
                out
            }
            Cmd::Shell(line) => line.clone(),
        }
    }
}

/// 一个节点的完整构建步骤。
#[derive(Debug, Clone)]
pub struct Step {
    pub tag: String,
    /// dep 节点对应的依赖名；步骤成功后用它写 `build.json`。
    pub dep: Option<String>,
    pub cwd: PathBuf,
    /// 工作目录不存在时，从这个源码目录拷到 cwd。
    pub copy_from: Option<PathBuf>,
    pub commands: Vec<Cmd>,
    /// 命令标签；为空时按命令内容推算。依赖用它记录实际步骤。
    pub labels: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// 相对安装前缀的产物模式，允许一个 `*` 组件（如 `lib/php/extensions/*/curl.so`）。
    pub artifacts: Vec<PathBuf>,
    /// 构建签名内容；变化时上层重新准备工作目录。
    pub sig: String,
    pub log: PathBuf,
    /// 复用标记：Some 时不执行命令、不查签名和产物，只显示这段文字。
    pub reuse: Option<String>,
    /// 必须先完成的步骤下标（分层并发用；串行时按数组顺序执行，不看它）。
    pub after: Vec<usize>,
    /// 产品节点：独占执行，期间不跑别的节点。
    pub exclusive: bool,
    /// 这个节点的编译步骤（make / build）怎么接共享 jobserver；默认两种形式都接（make）。
    pub jobserver: JobserverUse,
}

/// 一个节点的编译工具认哪些池形式；池的形式不在里面时走份额：从池里先拿 `份额 - 1` 个令牌
/// （节点自己占一个名额），给编译命令追加 `fallback_arg`（`{share}` 换成份额）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobserverUse {
    pub fifo: bool,
    pub pipe: bool,
    pub fallback_arg: Option<String>,
}

impl Default for JobserverUse {
    fn default() -> Self {
        Self {
            fifo: true,
            pipe: true,
            fallback_arg: None,
        }
    }
}

/// 上层在步骤执行前决定的动作。
pub enum Action {
    /// 从第 `start` 条命令开始执行。
    Run { start: usize },
    /// 直接显示复用状态，不执行命令。
    Reuse(String),
}

/// 步骤执行钩子：依赖用它加锁、恢复会话、记录命令状态和写 `build.json`。
pub trait Handler: Sync {
    fn prepare(&self, _step: &Step) -> Result<Action> {
        Ok(Action::Run { start: 0 })
    }

    fn command_start(&self, _step: &Step, _index: usize, _label: &str) -> Result<()> {
        Ok(())
    }

    fn command_done(&self, _step: &Step, _index: usize, _label: &str) -> Result<()> {
        Ok(())
    }

    fn command_failed(&self, _step: &Step, _index: usize, _label: &str) -> Result<()> {
        Ok(())
    }

    /// 依赖日志每次执行前的分隔头；None 时按普通步骤处理。
    fn log_header(&self, _step: &Step) -> Option<String> {
        None
    }

    /// 步骤成功或复用后的回调；`reused` 为 true 表示没有执行命令。
    fn complete(&self, _step: &Step, _reused: bool) -> Result<()> {
        Ok(())
    }

    /// 步骤失败后的回调（含准备阶段失败）。
    fn fail(&self, _step: &Step) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    pub ui: Mode,
    /// 整机同时运行的编译任务总数（`--parallel`）。分层并发时由共享 jobserver 保证，
    /// 每个 make 仍是完整的 `-j`。
    pub parallel: usize,
    /// 同时构建的节点数（`--nodes`）；None 按 [`Tier::auto`]，1 表示串行。
    pub nodes: Option<usize>,
    /// 上次各节点的构建耗时（秒），按步骤 tag；用来排关键链优先级。没有记录按 10 秒算。
    pub times: BTreeMap<String, u64>,
    /// 写统计的目录（批次日志目录）：每条命令一行进 `steps.tsv`；None 时不写。
    pub stats_dir: Option<PathBuf>,
    /// 构建期间每秒把整机 CPU、内存、在跑节点数写进 `stats_dir/system.tsv`。
    pub sample_system: bool,
    /// 分层并发时共享 jobserver 用哪种形式；串行构建不用。
    pub jobserver: Jobserver,
}

/// 共享 jobserver 的形式，由调用方按宿主 make 版本定。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Jobserver {
    /// 匿名管道 `--jobserver-auth=R,W`：所有 GNU make 都认，ninja 不认。
    #[default]
    Pipe,
    /// 命名 fifo `--jobserver-auth=fifo:PATH`：make 4.4+、ninja 1.13+ 认。文件建在 `dir` 下，
    /// 名字带本次运行的哈希，运行结束删除。
    Fifo { dir: PathBuf },
}

#[derive(Debug, Default)]
pub struct Summary {
    pub built: usize,
    pub skipped: usize,
    pub reused: usize,
    /// 本次实际构建的节点耗时（秒），按步骤 tag；调用方存下来给下次排序用。
    pub took: BTreeMap<String, u64>,
}

/// 分层并发的档位，按 `--parallel` 定。
///
/// - `nodes`：同时构建的节点数；
/// - `make_slots`：同时处在 make / build 命令里的非产品节点数，configure / install 不受限；
/// - `serial_reserve`：configure / phpize 运行期间从 jobserver 扣 1 个令牌，make 降到 nice 10，
///   让单线程步骤拿到核。总并发小时让出的比例太大，不开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier {
    pub nodes: usize,
    pub make_slots: usize,
    pub serial_reserve: bool,
}

impl Tier {
    pub fn auto(parallel: usize) -> Tier {
        match parallel {
            0..=4 => Tier {
                nodes: 2,
                make_slots: 1,
                serial_reserve: false,
            },
            5..=11 => Tier {
                nodes: 4,
                make_slots: 2,
                serial_reserve: false,
            },
            _ => Tier {
                nodes: 8,
                make_slots: 3,
                serial_reserve: true,
            },
        }
    }

    /// `--parallel 1` 或 `--nodes 1` 时串行（None）。
    pub fn resolve(parallel: usize, nodes: Option<usize>) -> Option<Tier> {
        let mut tier = Tier::auto(parallel);
        if let Some(n) = nodes {
            tier.nodes = n;
        }
        if parallel <= 1 || tier.nodes <= 1 {
            return None;
        }
        tier.make_slots = tier.make_slots.min(tier.nodes);
        Some(tier)
    }
}

/// 串行执行；失败时返回带日志末尾的错误，调用方不要写状态。
pub fn run(steps: &[Step], opts: &Options) -> Result<Summary> {
    run_with(steps, opts, None)
}

/// 同 [`run`]，每个步骤通过 [`Handler`] 准备和记录状态。
///
/// 依赖在 `prepare` 里加锁并检查会话，完成即写自己的 `build.json`；
/// 产品阶段失败时已完成的依赖仍可复用。
pub fn run_with(steps: &[Step], opts: &Options, handler: Option<&dyn Handler>) -> Result<Summary> {
    if steps.is_empty() {
        return Ok(Summary::default());
    }

    eprintln!();
    let tier = Tier::resolve(opts.parallel, opts.nodes);
    match tier {
        Some(tier) => eprintln!(
            "编译并安装（分层并发，同时最多 {} 个节点，共 {} 个）",
            tier.nodes,
            steps.len()
        ),
        None => eprintln!("编译并安装（按构建顺序，{} 个）", steps.len()),
    }
    let ui = Tracker::new(steps.iter().map(|step| step.tag.clone()).collect(), opts.ui);
    let stats = stats::Stats::start(opts.stats_dir.as_deref(), opts.sample_system);
    let ctx = Ctx {
        ui: &ui,
        stats: &stats,
    };
    let result = match tier {
        Some(tier) => parallel::run(
            steps,
            ctx,
            handler,
            opts.parallel,
            tier,
            &opts.times,
            &opts.jobserver,
        ),
        None => run_serial(steps, ctx, handler),
    };
    ui.clear();
    let summary = result?;
    ui.line(&format!(
        "编译完成: {} 个，复用 {} 个，已构建跳过 {} 个",
        summary.built, summary.reused, summary.skipped
    ));
    Ok(summary)
}

/// 一次 `run_with` 的进度条和统计，跟着调用链往下传。
#[derive(Clone, Copy)]
struct Ctx<'a> {
    ui: &'a Tracker,
    stats: &'a stats::Stats,
}

fn run_serial(steps: &[Step], ctx: Ctx<'_>, handler: Option<&dyn Handler>) -> Result<Summary> {
    let mut summary = Summary::default();
    for (index, step) in steps.iter().enumerate() {
        let t0 = std::time::Instant::now();
        match run_step(step, index, ctx, handler)? {
            Outcome::Built => {
                summary.built += 1;
                summary
                    .took
                    .insert(step.tag.clone(), t0.elapsed().as_secs());
            }
            Outcome::Skipped => summary.skipped += 1,
            Outcome::Reused => summary.reused += 1,
        }
    }
    Ok(summary)
}

enum Outcome {
    Built,
    Skipped,
    Reused,
}

/// 执行一个节点：复用、准备、运行命令，并调用 handler 的回调。
fn run_step(
    step: &Step,
    index: usize,
    ctx: Ctx<'_>,
    handler: Option<&dyn Handler>,
) -> Result<Outcome> {
    let ui = ctx.ui;
    let _running = ctx.stats.node();
    if let Some(label) = &step.reuse {
        ui.finish(index, "✓", label);
        if let Some(handler) = handler {
            handler
                .complete(step, true)
                .with_context(|| format!("{} 复用后处理失败", step.tag))?;
        }
        return Ok(Outcome::Reused);
    }
    let action = match handler.map(|handler| handler.prepare(step)) {
        None => Action::Run { start: 0 },
        Some(Ok(action)) => action,
        Some(Err(err)) => {
            ui.finish(index, "✗", "失败");
            if let Some(handler) = handler {
                let _ = handler.fail(step);
            }
            return Err(err);
        }
    };
    match action {
        Action::Reuse(label) => {
            ui.finish(index, "✓", &label);
            if let Some(handler) = handler {
                handler
                    .complete(step, true)
                    .with_context(|| format!("{} 复用后处理失败", step.tag))?;
            }
            Ok(Outcome::Reused)
        }
        Action::Run { start } => match run_one(step, index, ctx, start, handler) {
            Ok(built) => {
                if let Some(handler) = handler {
                    handler
                        .complete(step, false)
                        .with_context(|| format!("{} 完成后处理失败", step.tag))?;
                }
                Ok(if built {
                    Outcome::Built
                } else {
                    Outcome::Skipped
                })
            }
            Err(err) => {
                ui.finish(index, "✗", "失败");
                if let Some(handler) = handler {
                    let _ = handler.fail(step);
                }
                Err(err)
            }
        },
    }
}

fn run_one(
    step: &Step,
    index: usize,
    ctx: Ctx<'_>,
    start: usize,
    handler: Option<&dyn Handler>,
) -> Result<bool> {
    let ui = ctx.ui;
    let is_dep = step.dep.is_some();
    let sig_path = step.cwd.join(".phprt-sig");
    let sig = sig_hash(&step.sig);
    if !is_dep {
        let sig_ok = fs::read_to_string(&sig_path)
            .map(|old| old.trim() == sig.as_str())
            .unwrap_or(false);
        let all_artifacts =
            !step.artifacts.is_empty() && step.artifacts.iter().all(|p| glob_exists(p));
        if sig_ok && all_artifacts {
            ui.finish(index, "✓", "已构建");
            return Ok(false);
        }
    }

    if !step.cwd.is_dir() {
        if is_dep {
            bail!("{} 的源码目录不存在: {}", step.tag, step.cwd.display());
        }
        match &step.copy_from {
            Some(source) if source.is_dir() => {
                ui.start(index, "拷贝", Some("源码"));
                fs::create_dir_all(&step.cwd)
                    .with_context(|| format!("建不了 {}", step.cwd.display()))?;
                copy_dir(source, &step.cwd)?;
            }
            Some(source) => bail!("{} 的源码目录不存在: {}", step.tag, source.display()),
            None => bail!("{} 的源码目录不存在: {}", step.tag, step.cwd.display()),
        }
    }

    if let Some(parent) = step.log.parent() {
        fs::create_dir_all(parent).with_context(|| format!("建不了 {}", parent.display()))?;
    }
    let log = if is_dep {
        File::options()
            .create(true)
            .append(true)
            .open(&step.log)
            .with_context(|| format!("写不了日志 {}", step.log.display()))?
    } else {
        File::create(&step.log).with_context(|| format!("写不了日志 {}", step.log.display()))?
    };
    let mut log = BufWriter::new(log);
    if is_dep && let Some(header) = handler.and_then(|handler| handler.log_header(step)) {
        writeln!(log, "{header}")?;
    }
    writeln!(log, "==> {}", step.tag)?;

    for (command_index, cmd) in step.commands.iter().enumerate().skip(start) {
        let label = step
            .labels
            .get(command_index)
            .cloned()
            .unwrap_or_else(|| command_label(cmd).to_owned());
        ui.start(index, &label, None);
        if let Some(handler) = handler {
            handler.command_start(step, command_index, &label)?;
        }
        writeln!(log, "$ {}", cmd.display())?;
        log.flush()?;
        let mut command = match cmd {
            Cmd::Program { program, args } => {
                let mut command = Command::new(program);
                command.args(args);
                command
            }
            Cmd::Shell(line) => {
                let mut command = Command::new("sh");
                match parallel::fallback_arg(step, &label) {
                    Some(extra) => command.arg("-c").arg(format!("{line} {extra}")),
                    None => command.arg("-c").arg(line),
                };
                command
            }
        };
        command
            .current_dir(&step.cwd)
            .envs(&step.env)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.get_ref().try_clone()?))
            .stderr(Stdio::from(log.get_ref().try_clone()?));
        let guard = parallel::before_command(step, index, &label, &mut command);
        let status = ctx.stats.run_command(&mut command, &step.tag, &label);
        drop(guard);
        let status =
            status.with_context(|| format!("跑不起来 {}（{}）", cmd.display(), step.tag))?;
        if !status.success() {
            log.flush()?;
            if let Some(handler) = handler {
                handler.command_failed(step, command_index, &label)?;
            }
            let tail = tail_of(&step.log, 40).unwrap_or_default();
            bail!(
                "{} 的 {} 失败（退出码 {}）\n日志: {}\n{}",
                step.tag,
                label,
                status.code().unwrap_or(-1),
                step.log.display(),
                tail
            );
        }
        if let Some(handler) = handler {
            handler.command_done(step, command_index, &label)?;
        }
    }

    let missing: Vec<String> = step
        .artifacts
        .iter()
        .filter(|p| !glob_exists(p))
        .map(|p| p.display().to_string())
        .collect();
    if !missing.is_empty() {
        bail!(
            "{} 构建结束但缺少产物:\n  {}",
            step.tag,
            missing.join("\n  ")
        );
    }

    if !is_dep {
        fs::write(&sig_path, format!("{sig}\n"))
            .with_context(|| format!("写不了签名 {}", sig_path.display()))?;
    }
    ui.finish(index, "✓", "完成");
    Ok(true)
}

fn command_label(cmd: &Cmd) -> &'static str {
    match cmd {
        Cmd::Program { program, .. } => {
            let name = Path::new(program)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(program);
            match name {
                "phpize" => "phpize",
                "configure" => "configure",
                _ => "生成",
            }
        }
        Cmd::Shell(line) => {
            let name = line.split_whitespace().next().unwrap_or("sh");
            match name {
                "make" => {
                    if line.contains("install") {
                        "install"
                    } else {
                        "make"
                    }
                }
                _ => "命令",
            }
        }
    }
}

fn sig_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn tail_of(path: &Path, lines: usize) -> Result<String> {
    let text = fs::read_to_string(path)?;
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    Ok(all[start..].join("\n"))
}

fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+".contains(c))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// 产物模式检查：路径组件里允许一个 `*`。
fn glob_exists(pattern: &Path) -> bool {
    let text = pattern.to_string_lossy();
    let parts: Vec<&str> = text.split('/').collect();
    if text.starts_with('/') {
        walk_glob(Path::new("/"), &parts[1..])
    } else {
        walk_glob(Path::new("."), &parts)
    }
}

fn walk_glob(dir: &Path, parts: &[&str]) -> bool {
    let Some((part, rest)) = parts.split_first() else {
        return dir.exists();
    };
    if part.is_empty() {
        return walk_glob(dir, rest);
    }
    if part.contains('*') {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        return entries.filter_map(|entry| entry.ok()).any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            wildcard(part, &name) && walk_glob(&entry.path(), rest)
        });
    }
    walk_glob(&dir.join(part), rest)
}

fn wildcard(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut star: Option<usize> = None;
    let mut match_at = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_at = ti;
            pi += 1;
        } else if let Some(star_pos) = star {
            pi = star_pos + 1;
            match_at += 1;
            ti = match_at;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn copy_dir(source: &Path, dest: &Path) -> Result<()> {
    for entry in fs::read_dir(source).with_context(|| format!("读不到 {}", source.display()))? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        let meta = fs::symlink_metadata(&from)?;
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&from)?;
            std::os::unix::fs::symlink(target, &to)
                .with_context(|| format!("建不了软链 {}", to.display()))?;
        } else if meta.is_dir() {
            fs::create_dir_all(&to).with_context(|| format!("建不了 {}", to.display()))?;
            copy_dir(&from, &to)?;
        } else {
            fs::copy(&from, &to)
                .with_context(|| format!("复制不了 {} -> {}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 分层并发用进程级的令牌池和编译闸门（phprt 一次只跑一个构建）；测试线程并发时，串行构建的
    /// 命令也会读到别的测试的池（池被释放后 fd 失效，spawn 报 EBADF），所以跑构建的测试都串起来。
    static PARALLEL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn parallel_lock() -> std::sync::MutexGuard<'static, ()> {
        PARALLEL.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn plain() -> Options {
        Options {
            ui: Mode::Plain,
            parallel: 1,
            nodes: None,
            times: BTreeMap::new(),
            stats_dir: None,
            sample_system: false,
            jobserver: Jobserver::Pipe,
        }
    }

    #[test]
    fn wildcard_matches_names() {
        assert!(wildcard("*.so", "curl.so"));
        assert!(wildcard("libssl.so.*", "libssl.so.3"));
        assert!(!wildcard("*.so", "curl.a"));
        assert!(wildcard("*", "anything"));
    }

    #[test]
    fn shell_quote_keeps_simple_tokens() {
        assert_eq!(shell_quote("--prefix=/a/b"), "--prefix=/a/b");
        assert_eq!(shell_quote("a b"), "'a b'");
    }

    #[test]
    fn signature_is_stable() {
        assert_eq!(sig_hash("a\nb"), sig_hash("a\nb"));
        assert_ne!(sig_hash("a\nb"), sig_hash("a\nc"));
    }

    #[test]
    fn copy_from_only_copies_sources() {
        let _lock = parallel_lock();
        let root = std::env::temp_dir().join(format!("phprt-build-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let source = root.join("source");
        fs::create_dir_all(source.join("ext")).unwrap();
        fs::write(source.join("config0.m4"), "AC_DEFUN([PHP_DEMO], [])\n").unwrap();
        fs::write(source.join("ext/foo.c"), "int foo;\n").unwrap();

        let cwd = root.join("work");
        let step = Step {
            tag: "demo".into(),
            dep: None,
            cwd: cwd.clone(),
            copy_from: Some(source),
            commands: Vec::new(),
            labels: Vec::new(),
            env: BTreeMap::new(),
            artifacts: Vec::new(),
            sig: "demo".into(),
            log: root.join("logs/demo.log"),
            reuse: None,
            after: Vec::new(),
            exclusive: false,
            jobserver: JobserverUse::default(),
        };
        let ui = Tracker::new(vec!["demo".into()], Mode::Plain);
        let stats = stats::Stats::start(None, false);
        let ctx = Ctx {
            ui: &ui,
            stats: &stats,
        };
        assert!(run_one(&step, 0, ctx, 0, None).unwrap());

        assert!(cwd.join("config0.m4").is_file());
        assert!(!cwd.join("config.m4").exists());
        assert_eq!(
            fs::read_to_string(cwd.join("ext/foo.c")).unwrap(),
            "int foo;\n"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reuse_steps_do_not_touch_the_work_dir() {
        let _lock = parallel_lock();
        let root = std::env::temp_dir().join(format!("phprt-build-reuse-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cwd = root.join("work");
        let step = Step {
            tag: "[deps] demo 1".into(),
            dep: None,
            cwd: cwd.clone(),
            copy_from: None,
            // 真执行会失败：复用步骤不能跑命令。
            commands: vec![Cmd::Shell("exit 1".into())],
            labels: Vec::new(),
            env: BTreeMap::new(),
            // 产物不存在：复用步骤不查产物。
            artifacts: vec![root.join("missing/libdemo.a")],
            sig: "demo".into(),
            log: root.join("logs/demo.log"),
            reuse: Some("已复用".into()),
            after: Vec::new(),
            exclusive: false,
            jobserver: JobserverUse::default(),
        };
        let summary = run(&[step], &plain()).unwrap();
        assert_eq!(summary.reused, 1);
        assert_eq!(summary.built, 0);
        assert_eq!(summary.skipped, 0);
        assert!(!cwd.exists(), "复用不应该建工作目录");
        assert!(!cwd.join(".phprt-sig").exists());

        let _ = fs::remove_dir_all(&root);
    }

    fn callback_step(root: &Path, tag: &str, command: &str) -> Step {
        let cwd = root.join(tag);
        fs::create_dir_all(&cwd).unwrap();
        Step {
            tag: tag.to_owned(),
            dep: None,
            cwd,
            copy_from: None,
            commands: vec![Cmd::Shell(command.to_owned())],
            labels: Vec::new(),
            env: BTreeMap::new(),
            artifacts: Vec::new(),
            sig: format!("sig-{tag}"),
            log: root.join(format!("{tag}.log")),
            reuse: None,
            after: Vec::new(),
            exclusive: false,
            jobserver: JobserverUse::default(),
        }
    }

    #[test]
    fn complete_runs_after_each_successful_step() {
        let _lock = parallel_lock();
        use std::sync::Mutex;

        struct Callback<'a>(&'a Mutex<Vec<String>>);
        impl Handler for Callback<'_> {
            fn complete(&self, step: &Step, reused: bool) -> Result<()> {
                assert!(!reused);
                self.0.lock().unwrap().push(step.tag.clone());
                Ok(())
            }
        }
        struct Failing {
            seen: Mutex<Vec<String>>,
            failed: Mutex<Vec<String>>,
        }
        impl Handler for Failing {
            fn complete(&self, step: &Step, _reused: bool) -> Result<()> {
                self.seen.lock().unwrap().push(step.tag.clone());
                Ok(())
            }
            fn fail(&self, step: &Step) -> Result<()> {
                self.failed.lock().unwrap().push(step.tag.clone());
                Ok(())
            }
        }

        let root = std::env::temp_dir().join(format!("phprt-build-done-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let seen = Mutex::new(Vec::new());
        let handler = Callback(&seen);
        let steps = vec![
            callback_step(&root, "one", "true"),
            callback_step(&root, "two", "true"),
        ];
        let summary = run_with(&steps, &plain(), Some(&handler)).unwrap();
        assert_eq!(summary.built, 2);
        assert_eq!(*seen.lock().unwrap(), ["one", "two"]);

        let handler = Failing {
            seen: Mutex::new(Vec::new()),
            failed: Mutex::new(Vec::new()),
        };
        let steps = vec![
            callback_step(&root, "ok", "true"),
            callback_step(&root, "bad", "exit 3"),
        ];
        assert!(run_with(&steps, &plain(), Some(&handler)).is_err());
        assert_eq!(
            *handler.seen.lock().unwrap(),
            ["ok"],
            "失败步骤不能写 build.json"
        );
        assert_eq!(*handler.failed.lock().unwrap(), ["bad"]);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tier_follows_parallel_and_nodes() {
        assert_eq!(Tier::resolve(1, None), None, "--parallel 1 串行");
        assert_eq!(Tier::resolve(23, Some(1)), None, "--nodes 1 串行");
        assert_eq!(
            Tier::resolve(4, None),
            Some(Tier {
                nodes: 2,
                make_slots: 1,
                serial_reserve: false
            })
        );
        assert_eq!(
            Tier::resolve(8, None),
            Some(Tier {
                nodes: 4,
                make_slots: 2,
                serial_reserve: false
            })
        );
        assert_eq!(
            Tier::resolve(23, None),
            Some(Tier {
                nodes: 8,
                make_slots: 3,
                serial_reserve: true
            })
        );
        assert_eq!(
            Tier::resolve(23, Some(2)),
            Some(Tier {
                nodes: 2,
                make_slots: 2,
                serial_reserve: true
            }),
            "make 名额不超过节点数"
        );
    }

    /// 每个步骤把开始 / 结束写进同一个文件，检查依赖次序和产品独占。
    #[test]
    fn parallel_respects_after_and_exclusive() {
        let _lock = parallel_lock();
        let root = std::env::temp_dir().join(format!("phprt-build-par-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let trace = root.join("trace");
        let t = trace.display().to_string();
        let mk = |tag: &str, after: Vec<usize>, exclusive: bool| {
            let mut step = callback_step(
                &root,
                tag,
                &format!("echo start {tag} >> {t}; sleep 0.3; echo end {tag} >> {t}"),
            );
            step.after = after;
            step.exclusive = exclusive;
            step
        };
        // 0 a、1 b 无依赖；2 c 依赖 a；3 产品依赖 a b c；4 ext 依赖产品。
        let steps = vec![
            mk("a", vec![], false),
            mk("b", vec![], false),
            mk("c", vec![0], false),
            mk("p", vec![0, 1, 2], true),
            mk("e", vec![3], false),
        ];
        let opts = Options {
            ui: Mode::Plain,
            parallel: 23,
            nodes: Some(4),
            times: BTreeMap::new(),
            stats_dir: None,
            sample_system: false,
            jobserver: Jobserver::Pipe,
        };
        let summary = run_with(&steps, &opts, None).unwrap();
        assert_eq!(summary.built, 5);
        assert_eq!(summary.took.len(), 5);
        let lines: Vec<String> = fs::read_to_string(&trace)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        let pos = |what: &str| lines.iter().position(|l| l == what).unwrap();
        assert!(
            pos("start a") < pos("end b") && pos("start b") < pos("end a"),
            "a、b 并发"
        );
        assert!(pos("end a") < pos("start c"), "c 等 a");
        for x in ["a", "b", "c"] {
            assert!(pos(&format!("end {x}")) < pos("start p"), "产品等 {x}");
        }
        assert_eq!(lines[pos("start p") + 1], "end p", "产品独占");
        assert!(pos("end p") < pos("start e"), "扩展等产品");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stats_record_every_command() {
        let _lock = parallel_lock();
        let root = std::env::temp_dir().join(format!("phprt-build-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let mut step = callback_step(&root, "one", "true");
        step.commands.push(Cmd::Shell("exit 0".into()));
        let dir = root.join("batch");
        let opts = Options {
            stats_dir: Some(dir.clone()),
            sample_system: true,
            ..plain()
        };
        run_with(&[step], &opts, None).unwrap();
        let text = fs::read_to_string(dir.join("steps.tsv")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "node\tstep\tstart_s\twall_s\tuser_s\tsys_s\tmax_rss_mb\texit"
        );
        assert_eq!(lines.len(), 3, "表头 + 两条命令：{text}");
        assert!(lines[1].starts_with("one\t命令\t"), "{}", lines[1]);
        assert!(lines[2].ends_with("\t0"), "退出码：{}", lines[2]);
        assert!(dir.join("system.tsv").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    /// fifo 池：make 从 fifo 拿令牌，同时跑的任务不超过 parallel；运行结束 fifo 删掉。
    #[test]
    fn fifo_pool_limits_make_and_is_removed() {
        let _lock = parallel_lock();
        if Command::new("make").arg("--version").output().is_err() {
            return;
        }
        let root = std::env::temp_dir().join(format!("phprt-build-fifo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let events = root.join("events");
        let mut step = callback_step(&root, "m", "make -s all");
        let targets: Vec<String> = (1..=12).map(|i| format!("o{i}")).collect();
        fs::write(
            step.cwd.join("Makefile"),
            format!(
                "all: {}\no%:\n\t@echo \"$$(date +%s.%N) +\" >> {ev}; sleep 0.3; echo \"$$(date +%s.%N) -\" >> {ev}; echo \"$$MAKEFLAGS\" > flags\n",
                targets.join(" "),
                ev = events.display()
            ),
        )
        .unwrap();
        step.labels = vec!["build".into()];
        let other = callback_step(&root, "idle", "true");
        let dir = root.join("jobserver");
        let opts = Options {
            ui: Mode::Plain,
            parallel: 4,
            nodes: Some(2),
            times: BTreeMap::new(),
            stats_dir: None,
            sample_system: false,
            jobserver: Jobserver::Fifo { dir: dir.clone() },
        };
        run_with(&[step, other], &opts, None).unwrap();
        let flags = fs::read_to_string(root.join("m/flags")).unwrap();
        assert!(flags.contains("--jobserver-auth=fifo:"), "{flags}");
        let mut ev: Vec<(f64, i32)> = fs::read_to_string(&events)
            .unwrap()
            .lines()
            .map(|l| {
                let (t, k) = l.split_once(' ').unwrap();
                (t.parse().unwrap(), if k == "+" { 1 } else { -1 })
            })
            .collect();
        ev.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let (mut cur, mut peak) = (0, 0);
        for (_, d) in ev {
            cur += d;
            peak = peak.max(cur);
        }
        // Tier::auto(4)：make_slots 1，池里 3 个令牌 + make 自带 1 个。
        assert!((2..=4).contains(&peak), "peak={peak}");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "fifo 没删");
        let _ = fs::remove_dir_all(&root);
    }

    /// 编译工具不认当前池（管道池 + 只认 fifo 的工具）：不传 MAKEFLAGS，命令追加 -j{share}，
    /// 运行期间替它拿着 份额 - 1 个令牌，结束还回。
    #[test]
    fn fallback_share_when_tool_rejects_pool() {
        let _lock = parallel_lock();
        let root = std::env::temp_dir().join(format!("phprt-build-share-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        // 假编译命令：记下收到的参数和 MAKEFLAGS。
        let mut step = callback_step(
            &root,
            "n",
            "f() { echo \"args=$*\" > got; echo \"mf=${MAKEFLAGS:-}\" >> got; }; f",
        );
        step.labels = vec!["build".into()];
        step.jobserver = JobserverUse {
            fifo: true,
            pipe: false,
            fallback_arg: Some("-j{share}".into()),
        };
        // 另一个节点：接池的 make 步骤，照常拿到 MAKEFLAGS。
        let mut other = callback_step(&root, "m", "echo \"mf=$MAKEFLAGS\" > got");
        other.labels = vec!["build".into()];
        let opts = Options {
            ui: Mode::Plain,
            parallel: 12,
            nodes: Some(2),
            times: BTreeMap::new(),
            stats_dir: None,
            sample_system: false,
            jobserver: Jobserver::Pipe,
        };
        run_with(&[step, other], &opts, None).unwrap();
        let got = fs::read_to_string(root.join("n/got")).unwrap();
        // Tier::auto(12) 的 make_slots 3，被 nodes 2 压到 2：份额 12 / 2 = 6。
        assert!(got.contains("args=-j6"), "{got}");
        assert!(
            got.contains("mf=\n") || got.ends_with("mf=\n"),
            "不传池参数：{got}"
        );
        let got = fs::read_to_string(root.join("m/got")).unwrap();
        assert!(got.contains("--jobserver-auth="), "{got}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parallel_stops_starting_after_failure() {
        let _lock = parallel_lock();
        let root = std::env::temp_dir().join(format!("phprt-build-parfail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let mut later = callback_step(&root, "later", "touch ran");
        later.after = vec![0];
        let steps = vec![callback_step(&root, "bad", "exit 3"), later];
        let opts = Options {
            ui: Mode::Plain,
            parallel: 23,
            nodes: Some(4),
            times: BTreeMap::new(),
            stats_dir: None,
            sample_system: false,
            jobserver: Jobserver::Pipe,
        };
        let err = run_with(&steps, &opts, None).unwrap_err();
        assert!(format!("{err:#}").contains("bad"));
        assert!(!root.join("later/ran").exists(), "失败后不再启动新节点");
        let _ = fs::remove_dir_all(&root);
    }
}
