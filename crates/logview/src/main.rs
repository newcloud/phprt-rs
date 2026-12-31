//! phprt-logview：在浏览器里查看 `phprt --log-batch <名字>` 写出的批次日志。
//!
//! 只读一个根目录（默认按 `--root` 下的 `phprt.toml` / `phprt.local.toml` 算出
//! `<build-dir>/logs`，和 phprt 的 `runlog` 同一条规则），每个子目录是一个批次。不写任何文件：
//!
//! - `/` 页面：左侧批次列表，右侧批次里的文件和在线 tail；
//! - `/api/batches` 批次列表（含 `batch.json`）；
//! - `/api/files?batch=` 批次里的日志文件；
//! - `/api/read?batch=&file=&offset=[&end=]`：从 `offset` 读最多 100 KB；`offset < 0`
//!   取文件末尾；给 `end` 时读以 `end` 结尾的一页，页面往上滚时用。
//!
//! HTTP 只用标准库：每个连接一个线程，读完请求头、按 Content-Length 回包、关闭连接。

use std::fs::{self, File, Metadata};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::UNIX_EPOCH;

use clap::Parser;
use serde_json::{Value, json};

/// 根目录覆盖，和 phprt 的 `runlog::ENV_ROOT` 相同。
const ENV_ROOT: &str = "PHPRT_LOG_ROOT";
/// 批次元数据文件名，和 phprt 的 `runlog::META` 相同。
const META: &str = "batch.json";
/// 浏览器一次只拿这么多字节：默认是文件末尾这一段，往上滚再读前面的一段。
const CHUNK: u64 = 100 * 1024;
/// 请求头上限；超出当作坏请求。
const MAX_HEAD: usize = 16 * 1024;

#[derive(Parser)]
#[command(
    name = "phprt-logview",
    version,
    about = "在浏览器里查看 phprt --log-batch 写出的批次日志"
)]
struct Cli {
    /// 批次日志根目录；默认 `<root>/<build-dir>/logs`，PHPRT_LOG_ROOT 可覆盖
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,
    /// 项目根目录，用来读 phprt.toml / phprt.local.toml 里的构建目录配置
    #[arg(long, value_name = "ROOT", default_value = ".")]
    root: PathBuf,
    /// 监听地址；默认 127.0.0.1:8099。要让其它机器（如 Tailscale）访问写 0.0.0.0:8099
    #[arg(long, value_name = "ADDR:PORT", default_value = "127.0.0.1:8099")]
    listen: String,
}

fn main() {
    let cli = Cli::parse();
    let dir = cli
        .dir
        .or_else(root_from_env)
        .unwrap_or_else(|| build_logs_dir(&cli.root));
    // 根目录还没建（从没跑过带 --log-batch 的命令）时先建好，页面才能列出空列表。
    if let Err(err) = fs::create_dir_all(&dir) {
        exit_with(format!("建不了 {}: {err}", dir.display()));
    }
    let listener = TcpListener::bind(&cli.listen)
        .unwrap_or_else(|err| exit_with(format!("监听 {} 失败: {err}", cli.listen)));
    eprintln!("批次日志目录: {}", dir.display());
    eprintln!("浏览器打开: http://{}", display_listen(&cli.listen));
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(_) => continue,
        };
        let dir = dir.clone();
        thread::spawn(move || serve(stream, &dir));
    }
}

fn exit_with(message: impl AsRef<str>) -> ! {
    eprintln!("error: {}", message.as_ref());
    std::process::exit(1)
}

