use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Result, anyhow};

use crate::recipe::{Kind, Target};

/// 没配置 `internal_dir` 时使用的目录名。
pub const DEFAULT_INTERNAL_DIR: &str = ".phprt";
/// 没配置 `build_dir` 时使用的目录名：本地模式默认放在工具目录下。
pub const DEFAULT_BUILD_DIR: &str = ".phprt/build";

static INTERNAL_DIR: OnceLock<String> = OnceLock::new();
static BUILD_DIR: OnceLock<String> = OnceLock::new();
static OPT_DIR: OnceLock<String> = OnceLock::new();
static BACKUP_DIR: OnceLock<String> = OnceLock::new();
static GLOBAL_PREFIX: OnceLock<PathBuf> = OnceLock::new();
static DOWNLOAD_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_internal_dir_name(name: &str) {
    let _ = INTERNAL_DIR.set(name.to_owned());
}

pub fn set_build_dir_name(name: &str) {
    let _ = BUILD_DIR.set(name.to_owned());
}

pub fn set_opt_dir_name(name: &str) {
    let _ = OPT_DIR.set(name.to_owned());
}

pub fn set_backup_dir_name(name: &str) {
    let _ = BACKUP_DIR.set(name.to_owned());
}

pub fn set_download_dir(dir: PathBuf) {
    let _ = DOWNLOAD_DIR.set(dir);
}

/// `--global --prefix`：产品直接装到这个目录。
pub fn set_global_prefix(prefix: PathBuf) {
    let _ = GLOBAL_PREFIX.set(prefix);
}

pub fn global_prefix() -> Option<&'static Path> {
    GLOBAL_PREFIX.get().map(PathBuf::as_path)
}

pub fn is_global() -> bool {
    GLOBAL_PREFIX.get().is_some()
}

/// 安装树：本地模式是 `<internal>/<目标>-<版本>`，全局模式就是 prefix。
pub fn tree_path(root: &Path, target: &str, version: &str) -> PathBuf {
    match global_prefix() {
        Some(prefix) => prefix.to_path_buf(),
        None => internal_dir(root).join(format!("{target}-{version}")),
    }
}

/// 状态文件：本地在 `<internal>/<目标>-<系列>/state.json`，全局在 prefix 里。
pub fn state_file(root: &Path, target: &str, series: &str) -> PathBuf {
    match global_prefix() {
        Some(prefix) => prefix.join(".phprt-state.json"),
        None => internal_dir(root)
            .join(format!("{target}-{series}"))
            .join("state.json"),
    }
}

/// 运行镜像产物目录：本地 `.phprt/images`，全局 `<prefix>/images`。
pub fn images_dir(root: &Path) -> PathBuf {
    match global_prefix() {
        Some(prefix) => prefix.join("images"),
        None => internal_dir(root).join("images"),
    }
}

/// 下载缓存：本地在 internal/downloads，全局用配置的目录。
pub fn downloads_dir(root: &Path) -> PathBuf {
    match DOWNLOAD_DIR.get() {
        Some(dir) => dir.clone(),
        None => internal_dir(root).join("downloads"),
    }
}

/// 全局模式的目录：`~` 展开，相对路径按 `$HOME` 解析。
pub fn resolve_home(value: &str) -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("读不到 HOME，无法定位全局目录"))?;
    let value = value.trim();
    if value == "~" {
        return Ok(home);
    }
    if let Some(rest) = value.strip_prefix("~/") {
        return Ok(home.join(rest));
    }
    let path = Path::new(value);
    Ok(if path.is_absolute() {
        path.to_path_buf()
    } else {
        home.join(path)
    })
}

/// 输出时优先显示相对项目根的路径，全局模式的绝对路径原样显示。
pub fn display_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

/// 相对路径按项目根解析，绝对路径原样使用。
pub fn resolve(root: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    }
}

/// 当前配置的工具目录名。
/// 上次各节点的构建耗时（分层并发排关键链用），和 state 放在一起；全局模式在安装前缀里。
pub fn node_times_file(root: &Path, target: &str, series: &str) -> PathBuf {
    match global_prefix() {
        Some(prefix) => prefix.join(".phprt-node-times.tsv"),
        None => internal_dir(root)
            .join(format!("{target}-{series}"))
            .join("node-times.tsv"),
    }
}

