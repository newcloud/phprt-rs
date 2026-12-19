//! catalog 自动更新：查上游最新补丁，写进 recipes/catalog.toml。
//!
//! 方案和边界见 docs/CATALOG-UPDATE.md。入口是 `run`；`src/main.rs` 只做参数解析。

mod artifact;
mod catalog;
mod report;
mod script;
mod source;
mod store;
mod version;

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Result, bail};
#[cfg(test)]
use toml_edit::DocumentMut;

pub use report::{Report, Row, Status};
pub use store::{Origin, SourceTarget};
pub use version::{belongs_to_line, compare, is_unstable};

use store::Backend;

use phprt_download::{
    HostGate, Outcome, github_rate_limit_note, github_rate_limit_reset, host_bucket, is_github_api,
};
use phprt_source::Source;
use phprt_ui::Tracker;

/// 本次要下载的一条；下载成功后再写进 catalog。
struct Pending {
    component: String,
    line: String,
    status: Status,
    current: String,
    version: String,
    url: String,
    dest: PathBuf,
}

/// 按组件 / 线的处理顺序排好的步骤：已有结论的直接出报告，要下载的等整批跑完。
enum Step {
    Done(Row),
    Download(Pending),
}

/// 写回前对临时文件的校验函数：Catalog 注入 `Catalog::load`，
/// Package 注入 `source.toml` 解析。查询和下载并行执行，所以要 `Send + Sync`。
pub type Validate = dyn Fn(&Path) -> Result<()> + Send + Sync;

/// 一次源码更新的全部输入。
pub struct Options {
    /// 写回目标：旧 `recipes/catalog.toml` 或 Package 的 `source.toml`。
    pub store: Origin,
    /// 下载缓存目录（和 install 同一个缓存）。
    pub cache: PathBuf,
    /// catalog 备份目录（layout 已经按配置解析过）。
    pub backup_dir: PathBuf,
    /// 下载器设置（候选地址 / 代理 / 超时）。
    pub download: phprt_download::Options,
    /// 只打印计划，不写文件。
    pub dry_run: bool,
    /// 回填已有条目缺失的 sha256；默认 false，不加 `--fill-sha256` 不下载旧包。
    pub fill_sha256: bool,
    /// 只更新这些组件；空表示全部。
    pub components: Vec<String>,
    /// 只检查这些 (组件, 线)；空表示跟随 `components` 的全部线。
    /// 用户路径按方案里的主线传值，维护者命令不传。
    pub lines: Vec<(String, String)>,
    /// 写回前对临时文件做和加载时一样的校验。
    pub validate: Box<Validate>,
}

pub fn run(options: Options) -> Result<Report> {
    let mut backend = Backend::load(&options.store)?;
    let mut report = Report::default();

    let components = if options.components.is_empty() {
        backend.components()
    } else {
        options.components.clone()
    };

    // 先把任务列出来：每个组件一行，查询和逐条检查都在这行上推进。
    // 终端里进度框会先显示全部「等待」，查到哪个组件就切到「查询中 / 检查 <线>」；
    // 非终端（管道、CI）退化成一行一个组件的开始和结束，不会长时间没有输出。
    let ui = Tracker::new(
        components
            .iter()
            .map(|component| format!("[catalog] {component}"))
            .collect(),
        options.download.ui,
    );

    // 查询和下载用同一套并发限制：同时 10 个组件，同一站点最多 2 个。
    let gate = HostGate::new(options.download.host_jobs);
    let queue = Mutex::new((0..components.len()).collect::<VecDeque<_>>());
    let results: Mutex<Vec<Option<Vec<Step>>>> =
        Mutex::new((0..components.len()).map(|_| None).collect());
    let jobs = options.download.jobs.max(1).min(components.len().max(1));

    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().expect("查询队列锁").pop_front();
                    let Some(index) = next else {
                        break;
                    };
                    let steps =
                        check_component(&options, &backend, &ui, &gate, index, &components[index]);
                    results.lock().expect("查询结果锁")[index] = Some(steps);
                }
            });
        }
    });

    // 查询阶段的进度框先收掉，下载阶段会建自己的进度框。
    drop(ui);

    // 按组件原顺序拼回结果，报告顺序和顺序执行时一致。
    let mut steps: Vec<Step> = results
        .into_inner()
        .expect("查询结果锁")
        .into_iter()
        .flatten()
        .flatten()
        .collect();

    if options.fill_sha256 {
        plan_fill(&options, &backend, &mut steps);
    }

    apply_steps(&options, &mut backend, &mut report, steps)?;

    if report.changed() && !options.dry_run {
        backend.write_back(&options.backup_dir, &*options.validate)?;
    }
    Ok(report)
}