/// 环境变量覆盖根目录。
fn root_from_env() -> Option<PathBuf> {
    std::env::var_os(ENV_ROOT)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// 按项目根下的 phprt.toml / phprt.local.toml 算 `<build-dir>/logs`：
/// `local_build_dir` 优先，否则 `local_internal_dir/build`（默认 `.phprt/build`）。
/// 只看和构建目录有关的两项；文件不存在或没写就用默认值。
fn build_logs_dir(root: &Path) -> PathBuf {
    let mut internal = String::new();
    let mut build = String::new();
    for file in ["phprt.toml", "phprt.local.toml"] {
        let path = root.join(file);
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let table: toml::Table = match text.parse() {
            Ok(table) => table,
            Err(err) => exit_with(format!("{} 不是合法的 TOML: {err}", path.display())),
        };
        for (key, slot) in [
            ("local_internal_dir", &mut internal),
            ("local_build_dir", &mut build),
        ] {
            if let Some(value) = table.get(key) {
                let Some(text) = value.as_str() else {
                    exit_with(format!("{}: {key} 必须是字符串", path.display()));
                };
                *slot = text.trim().trim_end_matches(['/', '\\']).to_owned();
            }
        }
    }
    let internal = if internal.is_empty() {
        ".phprt".to_owned()
    } else {
        internal
    };
    let build = if build.is_empty() {
        format!("{internal}/build")
    } else {
        build
    };
    let build = Path::new(&build);
    let base = if build.is_absolute() {
        build.to_path_buf()
    } else {
        root.join(build)
    };
    base.join("logs")
}

/// `0.0.0.0` 不能直接点开，提示用本机地址。
fn display_listen(listen: &str) -> String {
    match listen.strip_prefix("0.0.0.0:") {
        Some(port) => format!("127.0.0.1:{port}（其它机器用本机 IP:{port}）"),
        None => listen.to_owned(),
    }
}

struct Request {
    path: String,
    query: Vec<(String, String)>,
}

impl Request {
    fn param(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }
}

fn serve(mut stream: TcpStream, root: &Path) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let response = match request.path.as_str() {
        "/" => text("200 OK", "text/html; charset=utf-8", INDEX),
        "/api/batches" => json(&batches(root)),
        "/api/files" => match named(&request, "batch") {
            Some(batch) => json(&files(root, &batch)),
            None => bad_request("batch"),
        },
        "/api/read" => read_route(root, &request),
        _ => text("404 Not Found", "text/plain; charset=utf-8", "not found\n"),
    };
    let _ = stream.write_all(&response);
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut head = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        head.extend_from_slice(&chunk[..n]);
        if let Some(at) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if head.len() > MAX_HEAD {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&head[..end]).into_owned();
    let mut parts = head.split('\r').next()?.split(' ');
    let method = parts.next()?;
    let target = parts.next()?;
    if method != "GET" {
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Some(Request {
        path: decode(path, false),
        query: query
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                (decode(name, true), decode(value, true))
            })
            .collect(),
    })
}

/// 百分号解码；查询串里的 `+` 是空格。
fn decode(text: &str, plus_is_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = &text[index + 1..index + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            b'+' if plus_is_space => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn text(status: &str, content_type: &str, body: &str) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(body.as_bytes());
    response
}

fn json(value: &Value) -> Vec<u8> {
    text(
        "200 OK",
        "application/json; charset=utf-8",
        &value.to_string(),
    )
}

fn bad_request(param: &str) -> Vec<u8> {
    text(
        "400 Bad Request",
        "application/json; charset=utf-8",
        &json!({ "error": format!("缺少或非法的参数: {param}") }).to_string(),
    )
}

/// 取查询参数，并要求它是一个目录名（非空、不含 `/`、不是 `.` / `..`）。
fn named(request: &Request, key: &str) -> Option<String> {
    let value = request.param(key)?;
    let valid = !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains(['/', '\\'])
        && !value.chars().any(char::is_control);
    valid.then(|| value.to_owned())
}

fn mtime(meta: &Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|passed| passed.as_secs())
        .unwrap_or(0)
}

/// 批次列表，新的在前；`batch.json` 存在时带上它的字段。
/// `status` 还是 `running` 但进程已经不在了，按 `interrupted` 显示（被 kill、panic）。
fn batches(root: &Path) -> Value {
    let mut list: Vec<Value> = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return json!({ "root": root.display().to_string(), "batches": list });
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(entry_meta) = entry.metadata() else {
            continue;
        };
        let meta_text = fs::read_to_string(entry.path().join(META)).ok();
        let meta: Value = meta_text
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null);
        let mut status = meta["status"].as_str().unwrap_or("unknown").to_owned();
        let mut running = false;
        if status == "running" {
            let pid = meta["pid"].as_u64().unwrap_or(0);
            running = PathBuf::from(format!("/proc/{pid}")).exists();
            if !running {
                status = "interrupted".to_owned();
            }
        }
        // 任务名：phprt 写的 name（--log-batch 的值或命令行）；没有 batch.json 时用目录名。
        let title = meta["name"].as_str().unwrap_or(&name).to_owned();
        list.push(json!({
            "name": name,
            "title": title,
            "mtime": mtime(&entry_meta),
            "status": status,
            "label": label(&status),
            "running": running,
            "argv": meta["argv"],
            "start": meta["start"],
            "end": meta["end"],
            "exit_code": meta["exit_code"],
            "dir": meta["dir"],
        }));
    }
    list.sort_by(|a, b| {
        b["mtime"]
            .as_u64()
            .cmp(&a["mtime"].as_u64())
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    json!({ "root": root.display().to_string(), "batches": list })
}

fn label(status: &str) -> &'static str {
    match status {
        "running" => "运行中",
        "ok" => "完成",
        "failed" => "失败",
        "interrupted" => "中断",
        _ => "未知",
    }
}

