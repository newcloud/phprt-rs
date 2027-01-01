use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use phprt_download::GitHubProxy;
use serde::Deserialize;

/// 项目根下的配置文件。
pub const FILE_NAME: &str = "phprt.toml";

/// 项目根下的本机覆盖配置；存在时叠加在 `phprt.toml` 上，不进 Git。
pub const LOCAL_FILE_NAME: &str = "phprt.local.toml";

/// 项目根下的 `phprt.toml`：工具目录和下载配置。文件不存在时用内置默认值。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_switch")]
    pub enable_github_proxy_download: String,
    #[serde(default = "default_proxy_urls")]
    pub proxy_urls: Vec<String>,
    /// enable 时把 `goproxy` 注入构建子进程的 `GOPROXY`；disable 沿用宿主 go 的配置。
    #[serde(default = "default_goproxy_switch")]
    pub goproxy_enable: String,
    /// 注入的 `GOPROXY` 值，原样使用，例如 `https://goproxy.cn,direct`。
    #[serde(default)]
    pub goproxy: String,
    /// 构建实例自动装包前是否把包源换成国内镜像：enable / disable（默认）。
    #[serde(default = "default_goproxy_switch")]
    pub package_mirror_enable: String,
    /// 每种包管理器的镜像站根地址；phprt 按发行版补路径（/debian、/fedora 等）。
    #[serde(default)]
    pub package_mirror: PackageMirrorConfig,
    /// Go 运行时来源：auto（系统优先，不满足用本地）/ local（只用本地）/ system（只用系统）。
    #[serde(default = "default_goruntime")]
    pub goruntime: String,
    /// Go 的三个缓存目录（GOCACHE / GOMODCACHE / GOPATH）的开关：
    /// local（放 `<build>/goruntime/`，默认）/ system（用构建环境的）/ auto（跟随实际用的 Go）。
    #[serde(default = "default_gocache")]
    pub gocache: String,
    /// 资源目录（含 `packages/` 和 `bundles/`）；空表示按项目根 → 可执行文件目录
    /// 自动查找。相对路径按项目根解析。
    #[serde(default)]
    pub resources: String,
    /// 本地模式的工具目录（状态、安装树、缓存、备份），相对项目根；空表示 `.phprt`。
    /// 例：项目根 `/www/blog`，空 → `/www/blog/.phprt`，`data` → `/www/blog/data`。
    #[serde(default)]
    pub local_internal_dir: String,
    /// 本地模式的源码解压目录；空表示 `<local_internal_dir>/build`。可绝对或相对。
    #[serde(default)]
    pub local_build_dir: String,
    /// 本地模式的依赖共享存储；空表示 `<local_internal_dir>/opt`。可绝对或相对。
    #[serde(default)]
    pub opt_dir: String,
    /// 本地模式的组件登记文件备份目录；空表示用产品 recipe 的默认位置。
    #[serde(default)]
    pub local_backup_dir: String,
    /// 下载目录（两种模式共用）；空时本地用 internal/downloads、全局用 ~/phprtdownloads。
    #[serde(default)]
    pub download_dir: String,
    /// 全局模式的解压目录；空表示 `~/phprtbuild`。
    #[serde(default)]
    pub global_build_dir: String,
    /// 全局模式的依赖共享存储；空表示 `~/phprtopt`。
    #[serde(default)]
    pub global_opt_dir: String,
    /// 全局模式的备份目录；空表示 `~/phprtbackup`。
    #[serde(default)]
    pub global_backup_dir: String,
    /// 运行时共享库布局：`product-local`（默认）或 `shared-opt`。
    #[serde(default = "default_dependency_layout")]
    pub dependency_layout: String,
    /// 整机同时运行的编译任务总数；不写时取 CPU 数 - 1，最少 1。命令行 `--parallel` 优先。
    #[serde(default)]
    pub parallel: Option<usize>,
    /// 同时构建的节点数；不写时按 `parallel` 自动定，1 表示按构建顺序逐个构建。
    /// 命令行 `--nodes` 优先。
    #[serde(default)]
    pub nodes: Option<usize>,
    /// 主线补丁检查的交互开关；不记录产品、版本或组件。
    #[serde(default)]
    pub catalog: CatalogConfig,
    /// 编译器 wrapper 的调用日志和泄漏审计（批次目录的 `ccwrap.log` / `ccwrap-leak.log`）；
    /// 不写等于开，`false` 关闭。
    #[serde(default = "default_true")]
    pub ccwrap_audit: bool,
}

