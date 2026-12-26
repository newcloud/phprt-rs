//! 构建实例自动装包前把包源换成镜像站。
//!
//! 只在容器里（`PHPRT_IN_CONTAINER=1`）、`phprt.toml` 开启 `package_mirror_enable`
//! 且真的要装包时执行；只改实例 rootfs 里的包源文件，不碰宿主。替换规则固定在这里，
//! 不执行任意 shell：
//! - apt：Debian 的 `deb.debian.org` / `security.debian.org` 和 Ubuntu 的
//!   `archive.ubuntu.com` / `security.ubuntu.com` 换成 `<镜像>`（deb822 的 `*.sources`
//!   和旧式 `sources.list` 都处理），路径 `/debian`、`/debian-security`、`/ubuntu`
//!   保持不变；
//! - dnf：按仓库文件分发行版，各用 `[package_mirror]` 里自己的键：
//!   - `dnf`：Fedora（`fedora*.repo`）注释掉 `metalink=`，启用
//!     `baseurl=<镜像>/fedora/...`（镜像站目录没有 `linux/` 这一层）；
//!   - `openeuler`：`openEuler.repo` 的 `https://repo.openeuler.org` 换成 `<镜像>/openeuler`，
//!     并注释掉 `metalink=`；
//!   - `almalinux`：`almalinux-*.repo` 注释掉 `mirrorlist=`，把注释里的
//!     `# baseurl=https://repo.almalinux.org/almalinux` 启用成 `baseurl=<镜像>/almalinux`；
//!   - RHEL UBI（`ubi.repo`，红帽 CDN）没有第三方镜像，不换。
//!
//! 每个实例只改一次，用 `/etc/phprt-package-mirror` 标记；镜像不进构建身份。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};

use crate::config::PackageMirrorConfig;

const MARKER: &str = "etc/phprt-package-mirror";

static CONFIG: OnceLock<Option<PackageMirrorConfig>> = OnceLock::new();

/// 启动时记下本次的镜像配置；未调用时视为关闭。
pub fn set(config: Option<PackageMirrorConfig>) {
    let _ = CONFIG.set(config);
}

fn current() -> Option<&'static PackageMirrorConfig> {
    CONFIG.get().and_then(Option::as_ref)
}

/// 当前包管理器是否配置了镜像。
pub fn enabled_for(pm: &str) -> bool {
    current().is_some_and(|config| match pm {
        "apt" => !config.apt.is_empty(),
        "dnf" => DNF_DISTROS
            .iter()
            .any(|distro| !(distro.mirror)(config).is_empty()),
        _ => false,
    })
}

/// 一种 dnf 发行版的包源：仓库文件名规则、镜像键、改写规则。
struct DnfDistro {
    matches: fn(&str) -> bool,
    mirror: fn(&PackageMirrorConfig) -> &str,
    rewrite: fn(&str, &str) -> String,
}

const DNF_DISTROS: [DnfDistro; 3] = [
    DnfDistro {
        matches: |name| name.starts_with("fedora") && name.ends_with(".repo"),
        mirror: |config| &config.dnf,
        rewrite: rewrite_fedora,
    },
    DnfDistro {
        matches: |name| name == "openEuler.repo",
        mirror: |config| &config.openeuler,
        rewrite: rewrite_openeuler,
    },
    DnfDistro {
        matches: |name| name.starts_with("almalinux-") && name.ends_with(".repo"),
        mirror: |config| &config.almalinux,
        rewrite: rewrite_almalinux,
    },
];

/// 装包前调用：按包管理器改写 `root` 下的包源。返回改写过的文件。
pub fn apply(pm: &str) -> Result<Vec<PathBuf>> {
    let Some(config) = current() else {
        return Ok(Vec::new());
    };
    apply_at(Path::new("/"), pm, config)
}

/// 一个待改写的包源文件：路径、镜像地址、改写规则。
type Rewrite = (PathBuf, String, fn(&str, &str) -> String);