/// 批次目录里的普通文件（不跟软链），`console.log` 排最前。
fn files(root: &Path, batch: &str) -> Value {
    let mut list: Vec<(Value, u64, String)> = Vec::new();
    if let Ok(entries) = fs::read_dir(root.join(batch)) {
        for entry in entries.flatten() {
            // 用 symlink_metadata：软链指向批次目录之外的不列。
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() || entry.file_name().to_string_lossy().ends_with(".tmp") {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            list.push((
                json!({ "name": name, "size": meta.len(), "mtime": mtime(&meta) }),
                u64::from(name != "console.log"),
                name.clone(),
            ));
        }
    }
    list.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
    json!(
        list.into_iter()
            .map(|(value, _, _)| value)
            .collect::<Vec<_>>()
    )
}

/// 读一个窗口：`offset` 起、最多 `CHUNK` 字节；`offset < 0` 或超过文件长度
/// （文件被重建、变短）时取末尾一段并标 `reset`，页面据此清空重画。
/// 给了 `end` 则向前翻页：窗口以 `end` 结尾，页面往上滚时用它读前面的内容。
fn read_route(root: &Path, request: &Request) -> Vec<u8> {
    let (Some(batch), Some(file)) = (named(request, "batch"), named(request, "file")) else {
        return bad_request("batch / file");
    };
    let offset: i64 = request
        .param("offset")
        .and_then(|value| value.parse().ok())
        .unwrap_or(-1);
    let end: Option<u64> = request.param("end").and_then(|value| value.parse().ok());
    let path = root.join(&batch).join(&file);
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return json(&json!({ "error": "文件不存在" }));
    };
    if !meta.is_file() {
        return json(&json!({ "error": "不是普通文件" }));
    }
    let Ok(mut input) = File::open(&path) else {
        return json(&json!({ "error": "打不开文件" }));
    };
    let size = meta.len();
    let (start, limit, reset) = window(size, offset, end, CHUNK);
    let mut data = Vec::new();
    if input.seek(SeekFrom::Start(start)).is_ok() {
        let _ = input.take(limit).read_to_end(&mut data);
    }
    // 翻页和末尾窗口都从整行开始：丢掉窗口开头的半行。
    let start = if reset || end.is_some() {
        align_start(start, &mut data)
    } else {
        start
    };
    // 不在多字节字符中间断开：截掉末尾不完整的 UTF-8 序列，下次从截掉处继续。
    let safe = (0..=3)
        .find(|trim| std::str::from_utf8(&data[..data.len() - trim]).is_ok())
        .map(|trim| data.len() - trim)
        .unwrap_or(data.len());
    json(&json!({
        "size": size,
        "start": start,
        "reset": reset,
        "next": start + safe as u64,
        "text": String::from_utf8_lossy(&data[..safe]),
    }))
}

/// 窗口的起点、读取上限和是否重置。
fn window(size: u64, offset: i64, end: Option<u64>, chunk: u64) -> (u64, u64, bool) {
    match end {
        Some(end) => {
            let end = end.min(size);
            let start = end.saturating_sub(chunk);
            (start, end - start, false)
        }
        None if offset < 0 || offset as u64 > size => (size.saturating_sub(chunk), chunk, true),
        None => (offset as u64, chunk, false),
    }
}