/// `goruntime`：用哪个 Go 二进制。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoRuntime {
    /// 构建环境里有满足版本的 Go 就用它，否则用本地安装 / 下载的。
    Auto,
    /// 只用本地安装 / 下载的 Go，忽略构建环境里的。
    Local,
    /// 只用构建环境里的 Go，没有或不满足直接报错。
    System,
}

/// `gocache`：Go 的三个缓存目录（`GOCACHE` / `GOMODCACHE` / `GOPATH`）放哪，
/// 和选哪个 Go（`goruntime`）是两个独立开关。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoCache {
    /// 跟随实际解析到的 Go：系统 Go 用构建环境的缓存，本地 Go 用 `<build>/goruntime`。
    Auto,
    /// 三个目录都放 `<build>/goruntime/`，跨产品和 Go 版本共享。
    Local,
    /// 三个变量都不注入，用构建环境自己的 `GOCACHE` / `GOMODCACHE` / `GOPATH`。
    System,
}

impl GoRuntime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Local => "local",
            Self::System => "system",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value.trim() {
            "auto" => Ok(Self::Auto),
            "local" => Ok(Self::Local),
            "system" => Ok(Self::System),
            other => bail!("{FILE_NAME}: goruntime 只能是 auto、local 或 system，实际是 {other}"),
        }
    }
}

impl GoCache {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Local => "local",
            Self::System => "system",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value.trim() {
            "auto" => Ok(Self::Auto),
            "local" => Ok(Self::Local),
            "system" => Ok(Self::System),
            other => bail!("{FILE_NAME}: gocache 只能是 auto、local 或 system，实际是 {other}"),
        }
    }
}

/// `[catalog]`：只放交互行为，不放数据源或组件选择。
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogConfig {
    /// true 时在真正构建前询问一次；false 时不问、不查，直接用本地。
    #[serde(default = "default_true")]
    pub ask_before_online_update: bool,
    /// 交互式询问的默认答案，只能是 y 或 n。
    #[serde(default = "default_answer")]
    pub default_answer: String,
}

impl Default for CatalogConfig {
    fn default() -> Self {
        Self {
            ask_before_online_update: true,
            default_answer: default_answer(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_answer() -> String {
    "y".to_owned()
}

/// 目录配置：空（或 `.`）视为没配置；去掉尾部 `/`；拒绝 `.`/`..` 段。
pub fn dir_value(key: &str, value: &str) -> Result<Option<String>> {
    let value = value.trim().trim_end_matches(['/', '\\']);
    if value.is_empty() {
        return Ok(None);
    }
    if value
        .split(['/', '\\'])
        .any(|part| part == "." || part == "..")
    {
        bail!("{FILE_NAME}: {key} 不能包含 . 或 .. 路径段");
    }
    Ok(Some(value.to_owned()))
}

fn default_switch() -> String {
    "enable".to_owned()
}

fn default_goproxy_switch() -> String {
    "disable".to_owned()
}

fn default_goruntime() -> String {
    "auto".to_owned()
}

fn default_gocache() -> String {
    "local".to_owned()
}

fn default_dependency_layout() -> String {
    "product-local".to_owned()
}

/// 运行时共享库布局：只决定共享依赖从哪里找，不改 `--static` 语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyLayout {
    /// 共享依赖复制到产品树的 `lib/phprt`，用 `$ORIGIN` RPATH。
    ProductLocal,
    /// 不复制；编译期给入口 ELF 写指向 opt 前缀的绝对 RPATH。
    SharedOpt,
}

impl DependencyLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProductLocal => "product-local",
            Self::SharedOpt => "shared-opt",
        }
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value.trim() {
            "product-local" => Ok(Self::ProductLocal),
            "shared-opt" => Ok(Self::SharedOpt),
            other => bail!(
                "{FILE_NAME}: dependency_layout 只能是 product-local 或 shared-opt，实际是 {other}"
            ),
        }
    }
}

/// 没配 `parallel` 时用 CPU 数 - 1，最少 1：留一个核给前台。
pub fn default_parallel() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1))
        .unwrap_or(1)
        .max(1)
}

/// `[package_mirror]`：镜像站根地址，例如 `https://mirrors.tuna.tsinghua.edu.cn`。
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackageMirrorConfig {
    #[serde(default)]
    pub apt: String,
    /// Fedora 仓库（`fedora*.repo`）。
    #[serde(default)]
    pub dnf: String,
    /// openEuler 仓库（`openEuler.repo`）。
    #[serde(default)]
    pub openeuler: String,
    /// AlmaLinux 仓库（`almalinux-*.repo`）。
    #[serde(default)]
    pub almalinux: String,
}

