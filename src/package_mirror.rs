//! 构建实例自动装包前把包源换成镜像站。
//!
//! 只在容器里（`PHPRT_IN_CONTAINER=1`）、`phprt.toml` 开启 `package_mirror_enable`
//! 且真的要装包时执行；只改实例 rootfs 里的包源文件，不碰宿主。替换规则固定在这里，
//! 不执行任意 shell：
//! - apt：Debian 的 `deb.debian.org` / `security.debian.org` 和 Ubuntu 的
//!   `archive.ubuntu.com` / `security.ubuntu.com` 换成 `<镜像>`（deb822 的 `*.sources`
//!   和旧式 `sources.list` 都处理），路径 `/debian`、`/debian-security`、`/ubuntu`
//!   保持不变；
//! - dnf：Fedora 仓库注释掉 `metalink=`，启用 `baseurl=<镜像>/fedora/...`（镜像站目录没有 `linux/` 这一层）。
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
        "dnf" => !config.dnf.is_empty(),
        _ => false,
    })
}

/// 装包前调用：按包管理器改写 `root` 下的包源。返回改写过的文件。
pub fn apply(pm: &str) -> Result<Vec<PathBuf>> {
    let Some(config) = current() else {
        return Ok(Vec::new());
    };
    apply_at(Path::new("/"), pm, config)
}

fn apply_at(root: &Path, pm: &str, config: &PackageMirrorConfig) -> Result<Vec<PathBuf>> {
    let mirror = match pm {
        "apt" => config.apt.clone(),
        "dnf" => config.dnf.clone(),
        _ => return Ok(Vec::new()),
    };
    if mirror.is_empty() {
        return Ok(Vec::new());
    }
    let marker = root.join(MARKER);
    if marker.exists() {
        return Ok(Vec::new());
    }
    let files = match pm {
        "apt" => apt_files(root),
        _ => dnf_files(root),
    };
    let mut changed = Vec::new();
    for path in files {
        let text =
            fs::read_to_string(&path).with_context(|| format!("读不到包源 {}", path.display()))?;
        let next = match pm {
            "apt" => rewrite_apt(&text, &apt_mirror_for(root, &mirror)),
            _ => rewrite_dnf(&text, &mirror),
        };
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
    fs::write(&marker, format!("{pm}={mirror}\n"))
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

fn dnf_files(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(root.join("etc/yum.repos.d")) else {
        return Vec::new();
    };
    let mut items: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("fedora") && name.ends_with(".repo"))
        })
        .collect();
    items.sort();
    items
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

fn rewrite_dnf(text: &str, mirror: &str) -> String {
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
        assert!(out.contains(&format!("URIs: {M}/debian-security\n")), "{out}");
        assert!(out.contains("# http://snapshot.debian.org"), "注释不改：{out}");
        let legacy = "deb http://deb.debian.org/debian bookworm main\ndeb http://security.debian.org/debian-security bookworm-security main\n";
        let out = rewrite_apt(legacy, M);
        assert_eq!(
            out,
            format!(
                "deb {M}/debian bookworm main\ndeb {M}/debian-security bookworm-security main\n"
            )
        );
        let ubuntu = "URIs: http://archive.ubuntu.com/ubuntu/\nURIs: http://security.ubuntu.com/ubuntu/\n";
        assert_eq!(
            rewrite_apt(ubuntu, M),
            format!("URIs: {M}/ubuntu/\nURIs: {M}/ubuntu/\n")
        );
    }

    #[test]
    fn rewrites_fedora_metalink_to_baseurl() {
        let repo = "[fedora]\nname=Fedora $releasever - $basearch\n#baseurl=http://download.example/pub/fedora/linux/releases/$releasever/Everything/$basearch/os/\nmetalink=https://mirrors.fedoraproject.org/metalink?repo=fedora-$releasever&arch=$basearch\n";
        let out = rewrite_dnf(repo, M);
        assert!(
            out.contains(&format!(
                "baseurl={M}/fedora/releases/$releasever/Everything/$basearch/os/\n"
            )),
            "{out}"
        );
        assert!(out.contains("#metalink=https://mirrors.fedoraproject.org"), "{out}");
        // 只有 metalink、没有可换 baseurl 的仓库不动。
        let cisco = "[fedora-cisco-openh264]\nmetalink=https://mirrors.fedoraproject.org/metalink?repo=fedora-cisco-openh264-$releasever\n";
        assert_eq!(rewrite_dnf(cisco, M), cisco);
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
            dnf: String::new(),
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