/// 判断一个组件：加载脚本、查上游、逐条线检查。返回这个组件的步骤。
/// 查询也用 `HostGate` 限流；拿不到站点名额时进度行停在「等待」。
fn check_component(
    options: &Options,
    backend: &Backend,
    ui: &Tracker,
    gate: &HostGate,
    index: usize,
    component: &str,
) -> Vec<Step> {
    let mut steps = Vec::new();
    let all = match backend.lines(component) {
        Some(lines) => lines,
        None => {
            let note = backend.missing_component_note();
            if !options.components.is_empty() {
                steps.push(done(
                    component,
                    "",
                    Status::Failed,
                    "",
                    "",
                    "",
                    note.to_owned(),
                ));
                ui.finish(index, "✗", note);
            } else {
                ui.finish(index, "-", note);
            }
            return steps;
        }
    };
    // 用户路径只更新方案用到的线；维护者命令不传 lines，检查组件下的全部线。
    let lines = selected_lines(all, component, &options.lines);
    if lines.is_empty() {
        ui.finish(index, "-", "本次不用");
        return steps;
    }
    let script = match backend.script(component) {
        Ok(script) => script,
        Err(err) => {
            // 全量 sweep 记「跳过」；明确点名要更新、又找不到规则才算失败。
            let status = if options.components.is_empty() {
                Status::Skipped
            } else {
                Status::Failed
            };
            let note = if backend.is_package_source() {
                format!("没有 upstream 配置：{err:#}")
            } else {
                format!("没有 upstream 脚本：{err:#}")
            };
            steps.push(done(component, "", status, "", "", "", note.clone()));
            ui.finish(
                index,
                if status == Status::Failed { "✗" } else { "-" },
                &note,
            );
            return steps;
        }
    };

    let host = host_bucket(&script.url);
    // 本轮前面的组件已经撞上限流：GitHub API 恢复前再查也是 403，直接跳过并说明原因。
    if is_github_api(&script.url)
        && let Some(reset) = github_rate_limit_reset()
    {
        let note = github_rate_limit_note(Some(reset));
        steps.push(done(
            component,
            "",
            Status::Failed,
            "",
            "",
            "",
            note.clone(),
        ));
        ui.finish(index, "✗", &note);
        return steps;
    }
    gate.acquire(&host);
    ui.start(index, "查询中", None);

    // 执行原则：一次查询覆盖全部线；URL 带 {line} 的源按线查（源形态决定）。
    let per_line = script.url.contains("{line}");
    let fetched_once = if per_line {
        None
    } else {
        match source::query(&script, None, &options.download) {
            Ok(list) => Some(list),
            Err(err) => {
                let note = format!("查询失败: {err:#}");
                steps.push(done(
                    component,
                    "",
                    Status::Failed,
                    "",
                    "",
                    "",
                    note.clone(),
                ));
                gate.release(&host);
                ui.finish(index, "✗", &note);
                return steps;
            }
        }
    };

    let before = steps.len();
    for line in lines {
        let verb = if per_line {
            format!("查询 {line}")
        } else {
            format!("检查 {line}")
        };
        ui.set_status(index, &verb);
        steps.push(plan_line(
            options,
            backend,
            component,
            &line,
            &script,
            fetched_once.as_ref(),
        ));
    }
    gate.release(&host);

    let (mark, details) = summarize(backend, component, &steps[before..]);
    if details.is_empty() {
        ui.finish(index, mark, "完成");
    } else {
        ui.finish_block(index, mark, &details);
    }
    steps
}