pub fn internal_dir_name() -> &'static str {
    INTERNAL_DIR
        .get()
        .map(String::as_str)
        .unwrap_or(DEFAULT_INTERNAL_DIR)
}

/// 项目内工具数据目录（状态、安装树、缓存、备份）的根。
pub fn internal_dir(root: &Path) -> PathBuf {
    resolve(root, internal_dir_name())
}

/// 当前配置的解压目录。
pub fn build_dir_name() -> &'static str {
    BUILD_DIR
        .get()
        .map(String::as_str)
        .unwrap_or(DEFAULT_BUILD_DIR)
}

/// 当前配置的备份目录；None 表示用产品 recipe 的默认位置。
pub fn backup_dir_name() -> Option<&'static str> {
    BACKUP_DIR.get().map(String::as_str)
}

/// URL 最后一段就是缓存文件名；查询串和锚点不属于文件名。
/// 实现在 phprt-download::store，和下载缓存同一套命名。
pub fn archive_name(url: &str) -> Option<String> {
    phprt_download::archive_name(url)
}

/// 缓存里一个源码包的位置：`<cache>/<项名>/<URL 最后一段>`。
/// 不同项的压缩包可能同名（如都叫 `v1.3.0.tar.gz`），靠这一级目录分开。
pub fn archive_path(cache: &Path, name: &str, url: &str) -> Option<PathBuf> {
    archive_name(url).map(|file| cache.join(name).join(file))
}

/// 去掉压缩后缀，得到解压目录名。
pub fn archive_stem(name: &str) -> String {
    for suffix in [
        ".tar.gz", ".tar.xz", ".tar.bz2", ".tgz", ".txz", ".zip", ".deb",
    ] {
        if let Some(stem) = name.strip_suffix(suffix) {
            return stem.to_owned();
        }
    }
    name.to_owned()
}

/// 产品构建根的名字：`build-<目标>@<系列>`，如 `build-php@8.5`、
/// `build-php-zts-embed@8.6`。只放产品和组件；依赖、工具按包共享，另放在
/// `<build-dir>/deps/src`、`<build-dir>/tools/src` 下。
pub fn product_build_root_name(target: &str, series: &str) -> String {
    format!("build-{target}@{series}")
}

/// 产品构建根，相对项目根：`<build-dir>/build-<目标>@<系列>`，默认
/// `.phprt/build/build-php@8.5`。
pub fn product_build_root(target: &str, series: &str) -> String {
    format!(
        "{}/{}",
        build_dir_name(),
        product_build_root_name(target, series)
    )
}

/// 依赖源码的共享根：`<build-dir>/deps/src`。
pub fn deps_src_dir() -> String {
    format!("{}/deps/src", build_dir_name())
}

/// 安装目录（opt 根）的短标识；不同 opt 目录不共用依赖工作区。
pub fn opt_scope(opt: &Path) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(opt.as_os_str().to_string_lossy().as_bytes());
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// 依赖工作区：`<build-dir>/deps/src/<包名>/<stem>-<short8>-<opt8>/`。
///
/// 工作区根部放 `build-session`，源码解压到其中的 `src/`；`build_id` 前 8 位
/// 区分不同构建输入，`opt_scope` 区分不同安装目录（opt 根），各工作区互不共享。
pub fn dep_workspace(target: &Target, build_id: &str, opt: &Path) -> String {
    let base = deps_src_dir();
    let archive = archive_name(&target.url).unwrap_or_else(|| "source".to_owned());
    let stem = archive_stem(&archive);
    format!(
        "{base}/{}/{stem}-{}-{}",
        target.build_key(),
        short_build_id(build_id),
        opt_scope(opt)
    )
}

/// 依赖工作区里的源码根：`<workspace>/src`，`{build}` 和 cwd 指向这里。
pub fn dep_source_dir(target: &Target, build_id: &str, opt: &Path) -> String {
    format!("{}/src", dep_workspace(target, build_id, opt))
}