fn apply_at(root: &Path, pm: &str, config: &PackageMirrorConfig) -> Result<Vec<PathBuf>> {
    let jobs: Vec<Rewrite> = match pm {
        "apt" if !config.apt.is_empty() => {
            let mirror = apt_mirror_for(root, &config.apt);
            apt_files(root)
                .into_iter()
                .map(|path| {
                    (
                        path,
                        mirror.clone(),
                        rewrite_apt as fn(&str, &str) -> String,
                    )
                })
                .collect()
        }
        "dnf" => dnf_files(root, config),
        _ => return Ok(Vec::new()),
    };
    if !enabled_in(pm, config) {
        return Ok(Vec::new());
    }
    let marker = root.join(MARKER);
    if marker.exists() {
        return Ok(Vec::new());
    }
    let mut changed = Vec::new();
    let mut used = Vec::new();
    for (path, mirror, rewrite) in jobs {
        let text =
            fs::read_to_string(&path).with_context(|| format!("读不到包源 {}", path.display()))?;
        let next = rewrite(&text, &mirror);
        if !used.contains(&mirror) {
            used.push(mirror);
        }
        if next != text {
            fs::write(&path, next).with_context(|| format!("写不了包源 {}", path.display()))?;
            changed.push(path);
        }
    }
    if changed.is_empty() {
        eprintln!("警告：没有找到可替换的 {pm} 包源，继续使用镜像自带的包源");
    }
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent).ok();
    }
    fs::write(&marker, format!("{pm}={}\n", used.join(" ")))
        .with_context(|| format!("写不了 {}", marker.display()))?;
    Ok(changed)
}

fn apt_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let list = root.join("etc/apt/sources.list");
    if list.is_file() {
        out.push(list);
    }
    if let Ok(entries) = fs::read_dir(root.join("etc/apt/sources.list.d")) {
        let mut items: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| ext == "sources" || ext == "list")
            })
            .collect();
        items.sort();
        out.extend(items);
    }
    out
}

fn enabled_in(pm: &str, config: &PackageMirrorConfig) -> bool {
    match pm {
        "apt" => !config.apt.is_empty(),
        "dnf" => DNF_DISTROS
            .iter()
            .any(|distro| !(distro.mirror)(config).is_empty()),
        _ => false,
    }
}

/// 按仓库文件名找对应发行版；该发行版没配镜像的文件不改。
fn dnf_files(root: &Path, config: &PackageMirrorConfig) -> Vec<Rewrite> {
    let Ok(entries) = fs::read_dir(root.join("etc/yum.repos.d")) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(distro) = DNF_DISTROS.iter().find(|distro| (distro.matches)(name)) else {
            continue;
        };
        let mirror = (distro.mirror)(config);
        if !mirror.is_empty() {
            out.push((path, mirror.to_owned(), distro.rewrite));
        }
    }
    out
}

fn rewrite_apt(text: &str, mirror: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            out.push_str(line);
            continue;
        }
        let mut next = line.to_owned();
        for host in [
            "http://deb.debian.org",
            "https://deb.debian.org",
            "http://security.debian.org",
            "https://security.debian.org",
            "http://archive.ubuntu.com",
            "https://archive.ubuntu.com",
            "http://security.ubuntu.com",
            "https://security.ubuntu.com",
        ] {
            next = next.replace(host, mirror);
        }
        out.push_str(&next);
    }
    out
}