/// 按 (组件, 线) 过滤要检查的线；`wanted` 为空时保留全部。
fn selected_lines(all: Vec<String>, component: &str, wanted: &[(String, String)]) -> Vec<String> {
    if wanted.is_empty() {
        return all;
    }
    all.into_iter()
        .filter(|line| {
            wanted
                .iter()
                .any(|(name, target)| name == component && target == line)
        })
        .collect()
}

/// 一个组件这一轮的结果：每条版本线一行，`6.2  6.2.5 → 6.2.6` / `6.0  无更新 6.0.2`。
/// 当前版本从写回目标读；查询阶段还没写回，所以这里拿到的是升级前的最大值。
fn summarize(backend: &Backend, component: &str, steps: &[Step]) -> (&'static str, Vec<String>) {
    let mut failed = false;
    let mut rows: Vec<(String, String)> = Vec::with_capacity(steps.len());
    for step in steps {
        let (line, status, version) = match step {
            Step::Done(row) => (&row.line, row.status, row.version.as_str()),
            Step::Download(item) => (&item.line, item.status, item.version.as_str()),
        };
        if status == Status::Failed {
            failed = true;
        }
        let current = backend.max_version(component, line).unwrap_or_default();
        rows.push((line.clone(), report::detail(status, &current, version)));
    }
    let width = rows
        .iter()
        .map(|(line, _)| line.chars().count())
        .max()
        .unwrap_or(0);
    let details = rows
        .into_iter()
        .map(|(line, text)| {
            if line.is_empty() {
                text
            } else {
                format!("{line:<width$}  {text}")
            }
        })
        .collect();
    (if failed { "✗" } else { "✓" }, details)
}

/// 一条线的判断：取线内最大候选，比当前最大补丁大才排进下载队列。
fn plan_line(
    options: &Options,
    backend: &Backend,
    component: &str,
    line: &str,
    script: &script::Script,
    once: Option<&Vec<source::Candidate>>,
) -> Step {
    let current = backend.max_version(component, line).unwrap_or_default();
    let candidates = match once {
        Some(list) => list.clone(),
        None => match source::query(script, Some(line), &options.download) {
            Ok(list) => list,
            Err(err) => {
                return done(
                    component,
                    line,
                    Status::Failed,
                    &current,
                    "",
                    "",
                    format!("查询失败: {err:#}"),
                );
            }
        },
    };
    let eligible: Vec<_> = candidates
        .into_iter()
        .filter(|c| !version::is_unstable(&c.version))
        .filter(|c| version::belongs_to_line(&c.version, line))
        .collect();
    let Some(best) = eligible
        .iter()
        .max_by(|a, b| version::compare(&a.version, &b.version))
    else {
        return done(
            component,
            line,
            Status::NoCandidate,
            &current,
            "",
            "",
            "上游返回里没有属于这条线的版本（接口可能只返回最近若干条）".to_owned(),
        );
    };
    if !current.is_empty()
        && version::compare(&best.version, &current) != std::cmp::Ordering::Greater
    {
        return done(
            component,
            line,
            Status::Current,
            &current,
            "",
            "",
            String::new(),
        );
    }

    // 先核对文件名版本，再探测可达性；dry-run 到此为止，不下载文件。
    // 版本和连接从同一行提取时（link 自带 version 组，如 sqlite）不核对：
    // 两者同源，文件名和版本不直接对应是源本身的编码，脚本已经声明了对应关系。
    if script.version.is_some() && !artifact::filename_matches(&best.url, &best.version) {
        return done(
            component,
            line,
            Status::Failed,
            &current,
            &best.version,
            &best.url,
            "下载连接里的文件名版本号和提取出的版本不一致，不写入".to_owned(),
        );
    }
    if let Err(err) = phprt_download::final_url(&best.url, &options.download) {
        return done(
            component,
            line,
            Status::Failed,
            &current,
            &best.version,
            &best.url,
            format!("连接不可达: {err:#}"),
        );
    }
    if options.dry_run {
        return done(
            component,
            line,
            Status::NewPatch,
            &current,
            &best.version,
            &best.url,
            "dry-run：未写文件".to_owned(),
        );
    }
    download_step(
        options,
        component,
        line,
        Status::NewPatch,
        &current,
        &best.version,
        &best.url,
    )
}