/// 预览等拿不到最终 build_id 时使用的占位短 id。
pub const BUILD_ID_PLACEHOLDER: &str = "build_id";

/// 解压目录，相对项目根：`<构建目录>/<名字>/<压缩包 stem>`。
/// 依赖和工具跨产品共享，源码分别在 `deps/src`、`tools/src` 下；产品和外部组件
/// 在产品构建根下，不同系列各用一份。
pub fn build_dir_of(
    requested_target: &str,
    product: &Target,
    target: &Target,
    opt: &Path,
) -> String {
    match target.kind {
        Kind::Tool => tool_build_dir(target),
        Kind::Dep => dep_source_dir(target, BUILD_ID_PLACEHOLDER, opt),
        _ => build_dir_with(
            &product_build_root(requested_target, &product.series),
            target.build_key(),
            &target.url,
        ),
    }
}

/// 工具源码目录，相对项目根；和产品无关，跨产品共享。
pub fn tool_build_dir(target: &Target) -> String {
    build_dir_with(&tools_src_dir(), target.build_key(), &target.url)
}

/// bundled standalone 组件的源码目录：从产品源码拷贝出来，名字用产品-版本，
/// 放在产品构建根下。
pub fn component_build_dir(requested_target: &str, product: &Target, name: &str) -> String {
    format!(
        "{}/{}/{}-{}",
        product_build_root(requested_target, &product.series),
        name,
        product.name,
        product.version
    )
}

fn build_dir_with(base: &str, name: &str, url: &str) -> String {
    let archive = archive_name(url).unwrap_or_else(|| "source".to_owned());
    let stem = archive_stem(&archive);
    format!("{base}/{name}/{stem}")
}

/// 构建期工具的安装根：`<build-dir>/tools`。
pub fn tools_dir(root: &Path) -> PathBuf {
    root.join(build_dir_name()).join("tools")
}

/// 依赖库的共享存储根：本地默认 `<internal>/opt`，全局默认 `~/phprtopt`。
pub fn opt_dir(root: &Path) -> PathBuf {
    match OPT_DIR.get() {
        Some(name) => resolve(root, name),
        None => internal_dir(root).join("opt"),
    }
}

/// 本地模式默认的 opt 目录（相对项目根），跟随工具目录。
pub fn local_opt_dir_for(internal: &str) -> String {
    format!("{internal}/opt")
}

/// opt 条目目录名里使用的 `build_id` 前缀长度。
///
/// 完整 `build_id` 仍是 `build.json` 的 sha256；目录名只取前 8 个十六进制字符
/// （32 bit）。碰撞只会发生在同一个包的不同构建之间，实际条目数很少。
pub const SHORT_BUILD_ID_LEN: usize = 8;

/// 目录名里的短 `build_id`。传入的串比 8 位短时原样返回（测试和占位符）。
pub fn short_build_id(build_id: &str) -> &str {
    let end = build_id
        .char_indices()
        .nth(SHORT_BUILD_ID_LEN)
        .map(|(index, _)| index)
        .unwrap_or(build_id.len());
    &build_id[..end]
}

/// 一个依赖条目的安装前缀：`<opt>/<包名>-<版本>-<build_id 前 8 位>`。
pub fn opt_prefix(opt: &Path, name: &str, version: &str, build_id: &str) -> PathBuf {
    opt.join(format!("{name}-{version}-{}", short_build_id(build_id)))
}

/// 构建目录下的锁目录：`<build-dir>/.locks`。
pub fn locks_dir(root: &Path) -> PathBuf {
    root.join(build_dir_name()).join(".locks")
}

/// 产品锁：按安装目标隔离，保护该目标的构建树、安装树、备份、marker 和 state。
pub fn product_lock_path(root: &Path, target: &str, series: &str) -> PathBuf {
    locks_dir(root).join(format!("product-{target}@{series}.lock"))
}

/// 依赖锁：按依赖构建身份保护工作区、session、解压、构建和 opt 提交。
pub fn dep_lock_path(root: &Path, package: &str, version: &str, build_id: &str) -> PathBuf {
    locks_dir(root).join(format!(
        "dep-{package}-{version}-{}.lock",
        short_build_id(build_id)
    ))
}

