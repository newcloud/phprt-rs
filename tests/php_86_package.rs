//! PHP 8.6 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 临时资源根的 `recipes/` 只有空 `catalog.toml`，`packages/` 和 `bundles/`
//! 指向仓库新布局，用来证明 `php@8.6` 的 plan/list/add/remove 都走新路径。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-php86-package-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    symlink(repo().join("packages"), root.join("packages")).unwrap();
    symlink(repo().join("bundles"), root.join("bundles")).unwrap();
    root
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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn php_86_commands_work_without_legacy_recipes() {
    let root = isolated_root();
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(plan.contains("product:php@8.6.1"), "{plan}");
    assert!(plan.contains("component:openssl"), "{plan}");
    assert!(plan.contains("--with-openssl-argon2"), "{plan}");
    assert!(plan.contains("dep:libcurl"), "{plan}");
    assert!(plan.contains("dep:sqlite"), "{plan}");
    assert!(plan.contains("dep:libzip"), "{plan}");
    assert!(plan.contains("--disable-gd"), "{plan}");
    assert!(plan.contains("--disable-intl"), "{plan}");
    assert!(plan.contains("sed -i"), "{plan}");
    assert!(plan.contains("$LDFLAGS"), "{plan}");
    assert!(plan.contains("bin/php-config"), "{plan}");
    for (name, flag) in [
        ("bcmath", "--enable-bcmath"),
        ("calendar", "--enable-calendar"),
        ("ctype", "--enable-ctype"),
        ("exif", "--enable-exif"),
        ("fileinfo", "--enable-fileinfo"),
        ("iconv", "--with-iconv"),
        ("phar", "--enable-phar"),
        ("posix", "--enable-posix"),
        ("tokenizer", "--enable-tokenizer"),
        ("pdo", "--enable-pdo"),
        ("session", "--enable-session"),
    ] {
        assert!(
            plan.contains(&format!("component:{name}")),
            "{name}:\n{plan}"
        );
        assert!(plan.contains(flag), "{name} 缺少 {flag}:\n{plan}");
    }

    let list = ok(&root, &["show", "php@8.6"]);
    assert!(list.contains("ssh2"), "{list}");
    assert!(list.contains("available"), "{list}");
    assert!(list.contains("gd"), "{list}");
    assert!(list.contains("intl"), "{list}");
    assert!(list.contains("bundled"), "{list}");

    ok(&root, &["graph", "php@8.6"]);

    // 可选内置组件与外部组件同时选择，依赖闭包完整。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.6",
            "--component",
            "intl",
            "--component",
            "gd",
            "--component",
            "ssh2",
        ],
    );
    assert!(plan.contains("component:intl"), "{plan}");
    assert!(plan.contains("dep:icu"), "{plan}");
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("dep:libpng"), "{plan}");
    assert!(plan.contains("component:ssh2"), "{plan}");
    assert!(plan.contains("dep:libssh2"), "{plan}");
    assert!(plan.contains("dep:libcurl"), "{plan}");

    // gd 的 PHP 8.6 新 feature 拉入 libtiff 时，平台默认的 libtiff 后端生效。
    let plan = ok(
        &root,
        &["plan", "php@8.6", "--component", "gd=feature:[tiff]"],
    );
    assert!(plan.contains("dep:libtiff"), "{plan}");
    assert!(plan.contains("--with-tiff"), "{plan}");
    for dep in ["dep:webp", "dep:libzstd", "dep:jbig", "dep:lerc"] {
        assert!(plan.contains(dep), "缺少 {dep}：\n{plan}");
    }

    // 外部组件 add/remove 只改方案与 state，不访问旧 recipes。
    ok(&root, &["add", "php@8.6", "ssh2"]);
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(plan.contains("component:ssh2"), "{plan}");
    ok(&root, &["remove", "php@8.6", "ssh2"]);
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(!plan.contains("component:ssh2"), "{plan}");

    // 内置组件需要显式选择编译方式；shared 模式不折叠进产品但进入构建顺序。
    ok(&root, &["add", "php@8.6", "gd=mode:shared"]);
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("--enable-gd"), "{plan}");
    assert!(
        plan.find("product:php@8.6.1").unwrap() < plan.find("component:gd").unwrap(),
        "{plan}"
    );
    ok(&root, &["remove", "php@8.6", "gd"]);

    // 只登记、没有独立 Recipe 的核心组件不能单独选择。
    let out = run(&root, &["plan", "php@8.6", "--component", "date"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("没有独立 Component Recipe"), "{stderr}");

    // 转换后的默认内置扩展可以单独关闭，由产品 bundled_disable 输出关闭参数。
    let plan = ok(
        &root,
        &["plan", "php@8.6", "--disable-default-component", "bcmath"],
    );
    assert!(!plan.contains("component:bcmath"), "{plan}");
    assert!(plan.contains("--disable-bcmath"), "{plan}");

    // 产品 domain（SAPI / 线程模型）继续工作。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.6",
            "--sapi",
            "cli,embed",
            "--thread-safety",
            "zts",
        ],
    );
    assert!(plan.contains("--enable-zts"), "{plan}");
    assert!(plan.contains("--enable-embed"), "{plan}");
    assert!(!plan.contains("--enable-fpm"), "{plan}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn php_86_full_ext_bundle_enables_all_supported_extensions() {
    let root = isolated_root();

    let available = ok(&root, &["available", "--product", "php", "--series", "8.6"]);
    assert!(available.contains("php-full-ext@8.6"), "{available}");

    let out = run(&root, &["plan", "php-full-ext@8.6"]);
    assert!(
        out.status.success(),
        "plan php-full-ext@8.6 失败：\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let plan = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("自动使用唯一可用线"), "{stderr}");
    assert!(plan.contains(".phprt/php-full-ext-8.6.1"), "{plan}");

    for component in [
        "openssl",
        "curl",
        "libxml",
        "simplexml",
        "xml",
        "xmlreader",
        "xmlwriter",
        "opcache",
        "zlib",
        "sqlite3",
        "pdo_sqlite",
        "mysqli",
        "pdo_mysql",
        "mbstring",
        "zip",
        "sodium",
        "gettext",
        "pcntl",
        "sockets",
        "shmop",
        "sysvmsg",
        "sysvsem",
        "sysvshm",
        "ffi",
        "gd",
        "intl",
        "bz2",
        "dom",
        "ftp",
        "gmp",
        "ldap",
        "pdo_pgsql",
        "pgsql",
        "readline",
        "snmp",
        "soap",
        "tidy",
        "xsl",
        "ssh2",
        "amqp",
        "ast",
        "mailparse",
        "zstd",
        "brotli",
        "inotify",
        "dio",
        "ev",
        "excimer",
        "deepclone",
        "xhprof",
        "parallel",
        "opentelemetry",
        "mongodb",
        "raphf",
        "http",
        "lz4",
    ] {
        assert!(
            plan.contains(&format!("component:{component}")),
            "缺少 component:{component}：\n{plan}"
        );
    }

    for flag in [
        "--enable-zts",
        "--enable-simplexml",
        "--enable-xml",
        "--enable-xmlreader",
        "--enable-xmlwriter",
        "--enable-parallel",
        "--enable-gd",
        "--with-jpeg",
        "--with-webp",
        "--with-freetype",
        "--with-avif",
        "--with-tiff",
        "--with-heif",
        "--with-imagequant",
        "--with-uhdr",
        "--enable-intl",
        "--with-bz2",
        "--enable-dom",
        "--enable-ftp",
        "--with-gmp",
        "--with-ldap",
        "--with-pdo-pgsql",
        "--with-pgsql",
        "--with-libedit",
        "--with-snmp",
        "--enable-soap",
        "--with-tidy",
        "--with-xsl",
        "--with-openssl-argon2",
        "--with-mongodb-ssl=openssl",
        "--enable-inotify",
        "--enable-dio",
        "--enable-ev",
        "--enable-excimer",
        "--enable-deepclone",
        "--enable-xhprof",
        "--with-librabbitmq-dir",
        "--with-ssh2",
    ] {
        assert!(plan.contains(flag), "缺少 {flag}：\n{plan}");
    }

    for dep in [
        "dep:libtiff",
        "dep:libheif",
        "dep:libimagequant",
        "dep:libultrahdr",
        "dep:libde265",
        "dep:icu",
        "dep:bzip2",
        "dep:gmp",
        "dep:openldap",
        "dep:libpq",
        "dep:ncurses",
        "dep:editline",
        "dep:net-snmp",
        "dep:tidy",
        "dep:libxslt",
        "dep:libssh2",
        "dep:rabbitmq-c",
    ] {
        assert!(plan.contains(dep), "缺少 {dep}：\n{plan}");
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn parallel_requires_zts_in_plan_add_and_remove() {
    let root = isolated_root();

    // NTS 默认 bundle 下不能选择 parallel。
    let out = run(&root, &["plan", "php@8.6", "--component", "parallel"]);
    assert!(!out.status.success(), "NTS 下 plan parallel 应该失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[parallel-zts]"), "{stderr}");
    assert!(
        stderr.contains("parallel") && stderr.contains("zts"),
        "{stderr}"
    );
    assert!(stderr.contains("nts"), "{stderr}");

    // add 在求解阶段失败，不写 state。
    let out = run(&root, &["add", "php@8.6", "parallel", "--no-refresh"]);
    assert!(!out.status.success(), "NTS 下 add parallel 应该失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[parallel-zts]"), "{stderr}");
    assert!(
        !root.join(".phprt/php-8.6/state.json").exists(),
        "失败时不应写入 state"
    );

    // 默认 ZTS 的 bundle 可以求解并加入方案。
    let plan = ok(
        &root,
        &["plan", "php-zts-embed@8.6", "--component", "parallel"],
    );
    assert!(plan.contains("thread_safety:nts"), "{plan}");
    assert!(plan.contains("[parallel-zts]"), "{plan}");
    assert!(plan.contains("--enable-zts"), "{plan}");
    assert!(plan.contains("--enable-parallel"), "{plan}");
    ok(
        &root,
        &["add", "php-zts-embed@8.6", "parallel", "--no-refresh"],
    );
    let state_file = root.join(".phprt/php-zts-embed-8.6/state.json");
    let mut state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
    assert!(state["components"].get("parallel").is_some(), "{state}");
    assert_eq!(state["thread_safety"], "zts");

    // 构造已经是 NTS 的历史 state：plan / install 类命令应报错，但 remove 仍可执行。
    state["thread_safety"] = serde_json::Value::String("nts".to_owned());
    fs::write(&state_file, serde_json::to_string_pretty(&state).unwrap()).unwrap();
    let out = run(&root, &["plan", "php-zts-embed@8.6"]);
    assert!(!out.status.success(), "NTS state 含 parallel 应该报错");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[parallel-zts]"), "{stderr}");

    let out = run(
        &root,
        &["remove", "php-zts-embed@8.6", "parallel", "--no-refresh"],
    );
    assert!(
        out.status.success(),
        "remove 应允许移除不兼容的 parallel：\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
    assert!(state["components"].get("parallel").is_none(), "{state}");
    assert_eq!(state["thread_safety"], "nts");

    let _ = fs::remove_dir_all(&root);
}