/// 回填已有条目缺失的 sha256；已有值的条目不动。只在 `--fill-sha256` 时调用。
/// 传了组件名时只处理这些组件（和更新范围一致）。
fn plan_fill(options: &Options, backend: &Backend, steps: &mut Vec<Step>) {
    let missing = backend.missing_sha256();
    for (component, line, version, url) in missing {
        if !options.components.is_empty() && !options.components.contains(&component) {
            continue;
        }
        if !options.lines.is_empty()
            && !options
                .lines
                .iter()
                .any(|(name, wanted)| name == &component && wanted == &line)
        {
            continue;
        }
        if options.dry_run {
            steps.push(done(
                &component,
                &line,
                Status::Filled,
                &version,
                &version,
                "",
                "dry-run：未写文件".to_owned(),
            ));
            continue;
        }
        steps.push(download_step(
            options,
            &component,
            &line,
            Status::Filled,
            &version,
            &version,
            &url,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn done(
    component: &str,
    line: &str,
    status: Status,
    current: &str,
    version: &str,
    url: &str,
    note: String,
) -> Step {
    Step::Done(Row {
        component: component.to_owned(),
        line: line.to_owned(),
        status,
        current: current.to_owned(),
        version: version.to_owned(),
        url: url.to_owned(),
        note,
    })
}

#[allow(clippy::too_many_arguments)]
fn download_step(
    options: &Options,
    component: &str,
    line: &str,
    status: Status,
    current: &str,
    version: &str,
    url: &str,
) -> Step {
    let name = phprt_download::archive_name(url)
        .unwrap_or_else(|| format!("{component}-{version}-download"));
    Step::Download(Pending {
        component: component.to_owned(),
        line: line.to_owned(),
        status,
        current: current.to_owned(),
        version: version.to_owned(),
        url: url.to_owned(),
        // 和 install 的项目录一致：<缓存根>/<组件名>/<文件名>，同一个包能互相命中。
        dest: options.cache.join(component).join(name),
    })
}

/// 同一批里两个不同地址落到同一个缓存文件名时直接失败：否则两个任务写同一个
/// 文件，最后都会对同一个文件算哈希，把其中一条的 sha256 写错。install 的清单
/// 生成也有同样的检查（src/sources.rs）。
fn check_cache_names(pending: &[(usize, &Pending)]) -> Result<()> {
    let mut seen: BTreeMap<&Path, (&str, &str)> = BTreeMap::new();
    for (_, item) in pending {
        if let Some((other_component, other_url)) =
            seen.insert(item.dest.as_path(), (&item.component, &item.url))
            && other_url != item.url
        {
            bail!(
                "缓存文件名冲突: {}（{other_component} 用 {other_url}，{} 用 {}）",
                item.dest.display(),
                item.component,
                item.url
            );
        }
    }
    Ok(())
}

/// 一批下载结束后，按判断顺序逐条算哈希、写进 catalog。
fn apply_steps(
    options: &Options,
    backend: &mut Backend,
    report: &mut Report,
    steps: Vec<Step>,
) -> Result<()> {
    let pending: Vec<(usize, &Pending)> = steps
        .iter()
        .enumerate()
        .filter_map(|(index, step)| match step {
            Step::Download(item) => Some((index, item)),
            Step::Done(_) => None,
        })
        .collect();

    check_cache_names(&pending)?;

    let mut outcomes: Vec<Option<Outcome>> = (0..steps.len()).map(|_| None).collect();
    if !pending.is_empty() {
        let sources: Vec<Source> = pending
            .iter()
            .map(|(_, item)| Source {
                label: "upstream".to_owned(),
                name: phprt_download::archive_name(&item.url)
                    .unwrap_or_else(|| format!("{}-{}-download", item.component, item.version)),
                version: item.version.clone(),
                url: item.url.clone(),
                sha256: String::new(),
                archive: item.dest.clone(),
                unpack: item.dest.clone(),
                unpack_display: String::new(),
                rebuild_fresh: false,
            })
            .collect();
        let results = phprt_download::run_outcomes(&sources, &options.cache, &options.download)?;
        for ((index, _), outcome) in pending.iter().zip(results) {
            outcomes[*index] = Some(outcome);
        }
    }

    for (index, step) in steps.into_iter().enumerate() {
        match step {
            Step::Done(row) => report.push_row(row),
            Step::Download(item) => {
                let outcome = outcomes[index].take().expect("下载结果");
                apply_one(backend, report, &item, outcome);
            }
        }
    }
    Ok(())
}

fn apply_one(backend: &mut Backend, report: &mut Report, item: &Pending, outcome: Outcome) {
    if let Outcome::Failed(reason) = outcome {
        report.push(
            &item.component,
            &item.line,
            Status::Failed,
            &item.current,
            &item.version,
            &item.url,
            format!("下载失败: {reason}"),
        );
        return;
    }
    let digest = match phprt_download::sha256_file(&item.dest) {
        Ok(digest) => digest,
        Err(err) => {
            report.push(
                &item.component,
                &item.line,
                Status::Failed,
                &item.current,
                &item.version,
                &item.url,
                format!("算 sha256 失败: {err:#}"),
            );
            return;
        }
    };
    if item.status == Status::Filled {
        match backend.fill_sha256(&item.component, &item.line, &item.version, &digest) {
            Ok(true) => report.push(
                &item.component,
                &item.line,
                Status::Filled,
                &item.current,
                &item.version,
                "",
                String::new(),
            ),
            Ok(false) => {}
            Err(err) => report.push(
                &item.component,
                &item.line,
                Status::Failed,
                &item.current,
                &item.version,
                "",
                format!("回填失败: {err:#}"),
            ),
        }
        return;
    }
    match backend.append_patch(
        &item.component,
        &item.line,
        &catalog::Patch {
            version: item.version.clone(),
            url: item.url.clone(),
            sha256: digest,
        },
    ) {
        Ok(true) => report.push(
            &item.component,
            &item.line,
            item.status,
            &item.current,
            &item.version,
            &item.url,
            String::new(),
        ),
        Ok(false) => report.push(
            &item.component,
            &item.line,
            Status::Current,
            &item.current,
            &item.version,
            "",
            "catalog 里已有这个版本".to_owned(),
        ),
        Err(err) => report.push(
            &item.component,
            &item.line,
            Status::Failed,
            &item.current,
            &item.version,
            "",
            format!("写 {} 失败: {err:#}", backend.write_label()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summarize_for_test(
        doc: &DocumentMut,
        component: &str,
        steps: &[Step],
    ) -> (&'static str, Vec<String>) {
        let dir = std::env::temp_dir().join(format!(
            "phprt-upstream-summary-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("catalog.toml");
        crate::catalog::write(&path, doc).unwrap();
        let backend = Backend::load(&Origin::Catalog {
            recipes: dir.clone(),
        })
        .unwrap();
        let result = summarize(&backend, component, steps);
        let _ = std::fs::remove_dir_all(&dir);
        result
    }

    fn pending(component: &str, url: &str) -> Pending {
        let name = phprt_download::archive_name(url).expect("URL 有文件名");
        Pending {
            component: component.to_owned(),
            line: "1.0".to_owned(),
            status: Status::NewPatch,
            current: "0.9.0".to_owned(),
            version: "1.0.0".to_owned(),
            url: url.to_owned(),
            dest: PathBuf::from("/cache").join(name),
        }
    }

    #[test]
    fn different_urls_with_the_same_cache_name_are_rejected() {
        // GitHub tag 归档的文件名是裸的 <tag>.tar.gz，两个仓库同 tag 就会撞名。
        let items = [
            pending(
                "avif",
                "https://github.com/AOMediaCodec/libavif/archive/refs/tags/v1.4.2.tar.gz",
            ),
            pending(
                "other",
                "https://github.com/someone/other/archive/refs/tags/v1.4.2.tar.gz",
            ),
        ];
        let steps: Vec<(usize, &Pending)> = items.iter().enumerate().collect();
        let err = check_cache_names(&steps).unwrap_err();
        assert!(err.to_string().contains("缓存文件名冲突"), "{err}");
    }

    #[test]
    fn the_same_url_shares_one_cache_file() {
        let items = [
            pending("avif", "https://x/v1.4.2.tar.gz"),
            pending("avif", "https://x/v1.4.2.tar.gz"),
        ];
        let steps: Vec<(usize, &Pending)> = items.iter().enumerate().collect();
        assert!(check_cache_names(&steps).is_ok());
    }

    fn swoole_catalog() -> DocumentMut {
        r#"
[swoole]
"6.2" = [ { version = "6.2.5", url = "https://x/swoole-6.2.5.tgz", sha256 = "aa" } ]
"6.0" = [ { version = "6.0.2", url = "https://x/swoole-6.0.2.tgz", sha256 = "bb" } ]
"#
        .parse::<DocumentMut>()
        .unwrap()
    }

    #[test]
    fn summary_lists_each_line_with_its_result() {
        let doc = swoole_catalog();
        let steps = vec![
            done(
                "swoole",
                "6.2",
                Status::NewPatch,
                "6.2.5",
                "6.2.6",
                "",
                String::new(),
            ),
            done(
                "swoole",
                "6.0",
                Status::Current,
                "6.0.2",
                "",
                "",
                String::new(),
            ),
        ];
        let (mark, details) = summarize_for_test(&doc, "swoole", &steps);
        assert_eq!(mark, "✓");
        assert_eq!(details, ["6.2  6.2.5 → 6.2.6", "6.0  无更新 6.0.2"]);
    }

    #[test]
    fn summary_marks_failed_lines() {
        let doc = swoole_catalog();
        let steps = vec![done(
            "swoole",
            "6.2",
            Status::Failed,
            "6.2.5",
            "6.2.6",
            "",
            "查询失败: 超时".to_owned(),
        )];
        let (mark, details) = summarize_for_test(&doc, "swoole", &steps);
        assert_eq!(mark, "✗");
        assert_eq!(details, ["6.2  失败 6.2.6"]);
    }

    #[test]
    fn summary_keeps_the_local_version_for_missing_candidates() {
        let doc = swoole_catalog();
        let steps = vec![done(
            "swoole",
            "6.0",
            Status::NoCandidate,
            "6.0.2",
            "",
            "",
            "没有属于这条线的版本".to_owned(),
        )];
        let (_, details) = summarize_for_test(&doc, "swoole", &steps);
        assert_eq!(details, ["6.0  无候选（本地 6.0.2）"]);
    }

    #[test]
    fn line_filter_keeps_only_the_requested_component_and_line() {
        let all = vec!["1.1.1".to_owned(), "3.0".to_owned(), "3.5".to_owned()];
        let wanted = vec![("openssl".to_owned(), "3.5".to_owned())];
        assert_eq!(
            selected_lines(all.clone(), "openssl", &wanted),
            vec!["3.5".to_owned()]
        );
        assert!(selected_lines(all.clone(), "curl", &wanted).is_empty());
        assert_eq!(selected_lines(all, "openssl", &[]).len(), 3);
    }
}

/// 仓库自检：catalog 里的每个组件都必须有 upstream 脚本。
///
/// upstream 脚本服务 `catalog update` 和用户命令的主线补丁检查，构建不读它；漏加
/// 不会让构建失败，全量 sweep 记「跳过」，点名更新则失败。这里把「有下载源但没有
/// 查询规则」变成 `cargo test` 的硬失败，避免 catalog 加了组件却忘了补
/// `recipes/upstream/<名字>.star`。
///
/// 检查用的是当前 workspace 里真实的 `recipes/`（不是夹具），所以直接跑
/// `cargo test -p phprt-upstream` 就能看到缺口。
#[cfg(test)]
mod script_inventory {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use super::script::Script;

    /// workspace 根下的 recipes；`CARGO_MANIFEST_DIR` 是 `crates/upstream`。
    fn recipes() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../recipes")
    }

    /// catalog 的顶层 key 就是「需要下载源码的组件」全集：构建、工具、产品都从
    /// 这里取 version / url / sha256，构建期不会再有别的下载来源。
    fn catalog_components(recipes: &Path) -> BTreeSet<String> {
        let path = recipes.join("catalog.toml");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("读不到 {}：{err}", path.display()));
        let doc: toml_edit::DocumentMut = text
            .parse()
            .unwrap_or_else(|err| panic!("{} 不是合法 TOML：{err}", path.display()));
        doc.as_table()
            .iter()
            .map(|(key, _)| key.to_owned())
            .collect()
    }

    fn upstream_scripts(recipes: &Path) -> BTreeSet<String> {
        let dir = recipes.join("upstream");
        let mut names = BTreeSet::new();
        for entry in
            std::fs::read_dir(&dir).unwrap_or_else(|err| panic!("读不到 {}：{err}", dir.display()))
        {
            let path = entry.expect("读取 upstream 目录").path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("star") {
                continue;
            }
            let stem = path
                .file_stem()
                .expect("upstream 脚本有文件名")
                .to_string_lossy()
                .into_owned();
            names.insert(stem);
        }
        names
    }

    fn missing(left: &BTreeSet<String>, right: &BTreeSet<String>) -> Vec<String> {
        left.difference(right).cloned().collect()
    }

    #[test]
    fn every_catalog_component_has_an_upstream_script() {
        let recipes = recipes();
        let missing = missing(&catalog_components(&recipes), &upstream_scripts(&recipes));
        assert!(
            missing.is_empty(),
            "这些 catalog 组件没有 recipes/upstream/<名字>.star，全量更新会跳过它们、\n\
             点名更新会失败：\n  {}\n\
             补脚本的契约见 docs/CATALOG-UPDATE.md 4.1。",
            missing.join("\n  ")
        );
    }

    #[test]
    fn every_upstream_script_matches_a_catalog_component() {
        let recipes = recipes();
        let orphan = missing(&upstream_scripts(&recipes), &catalog_components(&recipes));
        assert!(
            orphan.is_empty(),
            "这些 recipes/upstream 脚本没有对应的 catalog 组件，永远不会被执行：\n  {}",
            orphan.join("\n  ")
        );
    }

    #[test]
    fn every_upstream_script_parses() {
        let recipes = recipes();
        for component in upstream_scripts(&recipes) {
            if let Err(err) = Script::load(&recipes, &component) {
                panic!("upstream/{component}.star 不合法：{err:#}");
            }
        }
    }

    fn package_source_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in
            std::fs::read_dir(dir).unwrap_or_else(|err| panic!("读不到 {}：{err}", dir.display()))
        {
            let path = entry.expect("读取 packages 目录").path();
            if path.is_dir() {
                package_source_files(&path, out);
            } else if path.file_name().and_then(|name| name.to_str()) == Some("source.toml") {
                out.push(path);
            }
        }
    }

    #[test]
    fn every_package_source_has_parsable_upstream() {
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let mut files = Vec::new();
        package_source_files(&packages, &mut files);
        files.sort();
        assert!(!files.is_empty(), "没有找到 packages/**/source.toml");
        for path in files {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("读不到 {}：{err}", path.display()));
            let doc: toml_edit::DocumentMut = text
                .parse()
                .unwrap_or_else(|err| panic!("{} 不是合法 TOML：{err}", path.display()));
            let table = doc
                .get("upstream")
                .and_then(|item| item.as_table())
                .unwrap_or_else(|| panic!("{} 缺少 [upstream]", path.display()));
            let field = |key: &str| {
                table
                    .get(key)
                    .and_then(|item| item.as_str())
                    .map(str::to_owned)
            };
            let component = path
                .parent()
                .and_then(|dir| dir.file_name())
                .and_then(|name| name.to_str())
                .unwrap_or("package");
            let url =
                field("url").unwrap_or_else(|| panic!("{} 缺少 upstream.url", path.display()));
            let link =
                field("link").unwrap_or_else(|| panic!("{} 缺少 upstream.link", path.display()));
            if let Err(err) = Script::from_upstream(
                component,
                &url,
                &link,
                field("version").as_deref(),
                field("join"),
            ) {
                panic!("{} 的 [upstream] 不合法：{err:#}", path.display());
            }
        }
    }
}