/// 工具前缀的构建锁：构建、Strip、写完成标记都在锁内。
pub fn tool_lock_path(root: &Path, name: &str, version: &str, sig: &str) -> PathBuf {
    locks_dir(root).join(format!(
        "tool-{name}-{version}-{}.lock",
        short_build_id(sig)
    ))
}

/// 构建期工具的源码根：`<build-dir>/tools/src`。
/// 放在 tools 下，构建目录顶层只留产品构建根和 logs。
pub fn tools_src_dir() -> String {
    format!("{}/tools/src", build_dir_name())
}

/// 本地模式默认解压目录：工具目录下的 `build`，如 `.phprt/build`。
pub fn local_build_dir_for(internal: &str) -> String {
    format!("{internal}/build")
}

/// 一个工具版本的安装前缀：`<build-dir>/tools/<name>-<version>`。
/// 构建期工具的安装前缀：`<tools>/<名字>-<版本>-<签名前 8 位>`，和 opt 条目一样按签名分，
/// 同一版本不同构建（如带不同 feature）可以并存。
pub fn tool_prefix(tools_dir: &Path, name: &str, version: &str, sig: &str) -> PathBuf {
    tools_dir.join(format!("{name}-{version}-{}", short_build_id(sig)))
}

/// 下载清单里各节点的分类名。
pub fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Product => "product",
        Kind::Dep => "deps",
        Kind::Component => "component",
        Kind::Tool => "tool",
    }
}