/// 从 `start` 起丢到第一个换行之后，返回新的起点；窗口里没有换行就原样保留。
fn align_start(start: u64, data: &mut Vec<u8>) -> u64 {
    if start == 0 {
        return 0;
    }
    match data.iter().position(|&byte| byte == b'\n') {
        Some(nl) => {
            data.drain(..=nl);
            start + nl as u64 + 1
        }
        None => start,
    }
}

const INDEX: &str = include_str!("index.html");

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("phprt-logview-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn query_decoding() {
        assert_eq!(decode("a%20b%2Fc", false), "a b/c");
        assert_eq!(decode("a+b", true), "a b");
        assert_eq!(decode("a+b", false), "a+b");
        assert_eq!(decode("%e4%b8%ad", false), "中");
        assert_eq!(decode("%zz", false), "%zz");
        assert_eq!(decode("%e4", false), "\u{fffd}");
    }

    /// 把响应体解析成 JSON。
    fn body(response: &[u8]) -> Value {
        let at = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        serde_json::from_slice(&response[at + 4..]).unwrap()
    }

    fn read(dir: &Path, query: &[(&str, &str)]) -> Value {
        body(&read_route(
            dir,
            &Request {
                path: "/api/read".to_owned(),
                query: query
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
        ))
    }

    #[test]
    fn batch_and_file_names_must_be_single_components() {
        let dir = temp("names");
        fs::create_dir_all(dir.join("ok")).unwrap();
        fs::write(dir.join("ok/console.log"), "x").unwrap();
        fs::write(dir.join("secret"), "x").unwrap();
        // 目录之外的文件不能借 batch / file 读到。
        std::os::unix::fs::symlink(dir.join("secret"), dir.join("ok/leak")).unwrap();
        assert_eq!(
            read(
                &dir,
                &[("batch", "ok"), ("file", "console.log"), ("offset", "0")]
            )["text"],
            "x"
        );
        for bad in [
            vec![("batch", "ok"), ("file", "secret")],
            vec![("batch", "ok"), ("file", "leak")],
            vec![("batch", ".."), ("file", "secret")],
            vec![("batch", "ok"), ("file", "")],
            vec![("batch", "")],
        ] {
            assert!(read(&dir, &bad).get("error").is_some(), "{bad:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_window_is_the_tail_and_resets() {
        let dir = temp("tail");
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("b/console.log"), "l1\nl2\n").unwrap();
        let tail = read(
            &dir,
            &[("batch", "b"), ("file", "console.log"), ("offset", "-1")],
        );
        // 文件比一个窗口短：从头开始。
        assert_eq!(tail["reset"], true);
        assert_eq!(tail["start"], 0);
        assert_eq!(tail["next"], 6);
        assert_eq!(tail["text"], "l1\nl2\n");
        let forward = read(
            &dir,
            &[("batch", "b"), ("file", "console.log"), ("offset", "3")],
        );
        assert_eq!(forward["reset"], false);
        assert_eq!(forward["text"], "l2\n");
        // 超过文件长度（文件被重建）时回到末尾。
        let gone = read(
            &dir,
            &[("batch", "b"), ("file", "console.log"), ("offset", "99")],
        );
        assert_eq!(gone["reset"], true);
        assert_eq!(gone["start"], 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_starts_before_end_and_aligns_to_a_line() {
        // 文件 "aaa\nbbbb\ncc\n"（12 字节），窗口 6 字节。
        let (start, limit, reset) = window(12, -1, Some(11), 6);
        assert_eq!((start, limit, reset), (5, 6, false));
        let mut data = b"bb\ncc\n"[..].to_vec();
        // 以 end=11 结尾的窗口从 start=5 起是半行 "bb"，对齐到下一行开头。
        assert_eq!(align_start(start, &mut data), 8);
        assert_eq!(data, b"cc\n");
        // 窗口从文件头开始时不对齐。
        let mut head = b"aaa\nbb".to_vec();
        assert_eq!(align_start(0, &mut head), 0);
        assert_eq!(head, b"aaa\nbb");
        // 窗口里没有换行：原样保留。
        let mut none = b"abcdef".to_vec();
        assert_eq!(align_start(6, &mut none), 6);
        assert_eq!(none, b"abcdef");
    }

    #[test]
    fn paging_backwards_reads_the_lines_before_a_boundary() {
        let dir = temp("before");
        fs::create_dir_all(dir.join("b")).unwrap();
        let text = "l1\nl2\nl3\nl4\n";
        fs::write(dir.join("b/console.log"), text).unwrap();
        // 末尾窗口覆盖整个文件；以 start=6 为界向前翻，拿到之前的行。
        let before = read(
            &dir,
            &[
                ("batch", "b"),
                ("file", "console.log"),
                ("offset", "6"),
                ("end", "6"),
            ],
        );
        assert_eq!(before["reset"], false);
        assert_eq!(before["start"], 0);
        assert_eq!(before["next"], 6);
        assert_eq!(before["text"], "l1\nl2\n");
        // end 超过文件长度时按文件长度算。
        let clamped = read(
            &dir,
            &[
                ("batch", "b"),
                ("file", "console.log"),
                ("offset", "0"),
                ("end", "999"),
            ],
        );
        assert_eq!(clamped["next"], text.len() as u64);
        assert_eq!(clamped["text"], text);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunk_ends_on_a_character_boundary() {
        let dir = temp("utf8");
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("b/console.log"), "中文").unwrap();
        let value = read(
            &dir,
            &[("batch", "b"), ("file", "console.log"), ("offset", "0")],
        );
        assert_eq!(value["text"], "中文");
        assert_eq!(value["next"], 6);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn batches_read_meta_and_sort_newest_first() {
        let dir = temp("batches");
        fs::create_dir_all(dir.join("old")).unwrap();
        fs::write(
            dir.join("old/batch.json"),
            r#"{"name":"old","argv":["phprt","install"],"pid":999999999,"start":1,"status":"running"}"#,
        )
        .unwrap();
        fs::create_dir_all(dir.join("new")).unwrap();
        fs::write(
            dir.join("new/batch.json"),
            r#"{"name":"new","argv":["phprt","plan"],"pid":1,"start":2,"end":3,"status":"ok","exit_code":0}"#,
        )
        .unwrap();
        // new 后建，目录时间更新，排前面。
        let value = batches(&dir);
        let list = value["batches"].as_array().unwrap();
        assert_eq!(list[0]["name"], "new");
        assert_eq!(list[0]["title"], "new");
        assert_eq!(list[0]["status"], "ok");
        assert_eq!(list[0]["label"], "完成");
        // pid 不存在的 running 批次按中断显示。
        assert_eq!(list[1]["status"], "interrupted");
        assert_eq!(list[1]["running"], false);
        assert_eq!(value["root"], dir.display().to_string());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_puts_console_first_and_skips_tmp() {
        let dir = temp("files");
        fs::create_dir_all(dir.join("b")).unwrap();
        for name in ["z.log", "console.log", "batch.json", "batch.json.tmp"] {
            fs::write(dir.join("b").join(name), "x").unwrap();
        }
        let listed = files(&dir, "b");
        let names: Vec<&str> = listed
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["console.log", "batch.json", "z.log"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_dir_follows_phprt_toml_build_dir() {
        let root = temp("toml-root");
        assert_eq!(build_logs_dir(&root), root.join(".phprt/build/logs"));
        fs::write(root.join("phprt.toml"), "local_build_dir = \"build\"\n").unwrap();
        assert_eq!(build_logs_dir(&root), root.join("build/logs"));
        fs::write(
            root.join("phprt.local.toml"),
            "local_build_dir = \"/tmp/other-build\"\n",
        )
        .unwrap();
        assert_eq!(
            build_logs_dir(&root),
            PathBuf::from("/tmp/other-build/logs")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn http_serves_page_and_batches() {
        let dir = temp("http");
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("b/console.log"), "hello").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let root = dir.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serve(stream, &root);
            }
        });
        let get = |target: &str| -> String {
            let mut stream = TcpStream::connect(addr).unwrap();
            write!(stream, "GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        };
        let page = get("/");
        assert!(page.starts_with("HTTP/1.1 200 OK"));
        assert!(page.contains("<!doctype html>"));
        let list = get("/api/batches");
        assert!(list.contains("\"name\":\"b\""));
        let tail = get("/api/read?batch=b&file=console.log&offset=0");
        assert!(tail.contains("\"text\":\"hello\""));
        assert!(get("/nope").starts_with("HTTP/1.1 404"));
        assert!(get("/api/files").starts_with("HTTP/1.1 400"));
        let _ = fs::remove_dir_all(&dir);
    }
}