fn default_proxy_urls() -> Vec<String> {
    GitHubProxy::default().urls
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enable_github_proxy_download: default_switch(),
            proxy_urls: default_proxy_urls(),
            goproxy_enable: default_goproxy_switch(),
            goproxy: String::new(),
            package_mirror_enable: default_goproxy_switch(),
            package_mirror: PackageMirrorConfig::default(),
            goruntime: default_goruntime(),
            gocache: default_gocache(),
            resources: String::new(),
            local_internal_dir: String::new(),
            local_build_dir: String::new(),
            opt_dir: String::new(),
            local_backup_dir: String::new(),
            download_dir: String::new(),
            global_build_dir: String::new(),
            global_opt_dir: String::new(),
            global_backup_dir: String::new(),
            dependency_layout: default_dependency_layout(),
            parallel: None,
            nodes: None,
            catalog: CatalogConfig::default(),
            ccwrap_audit: true,
        }
    }
}

/// 读一个配置文件并单独校验。文件不存在时返回 None；未知字段、类型错误和 TOML
/// 语法错误都带上这个文件的路径。
fn read_config(path: &Path) -> Result<Option<(Config, toml::Value)>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    let value: toml::Value =
        toml::from_str(&text).with_context(|| format!("{} 不是合法的配置", path.display()))?;
    let config: Config = value
        .clone()
        .try_into()
        .with_context(|| format!("{} 不是合法的配置", path.display()))?;
    Ok(Some((config, value)))
}

/// 把 `overlay` 合并到 `base` 上：表逐键递归合并，数组和标量整体替换。
fn merge_config(base: &mut toml::Value, overlay: toml::Value) {
    match (base, overlay) {
        (toml::Value::Table(base), toml::Value::Table(overlay)) => {
            for (key, value) in overlay {
                match base.get_mut(&key) {
                    Some(slot) => merge_config(slot, value),
                    None => {
                        base.insert(key, value);
                    }
                }
            }
        }
        (base, overlay) => *base = overlay,
    }
}

impl Config {
    /// 读单个配置文件；不存在时用内置默认值。`-c/--config` 用这个语义，不叠加本地覆盖。
    pub fn load(path: &Path) -> Result<Self> {
        let config = match read_config(path)? {
            Some((config, _)) => config,
            None => Self::default(),
        };
        config.validate()?;
        Ok(config)
    }

    /// 项目默认配置：`path`（`phprt.toml`）叠加同目录的 `phprt.local.toml`。
    /// 两个文件都不存在时用内置默认值；本地文件只覆盖它写出的字段。
    pub fn load_project(path: &Path) -> Result<Self> {
        let local = path.with_file_name(LOCAL_FILE_NAME);
        let mut merged = toml::Value::Table(toml::Table::new());
        for file in [path, local.as_path()] {
            if let Some((_, value)) = read_config(file)? {
                merge_config(&mut merged, value);
            }
        }
        let config: Self = merged.try_into().with_context(|| {
            format!(
                "{} 与 {} 合并后不是合法的配置",
                path.display(),
                local.display()
            )
        })?;
        config.validate()?;
        Ok(config)
    }

    /// 对反序列化后的值做语义校验：开关取值、目录和并发数。
    fn validate(&self) -> Result<()> {
        self.github_proxy()?;
        self.goproxy()?;
        self.goruntime()?;
        self.gocache()?;
        self.dependency_layout()?;
        self.local_internal_dir_name()?;
        self.local_build_dir_value()?;
        self.local_opt_dir_value()?;
        self.local_backup_dir_name()?;
        self.download_dir_name()?;
        self.global_build_dir_name()?;
        self.global_opt_dir_name()?;
        self.global_backup_dir_name()?;
        self.parallel()?;
        self.nodes()?;
        self.catalog_default_answer()?;
        Ok(())
    }

    /// 配置里的资源目录；没配置或为空时返回 None。
    pub fn resources_path(&self) -> Option<PathBuf> {
        let value = self.resources.trim();
        if value.is_empty() {
            None
        } else {
            Some(PathBuf::from(value))
        }
    }

    /// 运行时共享库布局；未知值在配置加载时已经报错。
    pub fn dependency_layout(&self) -> Result<DependencyLayout> {
        DependencyLayout::parse(&self.dependency_layout)
    }