/// 下载/解压清单只关心产品本体、依赖库、外部组件和工具源码。
pub fn downloadable(target: &Target) -> bool {
    match target.kind {
        Kind::Product | Kind::Dep | Kind::Tool => true,
        Kind::Component => target.source == "external",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_name_strips_query() {
        assert_eq!(
            archive_name("https://pecl.php.net/get/swoole-6.2.5.tgz?x=1").unwrap(),
            "swoole-6.2.5.tgz"
        );
        assert_eq!(
            archive_name("https://www.php.net/distributions/php-8.5.12.tar.xz").unwrap(),
            "php-8.5.12.tar.xz"
        );
        assert!(archive_name("https://example.com/").is_none());
    }

    #[test]
    fn archive_path_groups_same_file_name_by_item() {
        let cache = Path::new("/cache");
        assert_eq!(
            archive_path(
                cache,
                "libavif",
                "https://github.com/AOMediaCodec/libavif/archive/refs/tags/v1.3.0.tar.gz"
            ),
            Some(PathBuf::from("/cache/libavif/v1.3.0.tar.gz"))
        );
        assert_eq!(
            archive_path(
                cache,
                "libultrahdr",
                "https://github.com/google/libultrahdr/archive/refs/tags/v1.3.0.tar.gz"
            ),
            Some(PathBuf::from("/cache/libultrahdr/v1.3.0.tar.gz"))
        );
        assert_eq!(archive_path(cache, "libaom", "https://example.com/"), None);
    }

    #[test]
    fn archive_stem_handles_common_suffixes() {
        assert_eq!(archive_stem("openssl-3.5.4.tar.gz"), "openssl-3.5.4");
        assert_eq!(archive_stem("php-8.5.12.tar.xz"), "php-8.5.12");
        assert_eq!(archive_stem("curl-8.11.1.tar.bz2"), "curl-8.11.1");
        assert_eq!(archive_stem("curl-8.11.1.zip"), "curl-8.11.1");
        assert_eq!(
            archive_stem("clamav-1.5.5.linux.x86_64.deb"),
            "clamav-1.5.5.linux.x86_64"
        );
        assert_eq!(archive_stem("plain"), "plain");
    }

    #[test]
    fn home_relative_paths_expand() {
        let home = std::env::var_os("HOME").expect("测试环境要有 HOME");
        assert_eq!(
            resolve_home("~/phprtbuild").unwrap(),
            PathBuf::from(&home).join("phprtbuild")
        );
        assert_eq!(
            resolve_home("data").unwrap(),
            PathBuf::from(&home).join("data")
        );
        assert_eq!(
            resolve_home("/data/build").unwrap(),
            PathBuf::from("/data/build")
        );
    }

    #[test]
    fn resolve_keeps_absolute_paths() {
        assert_eq!(
            resolve(Path::new("/proj"), "build"),
            PathBuf::from("/proj/build")
        );
        assert_eq!(
            resolve(Path::new("/proj"), "/tmp/build"),
            PathBuf::from("/tmp/build")
        );
    }

    #[test]
    fn opt_prefix_is_flat_and_uses_short_build_id() {
        let opt = Path::new("/proj/.phprt/opt");
        assert_eq!(
            opt_prefix(
                opt,
                "libzip",
                "1.12.1",
                "4af25fb8904b91eaf76434809b0d4b4d080bf8421bcbef8ea52e505b9ea8072a"
            ),
            PathBuf::from("/proj/.phprt/opt/libzip-1.12.1-4af25fb8")
        );
        // 短串（测试、占位符）原样保留，便于人工识别。
        assert_eq!(short_build_id("keep"), "keep");
        assert_eq!(short_build_id("build_id"), "build_id");
        // 真 build_id 是 ASCII；这里只确认按字符边界截断不会 panic。
        assert_eq!(short_build_id("一二三四五六七八九十"), "一二三四五六七八");
    }

    #[test]
    fn build_dir_uses_the_configured_base() {
        assert_eq!(
            build_dir_with("/tmp/b", "php", "https://php.net/php-8.5.12.tar.xz"),
            "/tmp/b/php/php-8.5.12"
        );
        assert_eq!(
            build_dir_with("data/build", "swoole", "https://x/swoole-6.2.5.tgz"),
            "data/build/swoole/swoole-6.2.5"
        );
    }

    fn product(name: &str, version: &str, series: &str) -> Target {
        Target {
            kind: Kind::Product,
            name: name.into(),
            version: version.into(),
            url: format!("https://example.com/{name}-{version}.tar.xz"),
            series: series.into(),
            ..Target::default()
        }
    }

    fn target(kind: Kind, name: &str, url: &str) -> Target {
        Target {
            kind,
            name: name.into(),
            url: url.into(),
            ..Target::default()
        }
    }

    #[test]
    fn build_dir_is_shared_by_deps_and_split_by_product_for_components() {
        let php = product("php", "8.5.12", "8.5");
        assert_eq!(
            product_build_root(&php.name, &php.series),
            ".phprt/build/build-php@8.5"
        );
        assert_eq!(
            build_dir_of(&php.name, &php, &php, Path::new("/proj/.phprt/opt")),
            ".phprt/build/build-php@8.5/php/php-8.5.12"
        );
        // 依赖按包共享，产品系列不进路径。
        assert_eq!(
            build_dir_of(
                &php.name,
                &php,
                &target(Kind::Dep, "libcurl", "https://curl.se/curl-8.23.0.tar.xz"),
                Path::new("/proj/.phprt/opt")
            ),
            format!(
                ".phprt/build/deps/src/libcurl/curl-8.23.0-build_id-{}/src",
                opt_scope(Path::new("/proj/.phprt/opt"))
            )
        );
        assert_eq!(
            build_dir_of(
                &php.name,
                &php,
                &target(
                    Kind::Component,
                    "swoole",
                    "https://pecl.php.net/get/swoole-6.2.5.tgz"
                ),
                Path::new("/proj/.phprt/opt")
            ),
            ".phprt/build/build-php@8.5/swoole/swoole-6.2.5"
        );

        // 工具跨产品共享，源码和安装前缀都放在 tools 下。
        assert_eq!(
            build_dir_of(
                &php.name,
                &php,
                &target(Kind::Tool, "autoconf", "https://x/autoconf-2.72.tar.gz"),
                Path::new("/proj/.phprt/opt")
            ),
            ".phprt/build/tools/src/autoconf/autoconf-2.72"
        );
        assert_eq!(
            component_build_dir(&php.name, &php, "openssl"),
            ".phprt/build/build-php@8.5/openssl/php-8.5.12"
        );
    }

    #[test]
    fn deps_share_one_source_tree_across_products() {
        let php85 = product("php", "8.5.12", "8.5");
        let php86 = product("php", "8.6.0", "8.6");
        let nginx = product("nginx", "1.30.0", "1.30");
        let libcurl = target(Kind::Dep, "libcurl", "https://curl.se/curl-8.23.0.tar.xz");
        let opt = Path::new("/proj/.phprt/opt");
        let other_opt = Path::new("/other/.phprt/opt");
        let scope = opt_scope(opt);
        // 工作区按 build_id + opt 根隔离；同一个 build_id 跨产品共用，不同 id 分开。
        assert_eq!(
            dep_workspace(&libcurl, "aaaa1111bbbb2222", opt),
            format!(".phprt/build/deps/src/libcurl/curl-8.23.0-aaaa1111-{scope}")
        );
        assert_eq!(
            dep_source_dir(&libcurl, "aaaa1111bbbb2222", opt),
            format!(".phprt/build/deps/src/libcurl/curl-8.23.0-aaaa1111-{scope}/src")
        );
        assert_eq!(
            dep_workspace(&libcurl, "aaaa1111bbbb2222", opt),
            dep_workspace(&libcurl, "aaaa1111ffff9999", opt),
            "8 位前缀相同的 build_id 用同一路径，完整身份由 session 校验"
        );
        assert_ne!(
            dep_workspace(&libcurl, "aaaa1111bbbb2222", opt),
            dep_workspace(&libcurl, "cccc3333dddd4444", opt)
        );
        assert_ne!(
            dep_workspace(&libcurl, "aaaa1111bbbb2222", opt),
            dep_workspace(&libcurl, "aaaa1111bbbb2222", other_opt),
            "opt 目录变化不能共用工作区"
        );
        // 产品系列不影响工作区路径，路径只由包名、源码名、short8 和 opt 根决定。
        assert_eq!(
            build_dir_of(&php85.name, &php85, &libcurl, opt),
            build_dir_of(&php86.name, &php86, &libcurl, opt)
        );
        assert_eq!(
            build_dir_of(&php85.name, &php85, &libcurl, opt),
            build_dir_of(&nginx.name, &nginx, &libcurl, opt)
        );

        // provider 用具体包名当目录，和 opt 条目、构建身份一致。
        let mut zlib = target(
            Kind::Dep,
            "zlib",
            "https://github.com/zlib-ng/zlib-ng/archive/refs/tags/2.3.3.tar.gz",
        );
        zlib.package = "zlib-ng-compat".into();
        assert_eq!(
            build_dir_of(&php85.name, &php85, &zlib, opt),
            format!(".phprt/build/deps/src/zlib-ng-compat/2.3.3-build_id-{scope}/src")
        );
        assert_eq!(
            dep_workspace(&zlib, "0123456789abcdef", opt),
            format!(".phprt/build/deps/src/zlib-ng-compat/2.3.3-01234567-{scope}")
        );
    }

    #[test]
    fn lock_paths_live_under_build_dir_locks() {
        let root = Path::new("/proj");
        assert_eq!(locks_dir(root), PathBuf::from("/proj/.phprt/build/.locks"));
        assert_eq!(
            product_lock_path(root, "php", "8.5"),
            PathBuf::from("/proj/.phprt/build/.locks/product-php@8.5.lock")
        );
        assert_eq!(
            dep_lock_path(
                root,
                "openssl",
                "3.5.10",
                "38d5a5b4ffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
            ),
            PathBuf::from("/proj/.phprt/build/.locks/dep-openssl-3.5.10-38d5a5b4.lock")
        );
    }

    #[test]
    fn different_product_series_get_separate_build_roots() {
        let php85 = product("php", "8.5.12", "8.5");
        let php86 = product("php", "8.6.0", "8.6");
        let nginx = product("nginx", "1.30.0", "1.30");
        assert_eq!(
            product_build_root(&php85.name, &php85.series),
            ".phprt/build/build-php@8.5"
        );
        assert_eq!(
            product_build_root(&php86.name, &php86.series),
            ".phprt/build/build-php@8.6"
        );
        assert_eq!(
            product_build_root(&nginx.name, &nginx.series),
            ".phprt/build/build-nginx@1.30"
        );
    }
}
