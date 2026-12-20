//! Package 布局的源码在线更新：`catalog update` 与用户命令的主线补丁检查
//! 都写回 `packages/**/source.toml`，不再读写旧的 `recipes/catalog.toml`。
//!
//! 测试起一个本地 HTTP 服务模拟上游，不依赖外网。

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// 最小 HTTP 服务：发布列表和源码包，支持 Range 探测。
struct Server {
    base: String,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn start(releases: Vec<(String, Vec<String>)>, packages: Vec<(String, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("绑定测试端口");
        let port = listener.local_addr().expect("取测试端口").port();
        listener.set_nonblocking(true).expect("设置非阻塞");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let join = std::thread::spawn(move || {
            while !stop_thread.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let releases = releases.clone();
                        let packages = packages.clone();
                        std::thread::spawn(move || {
                            let _ = serve(stream, &releases, &packages);
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            stop,
            join: Some(join),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn serve(
    mut stream: TcpStream,
    releases: &[(String, Vec<String>)],
    packages: &[(String, Vec<u8>)],
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut parts = request.split_whitespace();
    let _method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/").to_string();
    let mut range = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("range")
        {
            range = Some(value.trim().to_owned());
        }
    }

    if let Some(query) = target.strip_prefix("/releases?version=") {
        if let Some((_, files)) = releases.iter().find(|(line, _)| line == query) {
            let mut body = String::from("{\"source\":[");
            for (index, file) in files.iter().enumerate() {
                if index > 0 {
                    body.push(',');
                }
                body.push_str(&format!("{{\"filename\":\"{file}\"}}"));
            }
            body.push_str("]}");
            return respond(
                &mut stream,
                "200 OK",
                &[
                    ("Content-Length", body.len().to_string()),
                    ("Content-Type", "application/json".to_owned()),
                ],
                body.as_bytes(),
            );
        }
        return respond(
            &mut stream,
            "404 Not Found",
            &[("Content-Length", "0".to_owned())],
            b"",
        );
    }

    let path = target.split('?').next().unwrap_or(&target);
    if path == "/listing/" {
        let mut dirs = std::collections::BTreeSet::new();
        for (name, _) in packages {
            if let Some((dir, _)) = name.split_once('/') {
                dirs.insert(dir.to_owned());
            }
        }
        let mut body = String::from("<html><body>\n");
        for dir in dirs {
            body.push_str(&format!("<a href=\"{dir}/\">{dir}/</a>\n"));
        }
        body.push_str("</body></html>\n");
        return respond(
            &mut stream,
            "200 OK",
            &[
                ("Content-Length", body.len().to_string()),
                ("Content-Type", "text/html".to_owned()),
            ],
            body.as_bytes(),
        );
    }
    if let Some(name) = path.strip_prefix("/files/")
        && let Some((_, payload)) = packages.iter().find(|(pkg, _)| pkg == name)
    {
        return serve_file(&mut stream, payload, range.as_deref());
    }
    if let Some((_, payload)) = packages
        .iter()
        .find(|(name, _)| path == format!("/dist/{name}"))
    {
        return serve_file(&mut stream, payload, range.as_deref());
    }
    respond(
        &mut stream,
        "404 Not Found",
        &[("Content-Length", "0".to_owned())],
        b"",
    )
}

fn serve_file(stream: &mut TcpStream, payload: &[u8], range: Option<&str>) -> std::io::Result<()> {
    let total = payload.len() as u64;
    if let Some((start, end)) = range.and_then(|value| parse_range(value, total)) {
        let start = start as usize;
        let end = end.min(total.saturating_sub(1)) as usize;
        let body = &payload[start..=end];
        return respond(
            stream,
            "206 Partial Content",
            &[
                ("Content-Length", body.len().to_string()),
                ("Content-Range", format!("bytes {start}-{end}/{total}")),
                ("Accept-Ranges", "bytes".to_owned()),
                ("ETag", "\"test\"".to_owned()),
            ],
            body,
        );
    }
    respond(
        stream,
        "200 OK",
        &[
            ("Content-Length", payload.len().to_string()),
            ("Accept-Ranges", "bytes".to_owned()),
            ("ETag", "\"test\"".to_owned()),
        ],
        payload,
    )
}

fn parse_range(value: &str, total: u64) -> Option<(u64, u64)> {
    let spec = value.strip_prefix("bytes=")?;
    let (start, end) = spec.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end.is_empty() {
        total - 1
    } else {
        end.parse().ok()?
    };
    Some((start, end.min(total - 1)))
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut response = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for (name, value) in headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    stream.write_all(response.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-catalog-package-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .expect("启动 phprt")
}

fn ok(root: &Path, args: &[&str]) -> String {
    let out = run(root, args);
    assert!(
        out.status.success(),
        "phprt {} 失败：\n{}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn sha_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn upstream_block(base: &str) -> String {
    format!(
        "\n[upstream]\n\
         url = \"{base}/releases?version={{line}}\"\n\
         link = \"\\\"filename\\\":\\\"(?P<link>demo-[0-9.]+\\\\.tar\\\\.gz)\\\"\"\n\
         version = \"demo-(?P<version>[0-9]+(?:\\\\.[0-9]+)*)\\\\.tar\\\\.gz\"\n\
         join = \"{base}/dist/{{link}}\"\n"
    )
}

#[test]
fn catalog_update_writes_each_package_source_file() {
    let payload_10 = b"demo 1.0.1 tarball payload\n".to_vec();
    let payload_11 = b"demo 1.1.1 tarball payload\n".to_vec();
    let server = Server::start(
        vec![
            (
                "1.0".to_owned(),
                vec![
                    "demo-1.0.0.tar.gz".to_owned(),
                    "demo-1.0.1.tar.gz".to_owned(),
                ],
            ),
            (
                "1.1".to_owned(),
                vec![
                    "demo-1.1.0.tar.gz".to_owned(),
                    "demo-1.1.1.tar.gz".to_owned(),
                ],
            ),
        ],
        vec![
            ("demo-1.0.1.tar.gz".to_owned(), payload_10.clone()),
            ("demo-1.1.1.tar.gz".to_owned(), payload_11.clone()),
        ],
    );
    let root = temp_root("multi-file");
    for (dir, id, series) in [("demo-1", "demo-1", "1.0"), ("demo-2", "demo-2", "1.1")] {
        write(
            &root,
            &format!("packages/product/{dir}/package.toml"),
            &format!(
                "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"{id}\"\nseries = [\"{series}\"]\nrecipe = \"demo.star\"\n"
            ),
        );
        write(
            &root,
            &format!("packages/product/{dir}/demo.star"),
            "TARGET = {}\n",
        );
        write(
            &root,
            &format!("packages/product/{dir}/source.toml"),
            &format!(
                "# {id} 的版本线。\n[versions.\"{series}\"]\nartifacts = [\n  {{ version = \"{series}.0\", url = \"{base}/dist/demo-{series}.0.tar.gz\", sha256 = \"old\" }},\n]\n{upstream}",
                base = server.base,
                upstream = upstream_block(&server.base),
            ),
        );
    }
    let p10 = root.join("packages/product/demo-1/source.toml");
    let p11 = root.join("packages/product/demo-2/source.toml");
    let before10 = fs::read_to_string(&p10).unwrap();
    let before11 = fs::read_to_string(&p11).unwrap();

    // dry-run 只探测，不改文件也不留备份。
    let out = ok(&root, &["catalog", "update", "--dry-run", "demo"]);
    assert!(out.contains("1.0  1.0.0 → 1.0.1"), "{out}");
    assert!(out.contains("1.1  1.1.0 → 1.1.1"), "{out}");
    assert!(out.contains("dry-run"), "{out}");
    assert_eq!(fs::read_to_string(&p10).unwrap(), before10);
    assert_eq!(fs::read_to_string(&p11).unwrap(), before11);
    assert!(!root.join(".phprt/backup").exists());

    // 真正更新：两个 source.toml 各写一条，旧补丁和注释、upstream 都保留。
    let out = ok(&root, &["catalog", "update", "demo"]);
    assert!(out.contains("demo 1.0: 1.0.0 → 1.0.1"), "{out}");
    assert!(out.contains("demo 1.1: 1.1.0 → 1.1.1"), "{out}");
    let text10 = fs::read_to_string(&p10).unwrap();
    let text11 = fs::read_to_string(&p11).unwrap();
    assert!(text10.starts_with("# demo-1 的版本线。"), "{text10}");
    assert!(
        text10.contains(&format!(
            "  {{ version = \"1.0.1\", url = \"{}/dist/demo-1.0.1.tar.gz\", sha256 = \"{}\" }}",
            server.base,
            sha_hex(&payload_10)
        )),
        "{text10}"
    );
    assert!(text10.contains("version = \"1.0.0\""), "{text10}");
    assert!(text10.contains("[upstream]"), "{text10}");
    assert!(
        text11.contains(&format!(
            "  {{ version = \"1.1.1\", url = \"{}/dist/demo-1.1.1.tar.gz\", sha256 = \"{}\" }}",
            server.base,
            sha_hex(&payload_11)
        )),
        "{text11}"
    );
    assert!(text11.contains("version = \"1.1.0\""), "{text11}");

    let backups: Vec<String> = fs::read_dir(root.join(".phprt/backup"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(backups.len(), 2, "{backups:?}");
    assert!(
        backups.iter().all(|name| name.ends_with("_source.toml")),
        "{backups:?}"
    );

    // 再跑一次没有更新，不写文件也不新增备份。
    let out = ok(&root, &["catalog", "update", "demo"]);
    assert!(out.contains("无更新 1.0.1"), "{out}");
    assert!(out.contains("无更新 1.1.1"), "{out}");
    assert_eq!(fs::read_dir(root.join(".phprt/backup")).unwrap().count(), 2);
    let _ = fs::remove_dir_all(&root);
}

fn minimal_product_fixture(root: &Path, base: &str, old_sha: &str) {
    for name in ["defs.star", "toolchain.toml", "images.toml"] {
        let dir = root.join("packages");
        fs::create_dir_all(&dir).unwrap();
        fs::copy(repo().join("packages").join(name), dir.join(name)).unwrap();
    }
    write(
        root,
        "bundles/platform/default.toml",
        "name = \"default\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n",
    );
    write(
        root,
        "packages/product/demo/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo\"\nseries = [\"1.0\"]\nrecipe = \"demo.star\"\n",
    );
    write(
        root,
        "packages/product/demo/demo.star",
        "PROFILE = product_profile(tools = [\"sh\"], audit = \"none\")\nTARGET = product(build = script(configure = [\"true\"], make = [\"true\"]), artifacts = [\"bin/demo\"], profile = PROFILE, desc = \"demo\")\n",
    );
    write(
        root,
        "packages/product/demo/source.toml",
        &format!(
            "# demo 源码。\n[versions.\"1.0\"]\nartifacts = [\n  {{ version = \"1.0.0\", url = \"{base}/dist/demo-1.0.0.tar.gz\", sha256 = \"{old_sha}\" }},\n]\n{upstream}",
            upstream = upstream_block(base),
        ),
    );
    write(
        root,
        "bundles/product/demo/demo@1.0.toml",
        "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n",
    );
}

#[test]
fn patch_check_refresh_updates_package_source_and_retries() {
    let payload_100 = b"demo 1.0.0 tarball payload\n".to_vec();
    let payload_101 = b"demo 1.0.1 tarball payload\n".to_vec();
    let server = Server::start(
        vec![(
            "1.0".to_owned(),
            vec![
                "demo-1.0.0.tar.gz".to_owned(),
                "demo-1.0.1.tar.gz".to_owned(),
            ],
        )],
        vec![
            ("demo-1.0.0.tar.gz".to_owned(), payload_100.clone()),
            ("demo-1.0.1.tar.gz".to_owned(), payload_101.clone()),
        ],
    );
    let root = temp_root("patch-check");
    minimal_product_fixture(&root, &server.base, &sha_hex(&payload_100));
    let source_path = root.join("packages/product/demo/source.toml");

    let out = ok(
        &root,
        &[
            "install",
            "demo@1.0",
            "--refresh",
            "--downloads",
            "--ui",
            "plain",
        ],
    );
    assert!(out.contains("[catalog] demo"), "{out}");
    assert!(out.contains("1.0  1.0.0 → 1.0.1"), "{out}");
    assert!(out.contains("source.toml 已更新，继续。"), "{out}");
    assert!(out.contains("已写入:"), "{out}");
    let text = fs::read_to_string(&source_path).unwrap();
    assert!(
        text.contains(&format!(
            "version = \"1.0.1\", url = \"{}/dist/demo-1.0.1.tar.gz\", sha256 = \"{}\"",
            server.base,
            sha_hex(&payload_101)
        )),
        "{text}"
    );
    assert!(text.contains("version = \"1.0.0\""), "{text}");
    // 备份文件名包含包目录名。
    let backups: Vec<String> = fs::read_dir(root.join(".phprt/backup"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert!(backups[0].ends_with("_demo_source.toml"), "{backups:?}");

    // 重算方案时默认补丁已经是 1.0.1。
    let plan = ok(&root, &["plan", "demo@1.0"]);
    assert!(plan.contains("product:demo@1.0.1"), "{plan}");
    let _ = fs::remove_dir_all(&root);
}

fn minimal_pinned_fixture(
    root: &Path,
    base: &str,
    product_sha: &str,
    dep_sha: &str,
    dep_pin: Option<&str>,
) {
    for name in ["defs.star", "toolchain.toml", "images.toml"] {
        let dir = root.join("packages");
        fs::create_dir_all(&dir).unwrap();
        fs::copy(repo().join("packages").join(name), dir.join(name)).unwrap();
    }
    write(
        root,
        "bundles/platform/default.toml",
        "name = \"default\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n",
    );
    write(
        root,
        "packages/dep/libdemo/package.toml",
        "schema = 1\nkind = \"dep\"\nname = \"libdemo\"\nid = \"libdemo\"\nrecipe = \"libdemo.star\"\n",
    );
    write(
        root,
        "packages/dep/libdemo/libdemo.star",
        r#"TARGET = dep(
    build = autoconf(
        configure = ["--prefix={tree}"],
        make = ["true", "true"],
    ),
    artifacts = ["lib/libdemo.a"],
    desc = "libdemo",
)
"#,
    );
    write(
        root,
        "packages/dep/libdemo/source.toml",
        &format!(
            "[versions.\"1.0\"]\nartifacts = [\n  {{ version = \"1.0.0\", url = \"{base}/dist/libdemo-1.0.0.tar.gz\", sha256 = \"{dep_sha}\" }},\n]\n\n[upstream]\nurl = \"{base}/releases?version=dep-{{line}}\"\nlink = \"\\\"filename\\\":\\\"(?P<link>demo-[0-9.]+\\\\.tar\\\\.gz)\\\"\"\nversion = \"demo-(?P<version>[0-9]+(?:\\\\.[0-9]+)*)\\\\.tar\\\\.gz\"\njoin = \"{base}/dist/{{link}}\"\n",
        ),
    );
    write(
        root,
        "packages/product/demo/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo\"\nseries = [\"1.0\"]\nrecipe = \"demo.star\"\n",
    );
    write(
        root,
        "packages/product/demo/demo.star",
        r#"PROFILE = product_profile(tools = ["sh"], audit = "none")
TARGET = product(
    needs = ["libdemo"],
    build = script(configure = ["true"], make = ["true"]),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo",
)
"#,
    );
    write(
        root,
        "packages/product/demo/source.toml",
        &format!(
            "[versions.\"1.0\"]\nartifacts = [\n  {{ version = \"1.0.0\", url = \"{base}/dist/demo-1.0.0.tar.gz\", sha256 = \"{product_sha}\" }},\n]\n{upstream}",
            upstream = upstream_block(base),
        ),
    );
    let dep_decl = match dep_pin {
        Some(pin) => format!("libdemo = {{ version = \"1.0\", pin = \"{pin}\" }}"),
        None => "libdemo = \"1.0\"".to_owned(),
    };
    write(
        root,
        "bundles/product/demo/demo@1.0.toml",
        &format!(
            "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n\n[deps]\n{dep_decl}\n"
        ),
    );
}

#[test]
fn patch_check_refresh_skips_bundle_pinned_dependency() {
    let payload_product = b"demo 1.0.0 tarball payload\n".to_vec();
    let payload_dep = b"libdemo 1.0.0 tarball payload\n".to_vec();
    let payload_new = b"demo 1.0.1 tarball payload\n".to_vec();
    let server = Server::start(
        vec![
            ("1.0".to_owned(), vec!["demo-1.0.0.tar.gz".to_owned()]),
            (
                "dep-1.0".to_owned(),
                vec![
                    "demo-1.0.0.tar.gz".to_owned(),
                    "demo-1.0.1.tar.gz".to_owned(),
                ],
            ),
        ],
        vec![
            ("demo-1.0.0.tar.gz".to_owned(), payload_product.clone()),
            ("libdemo-1.0.0.tar.gz".to_owned(), payload_dep.clone()),
            ("demo-1.0.1.tar.gz".to_owned(), payload_new.clone()),
        ],
    );
    let root = temp_root("patch-check-pin");
    minimal_pinned_fixture(
        &root,
        &server.base,
        &sha_hex(&payload_product),
        &sha_hex(&payload_dep),
        Some("1.0.0"),
    );
    let dep_source = root.join("packages/dep/libdemo/source.toml");
    let before = fs::read_to_string(&dep_source).unwrap();

    let out = ok(
        &root,
        &[
            "install",
            "demo@1.0",
            "--refresh",
            "--downloads",
            "--ui",
            "plain",
        ],
    );
    assert!(out.contains("[catalog] demo"), "{out}");
    assert!(
        !out.contains("[catalog] libdemo"),
        "pin 应跳过自动更新：\n{out}"
    );
    assert_eq!(fs::read_to_string(&dep_source).unwrap(), before);
    let plan = ok(&root, &["plan", "demo@1.0"]);
    let line = plan
        .lines()
        .find(|line| line.contains("dep:libdemo"))
        .unwrap_or_else(|| panic!("plan 缺少 dep:libdemo：\n{plan}"));
    assert!(line.contains("1.0.0"), "{line}");
    assert!(!line.contains("1.0.1"), "{line}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn patch_check_refresh_without_pin_still_updates_dependency() {
    let payload_product = b"demo 1.0.0 tarball payload\n".to_vec();
    let payload_dep = b"libdemo 1.0.0 tarball payload\n".to_vec();
    let payload_new = b"demo 1.0.1 tarball payload\n".to_vec();
    let server = Server::start(
        vec![
            ("1.0".to_owned(), vec!["demo-1.0.0.tar.gz".to_owned()]),
            (
                "dep-1.0".to_owned(),
                vec![
                    "demo-1.0.0.tar.gz".to_owned(),
                    "demo-1.0.1.tar.gz".to_owned(),
                ],
            ),
        ],
        vec![
            ("demo-1.0.0.tar.gz".to_owned(), payload_product.clone()),
            ("libdemo-1.0.0.tar.gz".to_owned(), payload_dep.clone()),
            ("demo-1.0.1.tar.gz".to_owned(), payload_new.clone()),
        ],
    );
    let root = temp_root("patch-check-no-pin");
    minimal_pinned_fixture(
        &root,
        &server.base,
        &sha_hex(&payload_product),
        &sha_hex(&payload_dep),
        None,
    );
    let dep_source = root.join("packages/dep/libdemo/source.toml");

    let out = ok(
        &root,
        &[
            "install",
            "demo@1.0",
            "--refresh",
            "--downloads",
            "--ui",
            "plain",
        ],
    );
    assert!(out.contains("[catalog] libdemo"), "{out}");
    assert!(out.contains("1.0  1.0.0 → 1.0.1"), "{out}");
    let text = fs::read_to_string(&dep_source).unwrap();
    assert!(text.contains("version = \"1.0.1\""), "{text}");
    let plan = ok(&root, &["plan", "demo@1.0"]);
    let line = plan
        .lines()
        .find(|line| line.contains("dep:libdemo"))
        .unwrap_or_else(|| panic!("plan 缺少 dep:libdemo：\n{plan}"));
    assert!(line.contains("1.0.1"), "{line}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn catalog_update_supports_multiple_named_upstreams_per_line() {
    let payload_180 = b"demo 18.0 payload\n".to_vec();
    let payload_181 = b"demo 18.1 payload\n".to_vec();
    let payload_190 = b"demo 19.0 payload\n".to_vec();
    let payload_191 = b"demo 19.1 payload\n".to_vec();
    let server = Server::start(
        Vec::new(),
        vec![
            ("v18.0/demo-18.0.tar.bz2".to_owned(), payload_180.clone()),
            ("v18.1/demo-18.1.tar.bz2".to_owned(), payload_181.clone()),
            ("v19.0/demo-19.0.tar.bz2".to_owned(), payload_190.clone()),
            ("v19.1/demo-19.1.tar.bz2".to_owned(), payload_191.clone()),
        ],
    );
    let root = temp_root("multi-upstreams");
    write(
        &root,
        "packages/product/demo/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo\"\nseries = [\"18\", \"19\"]\nrecipe = \"demo.star\"\n",
    );
    write(&root, "packages/product/demo/demo.star", "TARGET = {}\n");
    let source_path = root.join("packages/product/demo/source.toml");
    let template = r#"# demo 多 upstream 示例。
[versions."18"]
upstream = "pg18"
artifacts = [
  { version = "18.0", url = "BASE/files/v18.0/demo-18.0.tar.bz2", sha256 = "old18" },
]

[versions."19"]
upstream = "pg19"
artifacts = [
  { version = "19.0", url = "BASE/files/v19.0/demo-19.0.tar.bz2", sha256 = "old19" },
]

# 18 线只匹配 18.x，19 线只匹配 19.x。
[upstreams.pg18]
url = "BASE/listing/"
link = 'href="v(?P<link>18\.[0-9]+)/"'
version = '^(?P<version>18\.[0-9]+)$'
join = "BASE/files/v{link}/demo-{link}.tar.bz2"

[upstreams.pg19]
url = "BASE/listing/"
link = 'href="v(?P<link>19\.[0-9]+)/"'
version = '^(?P<version>19\.[0-9]+)$'
join = "BASE/files/v{link}/demo-{link}.tar.bz2"
"#;
    write(
        &root,
        "packages/product/demo/source.toml",
        &template.replace("BASE", &server.base),
    );

    let out = ok(&root, &["catalog", "update", "--dry-run", "demo"]);
    assert!(out.contains("18  18.0 → 18.1"), "{out}");
    assert!(out.contains("19  19.0 → 19.1"), "{out}");
    assert_eq!(
        fs::read_to_string(&source_path).unwrap(),
        template.replace("BASE", &server.base)
    );

    let out = ok(&root, &["catalog", "update", "demo"]);
    assert!(out.contains("demo 18: 18.0 → 18.1"), "{out}");
    assert!(out.contains("demo 19: 19.0 → 19.1"), "{out}");
    let text = fs::read_to_string(&source_path).unwrap();
    assert!(text.starts_with("# demo 多 upstream 示例。"), "{text}");
    assert!(text.contains("upstream = \"pg18\""), "{text}");
    assert!(text.contains("upstream = \"pg19\""), "{text}");
    assert!(
        text.contains("# 18 线只匹配 18.x，19 线只匹配 19.x。"),
        "{text}"
    );
    assert!(text.contains("[upstreams.pg18]"), "{text}");
    assert!(text.contains("[upstreams.pg19]"), "{text}");
    assert!(
        text.contains(&format!(
            "  {{ version = \"18.1\", url = \"{}/files/v18.1/demo-18.1.tar.bz2\", sha256 = \"{}\" }}",
            server.base,
            sha_hex(&payload_181)
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "  {{ version = \"19.1\", url = \"{}/files/v19.1/demo-19.1.tar.bz2\", sha256 = \"{}\" }}",
            server.base,
            sha_hex(&payload_191)
        )),
        "{text}"
    );
    assert!(text.contains("version = \"18.0\""), "{text}");
    assert!(text.contains("version = \"19.0\""), "{text}");
    assert_eq!(fs::read_dir(root.join(".phprt/backup")).unwrap().count(), 1);

    let out = ok(&root, &["catalog", "update", "demo"]);
    assert!(out.contains("无更新 18.1"), "{out}");
    assert!(out.contains("无更新 19.1"), "{out}");
    assert_eq!(fs::read_dir(root.join(".phprt/backup")).unwrap().count(), 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn catalog_update_still_updates_catalog_when_bundle_pins_dependency() {
    let payload_product = b"demo 1.0.0 tarball payload\n".to_vec();
    let payload_dep = b"libdemo 1.0.0 tarball payload\n".to_vec();
    let payload_new = b"demo 1.0.1 tarball payload\n".to_vec();
    let server = Server::start(
        vec![
            ("1.0".to_owned(), vec!["demo-1.0.0.tar.gz".to_owned()]),
            (
                "dep-1.0".to_owned(),
                vec![
                    "demo-1.0.0.tar.gz".to_owned(),
                    "demo-1.0.1.tar.gz".to_owned(),
                ],
            ),
        ],
        vec![
            ("demo-1.0.0.tar.gz".to_owned(), payload_product.clone()),
            ("libdemo-1.0.0.tar.gz".to_owned(), payload_dep.clone()),
            ("demo-1.0.1.tar.gz".to_owned(), payload_new.clone()),
        ],
    );
    let root = temp_root("catalog-update-pinned");
    minimal_pinned_fixture(
        &root,
        &server.base,
        &sha_hex(&payload_product),
        &sha_hex(&payload_dep),
        Some("1.0.0"),
    );
    let dep_source = root.join("packages/dep/libdemo/source.toml");

    // pin 只锁 Bundle 使用时的版本；catalog update 仍照常把上游新补丁写回 source.toml。
    let out = ok(&root, &["catalog", "update", "libdemo"]);
    assert!(out.contains("libdemo 1.0: 1.0.0 → 1.0.1"), "{out}");
    let text = fs::read_to_string(&dep_source).unwrap();
    assert!(text.contains("version = \"1.0.1\""), "{text}");
    assert!(text.contains("version = \"1.0.0\""), "{text}");

    // 使用时仍按 Bundle pin 选择 1.0.0，不会因为 catalog 已有 1.0.1 而升上去。
    let plan = ok(&root, &["plan", "demo@1.0"]);
    let line = plan
        .lines()
        .find(|line| line.contains("dep:libdemo"))
        .unwrap_or_else(|| panic!("plan 缺少 dep:libdemo：\n{plan}"));
    assert!(line.contains("1.0.0"), "{line}");
    assert!(!line.contains("1.0.1"), "{line}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn catalog_update_fill_sha256_repairs_package_source() {
    let payload = b"demo 1.0.0 tarball payload\n".to_vec();
    let server = Server::start(
        vec![("1.0".to_owned(), vec!["demo-1.0.0.tar.gz".to_owned()])],
        vec![("demo-1.0.0.tar.gz".to_owned(), payload.clone())],
    );
    let root = temp_root("fill-sha");
    write(
        &root,
        "packages/product/demo/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo\"\nseries = [\"1.0\"]\nrecipe = \"demo.star\"\n",
    );
    write(&root, "packages/product/demo/demo.star", "TARGET = {}\n");
    let source_path = root.join("packages/product/demo/source.toml");
    write(
        &root,
        "packages/product/demo/source.toml",
        &format!(
            "[versions.\"1.0\"]\nartifacts = [\n  {{ version = \"1.0.0\", url = \"{}/dist/demo-1.0.0.tar.gz\" }},\n]\n{upstream}",
            server.base,
            upstream = upstream_block(&server.base),
        ),
    );
    let out = ok(&root, &["catalog", "update", "--fill-sha256", "demo"]);
    assert!(out.contains("回填 sha256 1.0.0"), "{out}");
    let text = fs::read_to_string(&source_path).unwrap();
    assert!(
        text.contains(&format!("sha256 = \"{}\"", sha_hex(&payload))),
        "{text}"
    );
    assert!(text.contains("[upstream]"), "{text}");
    // 第二遍没有缺失、也没有更新，不再写。
    let out = ok(&root, &["catalog", "update", "demo"]);
    assert!(out.contains("无更新 1.0.0"), "{out}");
    let _ = fs::remove_dir_all(&root);
}