    /// 本地模式的工具目录：空配置时是 `.phprt`；可绝对或相对（相对项目根）。
    pub fn local_internal_dir_name(&self) -> Result<String> {
        Ok(dir_value("local_internal_dir", &self.local_internal_dir)?
            .unwrap_or_else(|| crate::layout::DEFAULT_INTERNAL_DIR.to_owned()))
    }

    /// 本地模式显式配置的解压目录；None 表示跟随 `<local_internal_dir>/build`。
    /// 默认值由调用方用实际生效的 `local_internal_dir` 计算，见 `layout::local_build_dir_for`。
    pub fn local_build_dir_value(&self) -> Result<Option<String>> {
        dir_value("local_build_dir", &self.local_build_dir)
    }

    /// 本地模式显式配置的依赖共享存储；None 表示跟随 `<local_internal_dir>/opt`。
    /// 默认值由调用方用实际生效的 `local_internal_dir` 计算，见 `layout::local_opt_dir_for`。
    pub fn local_opt_dir_value(&self) -> Result<Option<String>> {
        dir_value("opt_dir", &self.opt_dir)
    }

    /// 全局模式的依赖共享存储；默认 `~/phprtopt`。
    pub fn global_opt_dir_name(&self) -> Result<String> {
        Ok(dir_value("global_opt_dir", &self.global_opt_dir)?
            .unwrap_or_else(|| "~/phprtopt".to_owned()))
    }

    /// 本地模式的备份目录：空配置时为 None，用产品 recipe 的默认位置。
    pub fn local_backup_dir_name(&self) -> Result<Option<String>> {
        dir_value("local_backup_dir", &self.local_backup_dir)
    }

    /// 下载目录（两种模式共用）；空表示按模式用默认位置。
    pub fn download_dir_name(&self) -> Result<Option<String>> {
        dir_value("download_dir", &self.download_dir)
    }

    /// 全局模式解压目录；默认 `~/phprtbuild`。
    pub fn global_build_dir_name(&self) -> Result<String> {
        Ok(dir_value("global_build_dir", &self.global_build_dir)?
            .unwrap_or_else(|| "~/phprtbuild".to_owned()))
    }

    /// 全局模式备份目录；默认 `~/phprtbackup`。
    pub fn global_backup_dir_name(&self) -> Result<String> {
        Ok(dir_value("global_backup_dir", &self.global_backup_dir)?
            .unwrap_or_else(|| "~/phprtbackup".to_owned()))
    }

    /// 同时构建的节点数；未配置时 None（按 parallel 自动定）。
    pub fn nodes(&self) -> Result<Option<usize>> {
        match self.nodes {
            Some(0) => bail!("{FILE_NAME}: nodes 至少为 1"),
            other => Ok(other),
        }
    }

    /// 整机编译任务总数：串行时是 `make -j` / `CMAKE_BUILD_PARALLEL_LEVEL` 的值，分层并发时是
    /// 共享 jobserver 的总并发；未配置时 CPU 数 - 1，最少 1。
    pub fn parallel(&self) -> Result<usize> {
        match self.parallel {
            None => Ok(default_parallel()),
            Some(0) => bail!("{FILE_NAME}: parallel 至少为 1"),
            Some(n) => Ok(n),
        }
    }