fn rewrite_fedora(text: &str, mirror: &str) -> String {
    const BASE: &str = "#baseurl=http://download.example/pub/fedora/linux";
    // 按 [仓库] 段处理：只有这一段能换成镜像 baseurl 时才注释掉它的 metalink；
    // 只有 metalink 的仓库（如 fedora-cisco-openh264）保持原样，否则 dnf 会因
    // 没有任何源而失败。
    let mut out = String::with_capacity(text.len());
    let mut section: Vec<&str> = Vec::new();
    let flush = |section: &mut Vec<&str>, out: &mut String| {
        let rewritable = section.iter().any(|line| line.starts_with(BASE));
        for line in section.drain(..) {
            if rewritable && line.starts_with("metalink=") {
                out.push('#');
                out.push_str(line);
            } else if let Some(rest) = line.strip_prefix(BASE).filter(|_| rewritable) {
                out.push_str("baseurl=");
                out.push_str(mirror);
                out.push_str("/fedora");
                out.push_str(rest);
            } else {
                out.push_str(line);
            }
        }
    };
    for line in text.split_inclusive('\n') {
        if line.starts_with('[') {
            flush(&mut section, &mut out);
        }
        section.push(line);
    }
    flush(&mut section, &mut out);
    out
}

/// openEuler：有 baseurl 指向 repo.openeuler.org 的段换成镜像，并注释掉同段的 metalink
/// （dnf 有 metalink 时优先用它，不注释就还是走官方调度）。
fn rewrite_openeuler(text: &str, mirror: &str) -> String {
    const HOST: &str = "https://repo.openeuler.org";
    rewrite_sections(text, |section, out| {
        let rewritable = section
            .iter()
            .any(|line| line.starts_with(&format!("baseurl={HOST}")));
        for line in section {
            if rewritable && line.starts_with("metalink=") {
                out.push('#');
                out.push_str(line);
            } else if rewritable && (line.starts_with("baseurl=") || line.starts_with("gpgkey=")) {
                out.push_str(
                    &line
                        .replace(HOST, &format!("{mirror}/openeuler"))
                        .replace("http://repo.openeuler.org", &format!("{mirror}/openeuler")),
                );
            } else {
                out.push_str(line);
            }
        }
    })
}

/// AlmaLinux：注释里的 `# baseurl=https://repo.almalinux.org/almalinux/...` 启用成镜像，
/// 同段的 mirrorlist 注释掉；指向 vault 等其他地址的段（debug / source，默认关闭）不动。
fn rewrite_almalinux(text: &str, mirror: &str) -> String {
    const BASE: &str = "# baseurl=https://repo.almalinux.org/almalinux";
    rewrite_sections(text, |section, out| {
        let rewritable = section.iter().any(|line| line.starts_with(BASE));
        for line in section {
            if rewritable && line.starts_with("mirrorlist=") {
                out.push('#');
                out.push_str(line);
            } else if let Some(rest) = line.strip_prefix(BASE).filter(|_| rewritable) {
                out.push_str("baseurl=");
                out.push_str(mirror);
                out.push_str("/almalinux");
                out.push_str(rest);
            } else {
                out.push_str(line);
            }
        }
    })
}

/// 按 `[仓库]` 段切分后逐段改写；段外的文件头原样交给同一个回调。
fn rewrite_sections(text: &str, mut rewrite: impl FnMut(&[&str], &mut String)) -> String {
    let mut out = String::with_capacity(text.len());
    let mut section: Vec<&str> = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with('[') {
            rewrite(&section, &mut out);
            section.clear();
        }
        section.push(line);
    }
    rewrite(&section, &mut out);
    out
}