    /// 交互式询问的默认答案；只接受 y / n。
    pub fn catalog_default_answer(&self) -> Result<bool> {
        match self
            .catalog
            .default_answer
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "y" => Ok(true),
            "n" => Ok(false),
            other => bail!("{FILE_NAME}: catalog.default_answer 只能是 y 或 n，实际是 {other}"),
        }
    }

    /// 校验开关并转换成下载器使用的设置。
    pub fn github_proxy(&self) -> Result<GitHubProxy> {
        let enabled = match self.enable_github_proxy_download.trim() {
            "enable" => true,
            "disable" => false,
            other => bail!(
                "{FILE_NAME}: enable_github_proxy_download 只能是 enable 或 disable，实际是 {other}"
            ),
        };
        Ok(GitHubProxy {
            enabled,
            urls: self.proxy_urls.clone(),
        })
    }

    /// 构建子进程要注入的 `GOPROXY`；disable 时返回 None，沿用宿主 go 的配置。
    pub fn goproxy(&self) -> Result<Option<String>> {
        let enabled = match self.goproxy_enable.trim() {
            "enable" => true,
            "disable" => false,
            other => bail!("{FILE_NAME}: goproxy_enable 只能是 enable 或 disable，实际是 {other}"),
        };
        if !enabled {
            return Ok(None);
        }
        let value = self.goproxy.trim();
        if value.is_empty() {
            bail!("{FILE_NAME}: goproxy_enable = \"enable\" 时必须设置 goproxy");
        }
        Ok(Some(value.to_owned()))
    }

    /// 构建实例自动装包用的包源镜像；disable 时返回 None。
    pub fn package_mirror(&self) -> Result<Option<PackageMirrorConfig>> {
        let enabled = match self.package_mirror_enable.trim() {
            "enable" => true,
            "disable" => false,
            other => {
                bail!("{FILE_NAME}: package_mirror_enable 只能是 enable 或 disable，实际是 {other}")
            }
        };
        if !enabled {
            return Ok(None);
        }
        let mirror = &self.package_mirror;
        let keys = [
            ("apt", &mirror.apt),
            ("dnf", &mirror.dnf),
            ("openeuler", &mirror.openeuler),
            ("almalinux", &mirror.almalinux),
        ];
        if keys.iter().all(|(_, value)| value.trim().is_empty()) {
            bail!(
                "{FILE_NAME}: package_mirror_enable = \"enable\" 时 [package_mirror] 至少要写 apt、dnf、openeuler、almalinux 中的一项"
            );
        }
        for (key, value) in keys {
            let value = value.trim();
            if !value.is_empty() && !(value.starts_with("https://") || value.starts_with("http://"))
            {
                bail!(
                    "{FILE_NAME}: package_mirror.{key} 必须以 http:// 或 https:// 开头，实际是 {value}"
                );
            }
        }
        Ok(Some(PackageMirrorConfig {
            apt: mirror.apt.trim().trim_end_matches('/').to_owned(),
            dnf: mirror.dnf.trim().trim_end_matches('/').to_owned(),
            openeuler: mirror.openeuler.trim().trim_end_matches('/').to_owned(),
            almalinux: mirror.almalinux.trim().trim_end_matches('/').to_owned(),
        }))
    }

    /// Go 运行时来源策略；默认 auto。
    pub fn goruntime(&self) -> Result<GoRuntime> {
        GoRuntime::parse(&self.goruntime)
    }

    /// Go 缓存位置策略；默认 local。
    pub fn gocache(&self) -> Result<GoCache> {
        GoCache::parse(&self.gocache)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_uses_builtin_defaults() {
        let config = Config::load(Path::new("/nonexistent/phprt.toml")).unwrap();
        let proxy = config.github_proxy().unwrap();
        assert!(proxy.enabled);
        assert_eq!(proxy.urls.len(), 4);
    }

    #[test]
    fn disable_turns_off_mirrors() {
        let config: Config = toml::from_str(
            "enable_github_proxy_download = \"disable\"\nproxy_urls = [\"https://gh-proxy.com/\"]\n",
        )
        .unwrap();
        assert!(!config.github_proxy().unwrap().enabled);
    }

    #[test]
    fn parallel_defaults_to_cpus_minus_one() {
        let config = Config::load(Path::new("/nonexistent/phprt.toml")).unwrap();
        assert_eq!(config.parallel().unwrap(), default_parallel());
        // 单核机器上 -1 会变成 0，必须兜到 1。
        assert!(config.parallel().unwrap() >= 1);
    }

    #[test]
    fn parallel_accepts_explicit_value() {
        let config: Config = toml::from_str("parallel = 6\n").unwrap();
        assert_eq!(config.parallel().unwrap(), 6);
    }

    #[test]
    fn dependency_layout_defaults_to_product_local() {
        let config = Config::load(Path::new("/nonexistent/phprt.toml")).unwrap();
        assert_eq!(
            config.dependency_layout().unwrap(),
            DependencyLayout::ProductLocal
        );
    }

    #[test]
    fn dependency_layout_accepts_shared_opt() {
        let config: Config = toml::from_str("dependency_layout = \"shared-opt\"\n").unwrap();
        assert_eq!(
            config.dependency_layout().unwrap(),
            DependencyLayout::SharedOpt
        );
    }

    #[test]
    fn dependency_layout_rejects_unknown_value() {
        let config: Config = toml::from_str("dependency_layout = \"copy\"\n").unwrap();
        let err = config.dependency_layout().unwrap_err().to_string();
        assert!(err.contains("shared-opt"), "{err}");
        assert!(err.contains("copy"), "{err}");
    }

    #[test]
    fn zero_parallel_is_an_error() {
        let config: Config = toml::from_str("parallel = 0\n").unwrap();
        let err = config.parallel().unwrap_err().to_string();
        assert!(err.contains("parallel"), "{err}");
    }

    #[test]
    fn zero_nodes_is_an_error() {
        let config: Config = toml::from_str("nodes = 0\n").unwrap();
        let err = config.nodes().unwrap_err().to_string();
        assert!(err.contains("nodes"), "{err}");
    }

    #[test]
    fn internal_dir_defaults_to_dot_phprt() {
        let config = Config::load(Path::new("/nonexistent/phprt.toml")).unwrap();
        assert_eq!(config.local_internal_dir_name().unwrap(), ".phprt");

        let config: Config = toml::from_str("local_internal_dir = \"\"\n").unwrap();
        assert_eq!(config.local_internal_dir_name().unwrap(), ".phprt");

        let config: Config = toml::from_str("local_internal_dir = \"data\"\n").unwrap();
        assert_eq!(config.local_internal_dir_name().unwrap(), "data");
    }

    #[test]
    fn dirs_accept_paths_but_not_dot_dot() {
        // 绝对路径和带子目录的相对路径都允许。
        for ok in ["/opt/php", "data/phprt", ".phprt"] {
            let config: Config = toml::from_str(&format!("local_internal_dir = '{ok}'\n")).unwrap();
            assert_eq!(config.local_internal_dir_name().unwrap(), ok);
        }
        for bad in ["../x", "a/../../b", ".", "..", "/opt/../x"] {
            let config: Config =
                toml::from_str(&format!("local_internal_dir = '{bad}'\n")).unwrap();
            assert!(config.local_internal_dir_name().is_err(), "{bad}");
        }

        let config: Config = toml::from_str(
            "local_build_dir = '/tmp/phprt-build'\nopt_dir = 'shared-opt'\nlocal_backup_dir = 'backups'\n",
        )
        .unwrap();
        assert_eq!(
            config.local_build_dir_value().unwrap().as_deref(),
            Some("/tmp/phprt-build")
        );
        assert_eq!(
            config.local_opt_dir_value().unwrap().as_deref(),
            Some("shared-opt")
        );
        assert_eq!(
            config.local_backup_dir_name().unwrap().as_deref(),
            Some("backups")
        );
        assert_eq!(Config::default().local_backup_dir_name().unwrap(), None);
        assert_eq!(Config::default().local_build_dir_value().unwrap(), None);
        assert_eq!(Config::default().local_opt_dir_value().unwrap(), None);

        // 没配 local_build_dir 时跟随工具目录。
        let internal = Config::default().local_internal_dir_name().unwrap();
        assert_eq!(
            crate::layout::local_build_dir_for(&internal),
            ".phprt/build"
        );
        let config: Config = toml::from_str("local_internal_dir = 'data'\n").unwrap();
        let internal = config.local_internal_dir_name().unwrap();
        assert_eq!(crate::layout::local_build_dir_for(&internal), "data/build");
    }

    #[test]
    fn global_dirs_default_to_home_names() {
        let config = Config::default();
        assert_eq!(config.download_dir_name().unwrap(), None);
        assert_eq!(config.global_build_dir_name().unwrap(), "~/phprtbuild");
        assert_eq!(config.global_opt_dir_name().unwrap(), "~/phprtopt");
        assert_eq!(config.global_backup_dir_name().unwrap(), "~/phprtbackup");

        let config: Config = toml::from_str(
            "download_dir = '/data/downloads'\nglobal_build_dir = '/data/build'\nglobal_opt_dir = '/data/opt'\nglobal_backup_dir = 'backups'\n",
        )
        .unwrap();
        assert_eq!(
            config.download_dir_name().unwrap().as_deref(),
            Some("/data/downloads")
        );
        assert_eq!(config.global_build_dir_name().unwrap(), "/data/build");
        assert_eq!(config.global_opt_dir_name().unwrap(), "/data/opt");
        assert_eq!(config.global_backup_dir_name().unwrap(), "backups");
    }

    #[test]
    fn unknown_config_key_is_rejected() {
        let err = toml::from_str::<Config>("internal_dir = 'x'\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("unknown field"), "{err}");
    }

    #[test]
    fn unknown_switch_is_rejected() {
        let config: Config = toml::from_str("enable_github_proxy_download = \"yes\"\n").unwrap();
        assert!(config.github_proxy().is_err());
    }

    #[test]
    fn ccwrap_audit_defaults_on() {
        let config: Config = toml::from_str("").unwrap();
        assert!(config.ccwrap_audit);
        let config: Config = toml::from_str("ccwrap_audit = false\n").unwrap();
        assert!(!config.ccwrap_audit);
    }

    #[test]
    fn catalog_defaults_to_asking_with_yes() {
        let config: Config = toml::from_str("").unwrap();
        assert!(config.catalog.ask_before_online_update);
        assert!(config.catalog_default_answer().unwrap());
    }

    #[test]
    fn catalog_answer_and_switch_are_validated() {
        let config: Config =
            toml::from_str("[catalog]\nask_before_online_update = false\ndefault_answer = \"n\"\n")
                .unwrap();
        assert!(!config.catalog.ask_before_online_update);
        assert!(!config.catalog_default_answer().unwrap());

        let config: Config = toml::from_str("[catalog]\ndefault_answer = \"yes\"\n").unwrap();
        let err = config.catalog_default_answer().unwrap_err().to_string();
        assert!(err.contains("default_answer"), "{err}");
    }

    #[test]
    fn unknown_catalog_key_is_an_error() {
        let err = toml::from_str::<Config>("[catalog]\nprompt = false\n").unwrap_err();
        assert!(err.to_string().contains("prompt"), "{err}");
    }

    #[test]
    fn goproxy_is_off_by_default() {
        assert_eq!(Config::default().goproxy().unwrap(), None);
        let config: Config = toml::from_str("goproxy = \"https://goproxy.cn,direct\"\n").unwrap();
        assert_eq!(config.goproxy().unwrap(), None);
    }

    #[test]
    fn goproxy_needs_a_value_when_enabled() {
        let config: Config = toml::from_str("goproxy_enable = \"enable\"\n").unwrap();
        let err = config.goproxy().unwrap_err().to_string();
        assert!(err.contains("goproxy"), "{err}");

        let config: Config = toml::from_str(
            "goproxy_enable = \"enable\"\ngoproxy = \"https://goproxy.cn,direct\"\n",
        )
        .unwrap();
        assert_eq!(
            config.goproxy().unwrap().as_deref(),
            Some("https://goproxy.cn,direct")
        );

        let config: Config = toml::from_str("goproxy_enable = \"yes\"\n").unwrap();
        assert!(config.goproxy().is_err());
    }

    fn config_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("phprt-config-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_config(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn layered_defaults_when_both_files_are_missing() {
        let dir = config_dir("layered-missing");
        let config = Config::load_project(&dir.join(FILE_NAME)).unwrap();
        assert!(config.github_proxy().unwrap().enabled);
        assert_eq!(config.proxy_urls.len(), 4);
        assert_eq!(config.parallel().unwrap(), default_parallel());
        assert_eq!(config.goproxy().unwrap(), None);
    }

    #[test]
    fn layered_reads_project_file_only() {
        let dir = config_dir("layered-project");
        write_config(
            &dir,
            FILE_NAME,
            "parallel = 6\nlocal_internal_dir = 'data'\n",
        );
        let config = Config::load_project(&dir.join(FILE_NAME)).unwrap();
        assert_eq!(config.parallel().unwrap(), 6);
        assert_eq!(config.local_internal_dir_name().unwrap(), "data");
    }

    #[test]
    fn layered_reads_local_file_only() {
        let dir = config_dir("layered-local");
        write_config(&dir, LOCAL_FILE_NAME, "download_dir = '/data/dl'\n");
        let config = Config::load_project(&dir.join(FILE_NAME)).unwrap();
        assert_eq!(
            config.download_dir_name().unwrap().as_deref(),
            Some("/data/dl")
        );
        assert_eq!(config.parallel().unwrap(), default_parallel());
    }

    #[test]
    fn local_file_overrides_project_file() {
        let dir = config_dir("layered-override");
        write_config(&dir, FILE_NAME, "parallel = 6\n");
        write_config(&dir, LOCAL_FILE_NAME, "parallel = 2\n");
        let config = Config::load_project(&dir.join(FILE_NAME)).unwrap();
        assert_eq!(config.parallel().unwrap(), 2);
    }

    #[test]
    fn local_file_only_overrides_declared_keys() {
        let dir = config_dir("layered-partial");
        write_config(
            &dir,
            FILE_NAME,
            "parallel = 6\nlocal_build_dir = '/p/build'\n",
        );
        write_config(&dir, LOCAL_FILE_NAME, "download_dir = '/data/dl'\n");
        let config = Config::load_project(&dir.join(FILE_NAME)).unwrap();
        assert_eq!(config.parallel().unwrap(), 6);
        assert_eq!(
            config.local_build_dir_value().unwrap().as_deref(),
            Some("/p/build")
        );
        assert_eq!(
            config.download_dir_name().unwrap().as_deref(),
            Some("/data/dl")
        );
    }

    #[test]
    fn local_file_can_override_with_builtin_default() {
        let dir = config_dir("layered-default-value");
        write_config(
            &dir,
            FILE_NAME,
            "goproxy_enable = 'enable'\ngoproxy = 'https://goproxy.cn,direct'\n\n\
             [catalog]\nask_before_online_update = false\ndefault_answer = 'n'\n",
        );
        write_config(
            &dir,
            LOCAL_FILE_NAME,
            "goproxy_enable = 'disable'\n\n[catalog]\ndefault_answer = 'y'\n",
        );
        let config = Config::load_project(&dir.join(FILE_NAME)).unwrap();
        assert_eq!(config.goproxy().unwrap(), None);
        // [catalog] 是表，逐键合并：没写的 ask_before_online_update 保留项目配置。
        assert!(!config.catalog.ask_before_online_update);
        assert!(config.catalog_default_answer().unwrap());
    }

    #[test]
    fn invalid_config_file_names_itself() {
        let dir = config_dir("layered-invalid");
        write_config(&dir, FILE_NAME, "internal_dir = 'x'\n");
        let err = Config::load_project(&dir.join(FILE_NAME))
            .unwrap_err()
            .to_string();
        assert!(err.contains(FILE_NAME), "{err}");

        write_config(&dir, FILE_NAME, "parallel = 6\n");
        write_config(&dir, LOCAL_FILE_NAME, "internal_dir = 'x'\n");
        let err = Config::load_project(&dir.join(FILE_NAME))
            .unwrap_err()
            .to_string();
        assert!(err.contains(LOCAL_FILE_NAME), "{err}");

        write_config(&dir, LOCAL_FILE_NAME, "parallel = 'x'\n");
        let err = Config::load_project(&dir.join(FILE_NAME))
            .unwrap_err()
            .to_string();
        assert!(err.contains(LOCAL_FILE_NAME), "{err}");

        write_config(&dir, LOCAL_FILE_NAME, "parallel = \n");
        let err = Config::load_project(&dir.join(FILE_NAME))
            .unwrap_err()
            .to_string();
        assert!(err.contains(LOCAL_FILE_NAME), "{err}");
    }

    #[test]
    fn go_policies_default_to_auto_and_local() {
        let config = Config::load(Path::new("/nonexistent/phprt.toml")).unwrap();
        assert_eq!(config.goruntime().unwrap(), GoRuntime::Auto);
        assert_eq!(config.gocache().unwrap(), GoCache::Local);
    }

    #[test]
    fn go_policies_accept_the_three_values() {
        let config: Config =
            toml::from_str("goruntime = \"system\"\ngocache = \"system\"\n").unwrap();
        assert_eq!(config.goruntime().unwrap(), GoRuntime::System);
        assert_eq!(config.gocache().unwrap(), GoCache::System);

        let config: Config = toml::from_str("goruntime = \"local\"\ngocache = \"auto\"\n").unwrap();
        assert_eq!(config.goruntime().unwrap(), GoRuntime::Local);
        assert_eq!(config.gocache().unwrap(), GoCache::Auto);

        let config: Config = toml::from_str("goruntime = \"path\"\n").unwrap();
        let err = config.goruntime().unwrap_err().to_string();
        assert!(err.contains("goruntime"), "{err}");

        let config: Config = toml::from_str("gocache = \"off\"\n").unwrap();
        let err = config.gocache().unwrap_err().to_string();
        assert!(err.contains("gocache"), "{err}");
    }

    #[test]
    fn explicit_config_is_not_merged_with_local_file() {
        let dir = config_dir("layered-explicit");
        write_config(&dir, FILE_NAME, "parallel = 6\n");
        write_config(&dir, LOCAL_FILE_NAME, "parallel = 2\n");
        let config = Config::load(&dir.join(FILE_NAME)).unwrap();
        assert_eq!(config.parallel().unwrap(), 6);
    }
}