/// 实例没有 CA 证书时 apt 无法校验 HTTPS 镜像（精简镜像默认不带 ca-certificates）；
/// apt 本身用 GPG 签名校验软件包，这时改用同一镜像站的 http:// 地址。
fn apt_mirror_for(root: &Path, mirror: &str) -> String {
    let has_ca = [
        "etc/ssl/certs/ca-certificates.crt",
        "etc/pki/tls/certs/ca-bundle.crt",
    ]
    .iter()
    .any(|path| root.join(path).is_file());
    match mirror.strip_prefix("https://") {
        Some(rest) if !has_ca => {
            eprintln!(
                "提示：实例里没有 CA 证书，apt 镜像改用 http://{rest}（软件包仍由 apt 的 GPG 签名校验）"
            );
            format!("http://{rest}")
        }
        _ => mirror.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "https://mirrors.tuna.tsinghua.edu.cn";

    #[test]
    fn rewrites_deb822_and_legacy_apt_sources() {
        let deb822 = "Types: deb\n# http://snapshot.debian.org/archive/debian/x\nURIs: http://deb.debian.org/debian\nSuites: trixie\n\nURIs: http://deb.debian.org/debian-security\n";
        let out = rewrite_apt(deb822, M);
        assert!(out.contains(&format!("URIs: {M}/debian\n")), "{out}");
        assert!(
            out.contains(&format!("URIs: {M}/debian-security\n")),
            "{out}"
        );
        assert!(
            out.contains("# http://snapshot.debian.org"),
            "注释不改：{out}"
        );
        let legacy = "deb http://deb.debian.org/debian bookworm main\ndeb http://security.debian.org/debian-security bookworm-security main\n";
        let out = rewrite_apt(legacy, M);
        assert_eq!(
            out,
            format!(
                "deb {M}/debian bookworm main\ndeb {M}/debian-security bookworm-security main\n"
            )
        );
        let ubuntu =
            "URIs: http://archive.ubuntu.com/ubuntu/\nURIs: http://security.ubuntu.com/ubuntu/\n";
        assert_eq!(
            rewrite_apt(ubuntu, M),
            format!("URIs: {M}/ubuntu/\nURIs: {M}/ubuntu/\n")
        );
    }

    #[test]
    fn rewrites_fedora_metalink_to_baseurl() {
        let repo = "[fedora]\nname=Fedora $releasever - $basearch\n#baseurl=http://download.example/pub/fedora/linux/releases/$releasever/Everything/$basearch/os/\nmetalink=https://mirrors.fedoraproject.org/metalink?repo=fedora-$releasever&arch=$basearch\n";
        let out = rewrite_fedora(repo, M);
        assert!(
            out.contains(&format!(
                "baseurl={M}/fedora/releases/$releasever/Everything/$basearch/os/\n"
            )),
            "{out}"
        );
        assert!(
            out.contains("#metalink=https://mirrors.fedoraproject.org"),
            "{out}"
        );
        // 只有 metalink、没有可换 baseurl 的仓库不动。
        let cisco = "[fedora-cisco-openh264]\nmetalink=https://mirrors.fedoraproject.org/metalink?repo=fedora-cisco-openh264-$releasever\n";
        assert_eq!(rewrite_fedora(cisco, M), cisco);
    }

    #[test]
    fn rewrites_openeuler_baseurl_and_disables_metalink() {
        let repo = "#license header\n\n[OS]\nname=OS\nbaseurl=https://repo.openeuler.org/openEuler-24.03-LTS-SP4/OS/$basearch/\nmetalink=https://mirrors.openeuler.org/metalink?repo=$releasever/OS&arch=$basearch\ngpgkey=http://repo.openeuler.org/openEuler-24.03-LTS-SP4/OS/$basearch/RPM-GPG-KEY-openEuler\n";
        let out = rewrite_openeuler(repo, M);
        assert!(out.starts_with("#license header\n\n[OS]\n"), "{out}");
        assert!(
            out.contains(&format!(
                "baseurl={M}/openeuler/openEuler-24.03-LTS-SP4/OS/$basearch/\n"
            )),
            "{out}"
        );
        assert!(
            out.contains("#metalink=https://mirrors.openeuler.org"),
            "{out}"
        );
        assert!(
            out.contains(&format!("gpgkey={M}/openeuler/openEuler-24.03-LTS-SP4/")),
            "{out}"
        );
    }

    #[test]
    fn rewrites_almalinux_mirrorlist_to_baseurl() {
        const A: &str = "https://mirrors.aliyun.com";
        let repo = "[baseos]\nname=AlmaLinux $releasever - BaseOS\nmirrorlist=https://mirrors.almalinux.org/mirrorlist/$releasever/baseos\n# baseurl=https://repo.almalinux.org/almalinux/$releasever/BaseOS/$basearch/os/\nenabled=1\n\n[baseos-source]\nmirrorlist=https://mirrors.almalinux.org/mirrorlist/$releasever/baseos-source\n# baseurl=https://vault.almalinux.org/$releasever/BaseOS/Source/\nenabled=0\n";
        let out = rewrite_almalinux(repo, A);
        assert!(
            out.contains(&format!(
                "baseurl={A}/almalinux/$releasever/BaseOS/$basearch/os/\n"
            )),
            "{out}"
        );
        assert!(
            out.contains(
                "#mirrorlist=https://mirrors.almalinux.org/mirrorlist/$releasever/baseos\n"
            ),
            "{out}"
        );
        // vault 段不动。
        assert!(
            out.contains(
                "\nmirrorlist=https://mirrors.almalinux.org/mirrorlist/$releasever/baseos-source\n"
            ),
            "{out}"
        );
    }

    #[test]
    fn dnf_uses_each_distro_key_and_skips_unconfigured_ones() {
        let root = std::env::temp_dir().join(format!("phprt-mirror-dnf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let repos = root.join("etc/yum.repos.d");
        fs::create_dir_all(&repos).unwrap();
        let alma = repos.join("almalinux-baseos.repo");
        let alma_text =
            "[baseos]\nmirrorlist=x\n# baseurl=https://repo.almalinux.org/almalinux/9/BaseOS/\n";
        fs::write(&alma, alma_text).unwrap();
        let ubi = repos.join("ubi.repo");
        fs::write(&ubi, "[ubi]\nbaseurl = https://cdn-ubi.redhat.com/x\n").unwrap();
        // 只配了 Fedora 的 dnf：AlmaLinux 和 UBI 都不改。
        let fedora_only = PackageMirrorConfig {
            dnf: M.to_owned(),
            ..Default::default()
        };
        assert!(apply_at(&root, "dnf", &fedora_only).unwrap().is_empty());
        assert_eq!(fs::read_to_string(&alma).unwrap(), alma_text);
        let _ = fs::remove_file(root.join(MARKER));
        let config = PackageMirrorConfig {
            almalinux: "https://mirrors.aliyun.com".to_owned(),
            ..Default::default()
        };
        assert_eq!(apply_at(&root, "dnf", &config).unwrap(), vec![alma.clone()]);
        assert!(
            fs::read_to_string(&alma)
                .unwrap()
                .contains("baseurl=https://mirrors.aliyun.com/almalinux/9/BaseOS/")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn applies_once_per_root_and_skips_unconfigured_pm() {
        let root = std::env::temp_dir().join(format!("phprt-mirror-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("etc/apt/sources.list.d")).unwrap();
        let file = root.join("etc/apt/sources.list.d/debian.sources");
        fs::write(&file, "URIs: http://deb.debian.org/debian\n").unwrap();
        let config = PackageMirrorConfig {
            apt: M.to_owned(),
            ..Default::default()
        };
        assert!(apply_at(&root, "dnf", &config).unwrap().is_empty());
        assert_eq!(apply_at(&root, "apt", &config).unwrap(), vec![file.clone()]);
        // 实例没有 CA 证书：https 镜像改用 http。
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "URIs: http://mirrors.tuna.tsinghua.edu.cn/debian\n"
        );
        // 已改过的实例不再改：用户手工还原后也不会被再次覆盖。
        fs::write(&file, "URIs: http://deb.debian.org/debian\n").unwrap();
        assert!(apply_at(&root, "apt", &config).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apt_keeps_https_when_instance_has_ca_bundle() {
        let root = std::env::temp_dir().join(format!("phprt-mirror-ca-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("etc/ssl/certs")).unwrap();
        fs::write(root.join("etc/ssl/certs/ca-certificates.crt"), "x").unwrap();
        assert_eq!(apt_mirror_for(&root, M), M);
        let _ = fs::remove_dir_all(&root);
    }
}
