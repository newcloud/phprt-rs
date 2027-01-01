mod actions;
mod audit;
mod behavior;
mod bind;
mod build;
mod buildenv;
mod bundle;
mod catalog;
mod ccwrap;
mod compiler;
mod config;
mod dep_source;
mod domain;
mod elf;
mod filelock;
mod flow;
mod host_commands;
mod image;
mod image_family;
mod install_tools;
mod jobserver;
mod layout;
mod libinstall;
mod linker;
mod lock;
mod lto;
mod manage;
mod marker;
mod options;
mod package;
mod package_mirror;
mod patch_check;
mod plan;
mod platform;
mod recipe;
mod render;
mod runlog;
mod sections;
mod session;
mod sources;
mod spec;
mod state;
mod strip;
mod toolchain;
mod tools;
mod variant;
mod version;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Parser, Subcommand};

use crate::bundle::{Bundle, BundleLayers};
use crate::catalog::Catalog;
use crate::platform::PlatformContext;
use crate::recipe::{Kind, RawComponent, RecipeMeta, Registry, Selection, Strategy, Target};
use crate::state::ProjectState;
use phprt_ui::Mode;

#[derive(Parser)]
#[command(
    name = "phprt",
    version,
    about = "phprt v3：Starlark 写 recipe，Rust 负责求解、下载、解压和构建"
)]
struct Cli {
    /// 配置文件；默认 <root>/phprt.toml，空值按默认处理
    #[arg(short = 'c', long = "config", global = true, value_parser = path_value)]
    config: Option<PathBuf>,

    /// 资源目录（含 packages/ 和 bundles/）；覆盖 phprt.toml 的 resources
    #[arg(long, global = true, value_name = "DIR", value_parser = path_value)]
    resources: Option<PathBuf>,

    /// Platform Bundle 名字（bundles/platform/*.toml 的 name）；不写时用 default = true
    #[arg(long = "platform-bundle", global = true, value_name = "NAME")]
    platform_bundle: Option<String>,

    /// 项目根目录；本地模式的工具目录默认 <root>/.phprt
    #[arg(long, default_value = ".", global = true)]
    root: PathBuf,

    /// 本地模式的工具目录；覆盖 local_internal_dir，可绝对或相对
    #[arg(long = "internal-dir", global = true, value_parser = path_value)]
    internal_dir: Option<PathBuf>,

    /// 解压目录；默认 <工具目录>/build（全局模式 ~/phprtbuild），可绝对或相对
    #[arg(long = "build-dir", global = true, value_parser = path_value)]
    build_dir: Option<PathBuf>,

    /// 依赖共享存储；默认 <工具目录>/opt（全局模式 ~/phprtopt），可绝对或相对
    #[arg(long = "opt-dir", global = true, value_parser = path_value)]
    opt_dir: Option<PathBuf>,

    /// 备份目录；覆盖 local_backup_dir / global_backup_dir，可绝对或相对
    #[arg(long = "backup-dir", global = true, value_parser = path_value)]
    backup_dir: Option<PathBuf>,

    /// 整机同时运行的编译任务总数；覆盖 phprt.toml 的 parallel，默认 CPU 数 - 1（最少 1）。shell 的 MAKEFLAGS 无效
    #[arg(long, global = true, value_name = "N")]
    parallel: Option<usize>,

    /// 同时构建的节点数；覆盖 phprt.toml 的 nodes，默认按 --parallel 自动定，1 表示逐个构建
    #[arg(long, global = true, value_name = "N")]
    nodes: Option<usize>,

    /// 全局模式：把产品直接装到 --prefix，不在项目里生成安装树
    #[arg(long, global = true)]
    global: bool,

    /// 全局安装目录；只在 --global 时使用
    #[arg(long, global = true, value_parser = path_value)]
    prefix: Option<PathBuf>,

    /// 下载缓存目录；两种模式都可用，覆盖 phprt.toml 的 download_dir
    #[arg(long = "download-dir", global = true, value_parser = path_value)]
    download_dir: Option<PathBuf>,

    /// 批次日志目录名，也是任务名；不传时任务名用命令行本身，目录名是 <命令行哈希>-<时间>。
    /// install / build / update / add / remove 总会开一个批次，日志写进 <build-dir>/logs/<目录名>/
    #[arg(long = "log-batch", global = true, value_name = "NAME")]
    log_batch: Option<String>,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Clone)]
enum Cmd {
    /// 列出当前项目的安装实例
    List {
        #[arg(hide = true, value_name = "TARGET")]
        target: Option<String>,
        #[arg(long, hide = true)]
        available: bool,
        #[arg(long = "class", hide = true, value_name = "PRODUCT")]
        class: Option<String>,
        #[arg(long, hide = true, value_name = "SERIES")]
        version: Option<String>,
        #[arg(long, hide = true)]
        installed: bool,
        #[arg(long, hide = true)]
        pending: bool,
    },
    /// 查看单个安装实例的方案和组件状态
    Show {
        /// 安装目标@系列，如 php@8.5
        target: String,
        #[command(flatten)]
        type_arg: TypeArg,
        /// 只列已安装
        #[arg(long, conflicts_with = "pending")]
        installed: bool,
        /// 只列已加入方案但未安装
        #[arg(long)]
        pending: bool,
    },
    /// 列出仓库声明的可用安装目标
    Available {
        /// 只看某个逻辑产品
        #[arg(long, value_name = "PRODUCT")]
        product: Option<String>,
        /// 只看某个产品系列
        #[arg(long, value_name = "SERIES")]
        series: Option<String>,
    },
    /// 打印依赖关系
    Graph {
        /// 产品@系列，如 php@8.5
        target: String,
    },
    /// 从已安装树产出最小 OCI 运行镜像
    Build {
        /// 产品@系列，如 php@8.5
        target: String,
        /// 镜像 tag；默认 <产品>:<补丁>
        #[arg(long, value_name = "TAG")]
        tag: Option<String>,
        /// 运行 base 镜像引用或 digest；默认复用构建环境（宿主构建用宿主 glibc）
        #[arg(long = "runtime-base", value_name = "IMAGE")]
        runtime_base: Option<String>,
        /// 生成后用 podman / docker 导入
        #[arg(long)]
        load: bool,
    },
    /// 求解并打印构建计划（只读）
    Plan {
        /// 产品@系列，如 php@8.5
        target: String,
        #[command(flatten)]
        type_arg: TypeArg,
        #[command(flatten)]
        runtime_lib: RuntimeLibArgs,
        #[command(flatten)]
        lib_variant: LibVariantArgs,
        /// 目标，如 product:php@8.5.12 / component:curl / dep:openssl
        goal: Option<String>,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
        /// 把已有组件和依赖锁到 state 记录的实际补丁
        #[arg(long)]
        lock: bool,
        /// Linker：system 或 packages/toolchain.toml 里的名字；本次强制选择，缺工具时报错不回退
        #[arg(long, value_name = "NAME")]
        linker: Option<String>,
        /// 编译器族：gcc / clang；本次强制选择，缺编译器时报错不回退
        #[arg(long = "toolchain", value_name = "FAMILY")]
        toolchain: Option<String>,
        /// 用哪个构建镜像预览（digest / digest 前缀 / 别名 / 镜像引用），不写 state
        #[arg(long, value_name = "IMAGE")]
        image: Option<String>,
        /// 使用已有的全局构建实例
        #[arg(long, value_name = "INSTANCE", conflicts_with = "instance_name")]
        instance: Option<String>,
        /// 新建实例时使用的名字
        #[arg(
            long = "instance-name",
            value_name = "NAME",
            conflicts_with = "instance"
        )]
        instance_name: Option<String>,
        #[command(flatten)]
        components: ComponentArgs,
        #[command(flatten)]
        domain: DomainArgs,
        #[command(flatten)]
        strip: StripArgs,
        #[command(flatten)]
        lto: LtoArgs,
        /// FrankenPHP 专用的 PHP 安装树路径（需要 embed + ZTS）
        #[arg(long = "php-path", value_name = "PATH", value_parser = path_value, help_heading = "FrankenPHP 专用")]
        php_path: Option<PathBuf>,
    },
    /// 打印一条可复制执行的重建命令
    Scheme {
        /// 产品@系列，如 php@8.5
        target: String,
        #[command(flatten)]
        type_arg: TypeArg,
        /// 导出产品补丁、实际版本线和精确补丁
        #[arg(long)]
        lock: bool,
    },
    /// 下载、解压、编译并安装；只接受一个产品
    Install {
        /// 产品@系列，如 php@8.5；后面可以再跟一份完整方案列表
        target: Vec<String>,
        #[command(flatten)]
        type_arg: TypeArg,
        #[command(flatten)]
        runtime_lib: RuntimeLibArgs,
        #[command(flatten)]
        lib_variant: LibVariantArgs,
        #[command(flatten)]
        components: ComponentArgs,
        #[command(flatten)]
        domain: DomainArgs,
        #[command(flatten)]
        strip: StripArgs,
        #[command(flatten)]
        lto: LtoArgs,
        #[command(flatten)]
        download: DownloadArgs,
        /// 按已安装的方案和版本线重装；旧安装树先改名备份
        #[arg(long, conflicts_with = "reset")]
        reinstall: bool,
        /// 忽略已安装的组件和版本选择，按当前默认配置重新安装
        #[arg(long, conflicts_with_all = ["reinstall", "lock"])]
        reset: bool,
        /// 本次不备份 PHP 扩展的 ini
        #[arg(long = "no-backup-php-ext-ini")]
        no_backup_php_ext_ini: bool,
        /// 把已有组件和依赖锁到 state 记录的实际补丁
        #[arg(long)]
        lock: bool,
        /// Linker：system 或 packages/toolchain.toml 里的名字；本次强制选择，缺工具时报错不回退
        #[arg(long, value_name = "NAME")]
        linker: Option<String>,
        /// 编译器族：gcc / clang；本次强制选择，缺编译器时报错不回退
        #[arg(long = "toolchain", value_name = "FAMILY")]
        toolchain: Option<String>,
        /// 用哪个构建镜像（digest / digest 前缀 / 别名 / 镜像引用）；本地没有时自动拉取，之后沿用
        #[arg(long, value_name = "IMAGE")]
        image: Option<String>,
        /// 使用已有的全局构建实例
        #[arg(long, value_name = "INSTANCE", conflicts_with = "instance_name")]
        instance: Option<String>,
        /// 新建实例时使用的名字
        #[arg(
            long = "instance-name",
            value_name = "NAME",
            conflicts_with = "instance"
        )]
        instance_name: Option<String>,
        /// FrankenPHP 专用的 PHP 安装树路径（需要 embed + ZTS）
        #[arg(long = "php-path", value_name = "PATH", value_parser = path_value, help_heading = "FrankenPHP 专用")]
        php_path: Option<PathBuf>,
    },
    /// 更新：重新从 catalog 解析该产品线的最新补丁并构建
    Update {
        /// 产品@系列，如 php@8.5
        target: Vec<String>,
        #[command(flatten)]
        type_arg: TypeArg,
        #[command(flatten)]
        components: ComponentArgs,
        #[command(flatten)]
        domain: DomainArgs,
        #[command(flatten)]
        strip: StripArgs,
        #[command(flatten)]
        lto: LtoArgs,
        #[command(flatten)]
        download: DownloadArgs,
        /// 本次不备份 PHP 扩展的 ini
        #[arg(long = "no-backup-php-ext-ini")]
        no_backup_php_ext_ini: bool,
        /// Linker：system 或 packages/toolchain.toml 里的名字；本次强制选择，缺工具时报错不回退
        #[arg(long, value_name = "NAME")]
        linker: Option<String>,
        /// 编译器族：gcc / clang；本次强制选择，缺编译器时报错不回退
        #[arg(long = "toolchain", value_name = "FAMILY")]
        toolchain: Option<String>,
        /// 用哪个构建镜像（digest / digest 前缀 / 别名 / 镜像引用）；本地没有时自动拉取，之后沿用
        #[arg(long, value_name = "IMAGE")]
        image: Option<String>,
        /// 使用已有的全局构建实例
        #[arg(long, value_name = "INSTANCE", conflicts_with = "instance_name")]
        instance: Option<String>,
        /// 新建实例时使用的名字
        #[arg(
            long = "instance-name",
            value_name = "NAME",
            conflicts_with = "instance"
        )]
        instance_name: Option<String>,
        /// FrankenPHP 专用的 PHP 安装树路径（需要 embed + ZTS）
        #[arg(long = "php-path", value_name = "PATH", value_parser = path_value, help_heading = "FrankenPHP 专用")]
        php_path: Option<PathBuf>,
    },
    /// 把组件加入方案并立即增量构建
    Add {
        /// 产品@系列，如 php@8.5
        target: String,
        #[command(flatten)]
        type_arg: TypeArg,
        #[command(flatten)]
        runtime_lib: RuntimeLibArgs,
        /// 组件 spec，如 swoole / 'swoole=mode:shared,version:6.2'；和 --runtime-lib 二选一
        #[arg(
            required_unless_present = "runtime_lib",
            conflicts_with = "runtime_lib"
        )]
        component: Option<String>,
        /// 直接绑定依赖库的版本线：NAME=[包@]线，可重复
        #[arg(long = "dep", value_name = "NAME=LINE")]
        dep: Vec<String>,
        #[command(flatten)]
        download: DownloadArgs,
        /// 跳过磁盘一致性检查
        #[arg(long)]
        force: bool,
        /// 本次不备份 PHP 扩展的 ini
        #[arg(long = "no-backup-php-ext-ini")]
        no_backup_php_ext_ini: bool,
        /// 把已有组件和依赖锁到 state 记录的实际补丁
        #[arg(long)]
        lock: bool,
        /// Linker：system 或 packages/toolchain.toml 里的名字；本次强制选择，缺工具时报错不回退
        #[arg(long, value_name = "NAME")]
        linker: Option<String>,
        /// 编译器族：gcc / clang；本次强制选择，缺编译器时报错不回退
        #[arg(long = "toolchain", value_name = "FAMILY")]
        toolchain: Option<String>,
        /// 用哪个构建镜像（digest / digest 前缀 / 别名 / 镜像引用）；本地没有时自动拉取，之后沿用
        #[arg(long, value_name = "IMAGE")]
        image: Option<String>,
        /// 使用已有的全局构建实例
        #[arg(long, value_name = "INSTANCE", conflicts_with = "instance_name")]
        instance: Option<String>,
        /// 新建实例时使用的名字
        #[arg(
            long = "instance-name",
            value_name = "NAME",
            conflicts_with = "instance"
        )]
        instance_name: Option<String>,
    },
    /// 把组件移出方案并删掉它的产物
    Remove {
        /// 产品@系列，如 php@8.5
        target: String,
        #[command(flatten)]
        type_arg: TypeArg,
        #[command(flatten)]
        runtime_lib: RuntimeLibArgs,
        /// 组件名；和 --runtime-lib 二选一
        #[arg(
            required_unless_present = "runtime_lib",
            conflicts_with = "runtime_lib"
        )]
        name: Option<String>,
        #[command(flatten)]
        download: DownloadArgs,
        /// 跳过磁盘一致性检查（缺文件时只更新方案）
        #[arg(long)]
        force: bool,
        /// 本次不备份 PHP 扩展的 ini
        #[arg(long = "no-backup-php-ext-ini")]
        no_backup_php_ext_ini: bool,
        /// 把已有组件和依赖锁到 state 记录的实际补丁
        #[arg(long)]
        lock: bool,
    },
    /// 对照上游选项清单，检查 recipe 是否漏掉或静默忽略了开关
    Audit {
        /// 产品@系列，如 php@8.5
        target: String,
        /// 输出 JSON
        #[arg(long)]
        json: bool,
    },
    /// 维护源码索引：查上游、写回 packages/**/source.toml
    Catalog {
        #[command(subcommand)]
        command: CatalogCmd,
    },
    /// 管理 OCI 构建环境镜像（用户级缓存）
    Buildimages {
        #[command(subcommand)]
        command: BuildimagesCmd,
    },
    /// 内部：在构建实例里执行命令
    #[command(name = "__container-exec", hide = true)]
    ContainerExec {
        /// 构建实例 id
        #[arg(long)]
        instance: String,
        /// 容器内工作目录
        #[arg(long)]
        workdir: PathBuf,
        /// 传给容器进程的环境变量 KEY=VALUE，可重复
        #[arg(long = "env", value_name = "KEY=VALUE")]
        env: Vec<String>,
        /// 要执行的命令
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
}

#[derive(Subcommand, Clone)]
enum BuildimagesCmd {
    /// 拉取并缓存一个 OCI 镜像
    Add {
        /// 镜像引用，如 quay.io/fedora/fedora:43
        reference: String,
        /// 本地别名，之后可以代替 digest
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// 只用本地缓存，不联网
        #[arg(long)]
        offline: bool,
    },
    /// 列出本地缓存的镜像和全局实例
    List,
    /// 给一个产品系列选择构建环境；--host 表示回到宿主构建
    Use {
        /// 产品@系列，如 php@8.5
        target: String,
        /// 镜像 digest / digest 前缀 / 别名 / 引用
        #[arg(long, value_name = "IMAGE")]
        image: Option<String>,
        /// 使用已有的全局构建实例
        #[arg(
            long,
            value_name = "INSTANCE",
            conflicts_with_all = ["image", "host", "instance_name"]
        )]
        instance: Option<String>,
        /// 新建实例时使用的名字；需要和 --image 一起用
        #[arg(long = "instance-name", value_name = "NAME", conflicts_with_all = ["instance", "host"])]
        instance_name: Option<String>,
        /// 回到宿主构建
        #[arg(long, conflicts_with_all = ["image", "instance", "instance_name"])]
        host: bool,
        /// 已安装时也强制切换（下一次 install 会重编）
        #[arg(long)]
        force: bool,
    },
    /// 删除本地镜像缓存；有实例使用该镜像时拒绝
    Rm {
        /// 镜像 digest / digest 前缀 / 别名 / 引用
        image: String,
        /// 即使项目 state 引用也删除（有实例时仍然拒绝）
        #[arg(long)]
        force: bool,
    },
    /// 删除一个构建实例
    RmInstance {
        /// 实例名或旧实例 id
        name: String,
        /// 即使项目 state 引用也删除
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Clone)]
enum CatalogCmd {
    /// 查询上游最新补丁，写进 packages/**/source.toml（写前备份）
    Update {
        /// 只打印计划，不写文件
        #[arg(long)]
        dry_run: bool,
        /// 回填已有条目缺失的 sha256（默认不做，普通使用不用加）
        #[arg(long = "fill-sha256")]
        fill_sha256: bool,
        /// 只更新这些组件；空表示全部（没有 [upstream] 的跳过）
        components: Vec<String>,
    },
}

#[derive(Args, Clone, Default)]
struct ComponentArgs {
    /// 组件选择：名字[=mode:方式][,dep:依赖[feature,...]][,feature:[名字,...]][,version:线]；可重复
    #[arg(long = "component", value_name = "SPEC")]
    component: Vec<String>,
    /// 直接绑定依赖库的版本线：NAME=[包@]线，可重复
    #[arg(long = "dep", value_name = "NAME=LINE")]
    dep: Vec<String>,
    /// 禁用产品的默认组件；逗号分隔、可重复；all 表示清空当前基线
    #[arg(long = "disable-default-component", value_name = "NAME[,NAME...]|all")]
    disable_default_component: Vec<String>,
    /// 产品 feature：名字开启，-名字 关闭；逗号分隔或重复；空值清空显式选择
    #[arg(long = "feature", value_name = "NAME[,-NAME...]")]
    feature: Vec<String>,
    /// 静态构建：能静态构建的依赖用静态库，能 fold 的组件编进产品本体
    #[arg(long = "static")]
    static_: bool,
}

/// 目标类型：产品（默认）或单独装进 opt 的运行时库。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
enum TargetType {
    #[default]
    Product,
    RuntimeLib,
}

/// 库形态：`--lib-variant` / `--deps-variant` 的取值。
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum VariantArg {
    Shared,
    Static,
}

impl VariantArg {
    fn variant(self) -> variant::Variant {
        match self {
            VariantArg::Shared => variant::Variant::Shared,
            VariantArg::Static => variant::Variant::Static,
        }
    }
}

#[derive(Args, Clone, Copy, Default)]
struct LibVariantArgs {
    /// 根库自己的库产物形态（.so / .a）；不管 bin，bin 怎么链接自己的库由上游决定
    #[arg(
        long = "lib-variant",
        value_enum,
        value_name = "VARIANT",
        help_heading = "runtime-lib 专用"
    )]
    lib_variant: Option<VariantArg>,
    /// 根库闭包里依赖的形态；单个依赖例外用 --dep <槽>=variant:
    #[arg(
        long = "deps-variant",
        value_enum,
        value_name = "VARIANT",
        help_heading = "runtime-lib 专用"
    )]
    deps_variant: Option<VariantArg>,
}

impl LibVariantArgs {
    fn is_set(&self) -> bool {
        self.lib_variant.is_some() || self.deps_variant.is_some()
    }
}

#[derive(Args, Clone, Default)]
struct RuntimeLibArgs {
    /// 和产品一起装的运行时库：<包>[@线]，可重复；install / plan / add 加入，remove 移除（只写包名）
    #[arg(long = "runtime-lib", value_name = "PKG[@LINE]")]
    runtime_lib: Vec<String>,
}

#[derive(Args, Clone, Copy, Default)]
struct TypeArg {
    /// 目标类型：product（默认）或 runtime-lib（只把一个依赖库及其闭包装进 opt）
    #[arg(long = "type", value_enum, default_value_t = TargetType::Product, value_name = "TYPE")]
    kind: TargetType,
}

#[derive(Args, Clone, Default)]
struct DomainArgs {
    /// 构建的 SAPI：cli、cli,fpm、cli,fpm=user:www-data,group:www-data、cli,embed（lib/libphp.so）、cli,embed-static（lib/libphp.a，与 embed 互斥）；可重复
    #[arg(long = "sapi", value_name = "SPEC", help_heading = "PHP 专用")]
    sapi: Vec<String>,
    /// 线程模型：nts、zts
    #[arg(
        long = "thread-safety",
        value_name = "VALUE",
        help_heading = "PHP 专用"
    )]
    thread_safety: Option<String>,
    /// 追加给 PHP configure 的参数；每次一个，可重复，如 --configure=--disable-zend-signals
    #[arg(long = "configure", value_name = "ARG", help_heading = "PHP 专用")]
    configure: Vec<String>,
    /// 可选的编译模块：http_ssl,http_v2；可重复
    #[arg(long = "modules", value_name = "SPEC", help_heading = "nginx 专用")]
    modules: Vec<String>,
}

#[derive(Args, Clone, Copy, Default)]
struct StripArgs {
    /// 对 Product 及其组件启用 Strip（持久策略，写入 state）
    #[arg(long, conflicts_with = "no_strip")]
    strip: bool,
    /// 对 Product 及其组件禁用 Strip（持久策略，写入 state）
    #[arg(long, conflicts_with = "strip")]
    no_strip: bool,
    /// 对 Dep 和 phprt 管理的 Tool 启用 Build Environment Strip（持久策略）
    #[arg(long, conflicts_with = "no_strip_build_environment")]
    strip_build_environment: bool,
    /// 对 Dep 和 phprt 管理的 Tool 禁用 Build Environment Strip（持久策略）
    #[arg(long, conflicts_with = "strip_build_environment")]
    no_strip_build_environment: bool,
}

#[derive(Args, Clone, Copy, Default)]
struct LtoArgs {
    /// 对 Product 及其组件 / 扩展启用 LTO（持久策略，写入 state）
    #[arg(long, conflicts_with = "no_lto")]
    lto: bool,
    /// 对 Product 及其组件 / 扩展禁用 LTO（持久策略，写入 state）
    #[arg(long, conflicts_with = "lto")]
    no_lto: bool,
    /// 对 Dep 启用 LTO（持久策略，写入 state）
    #[arg(long, conflicts_with = "no_lto_build_environment")]
    lto_build_environment: bool,
    /// 对 Dep 禁用 LTO（持久策略，写入 state）
    #[arg(long, conflicts_with = "lto_build_environment")]
    no_lto_build_environment: bool,
}

impl LtoArgs {
    fn product_override(&self) -> Option<bool> {
        if self.lto {
            Some(true)
        } else if self.no_lto {
            Some(false)
        } else {
            None
        }
    }

    fn build_environment_override(&self) -> Option<bool> {
        if self.lto_build_environment {
            Some(true)
        } else if self.no_lto_build_environment {
            Some(false)
        } else {
            None
        }
    }
}

impl StripArgs {
    fn product_override(&self) -> Option<bool> {
        if self.strip {
            Some(true)
        } else if self.no_strip {
            Some(false)
        } else {
            None
        }
    }

    fn build_environment_override(&self) -> Option<bool> {
        if self.strip_build_environment {
            Some(true)
        } else if self.no_strip_build_environment {
            Some(false)
        } else {
            None
        }
    }
}

#[derive(Args, Clone)]
struct DownloadArgs {
    /// 只下载源码，不解压、不写状态
    #[arg(long)]
    downloads: bool,
    /// 文件级并发数
    #[arg(long = "download-jobs", default_value_t = 10, value_name = "N")]
    download_jobs: usize,
    /// 同一站点并发数
    #[arg(long = "download-host-jobs", default_value_t = 2, value_name = "N")]
    download_host_jobs: usize,
    /// 单文件分片数
    #[arg(long = "connections", default_value_t = 4, value_name = "N")]
    connections: usize,
    /// 单个请求总超时（秒）
    #[arg(long = "timeout", default_value_t = 900, value_name = "SECONDS")]
    timeout: u64,
    /// 本次下载使用的代理
    #[arg(long, value_name = "URL")]
    proxy: Option<String>,
    /// 只用缓存，不联网
    #[arg(long)]
    offline: bool,
    /// 跳过询问，直接检查上游最新补丁并写回 catalog；失败按错误处理
    #[arg(long, conflicts_with_all = ["no_refresh", "offline"])]
    refresh: bool,
    /// 跳过询问，不检查上游补丁
    #[arg(long = "no-refresh")]
    no_refresh: bool,
    /// 进度显示方式
    #[arg(long, value_enum, default_value_t = Mode::Auto, value_name = "MODE")]
    ui: Mode,
}

fn main() {
    // 以编译器名字被调用（`<build-dir>/ccwrap/` 里的软链接）：当 wrapper，不解析 phprt 命令行。
    if let Some(argv0) = std::env::args_os().next()
        && let Some(name) = ccwrap::wrapper_name(&argv0.to_string_lossy())
    {
        ccwrap::main(name);
    }
    let code = match run() {
        Ok(()) => 0,
        Err(err) => {
            let text = format!("{err:#}");
            // 带稳定句柄的错误已经自带 `error[id]` 前缀，不要再叠一层 `error:`。
            if text.starts_with("error[") {
                eprintln!("{text}");
            } else {
                eprintln!("error: {text}");
            }
            1
        }
    };
    // 错误先打印再收尾：tee 还在，错误信息也进 console.log。
    runlog::finish(code);
    if code != 0 {
        std::process::exit(code);
    }
}

fn run() -> Result<()> {
    let mut cli = Cli::parse();
    // 会产生构建日志的命令不传 --log-batch 也开批次，任务名用命令行本身。
    // 批次目录在 `<build-dir>/logs/` 下，等配置和布局算好后再开。
    let builds = cli.log_batch.is_some()
        || matches!(
            cli.cmd,
            Cmd::Install { .. }
                | Cmd::Build { .. }
                | Cmd::Update { .. }
                | Cmd::Add { .. }
                | Cmd::Remove { .. }
        );
    let (cmd, runtime_libs) = runtime_lib_command(cli.cmd)?;
    cli.cmd = cmd;
    if let Cmd::ContainerExec {
        instance,
        workdir,
        env,
        command,
    } = &cli.cmd
    {
        buildenv::run_container_exec(instance, workdir, env, command)?;
    }
    let config_file = effective_config(&cli);
    let explicit_config = cli
        .config
        .as_deref()
        .is_some_and(|path| !path.as_os_str().is_empty());
    if explicit_config && !config_file.is_file() {
        bail!("配置不存在: {}", config_file.display());
    }
    // 显式 -c 整体替换；默认加载 phprt.toml 并叠加同目录的 phprt.local.toml。
    let config = if explicit_config {
        config::Config::load(&config_file)?
    } else {
        config::Config::load_project(&config_file)?
    };
    match (cli.global, cli.prefix.as_deref()) {
        (true, None) => bail!("--global 需要 --prefix，例如 --prefix /usr/local/php"),
        (false, Some(_)) => bail!("--prefix 只能和 --global 一起用"),
        _ => {}
    }
    if cli.global
        && cli
            .internal_dir
            .as_deref()
            .is_some_and(|path| !path.as_os_str().is_empty())
    {
        bail!("--internal-dir 只用于本地模式；全局模式用 --prefix");
    }
    if let Some(prefix) = &cli.prefix {
        layout::set_global_prefix(prefix.clone());
    }
    if layout::is_global() {
        let build = effective_global_dir(
            cli.build_dir.as_deref(),
            &config.global_build_dir_name()?,
            "~/phprtbuild",
            "global_build_dir",
        )?;
        let backup = effective_global_dir(
            cli.backup_dir.as_deref(),
            &config.global_backup_dir_name()?,
            "~/phprtbackup",
            "global_backup_dir",
        )?;
        layout::set_build_dir_name(&build);
        layout::set_backup_dir_name(&backup);
        let opt = effective_global_dir(
            cli.opt_dir.as_deref(),
            &config.global_opt_dir_name()?,
            "~/phprtopt",
            "global_opt_dir",
        )?;
        layout::set_opt_dir_name(&opt);
        if let Some(dir) = effective_download_dir(
            cli.download_dir.as_deref(),
            config.download_dir_name()?.as_deref(),
            &cli.root,
            true,
        )? {
            layout::set_download_dir(dir);
        }
    } else {
        let internal = effective_dir(
            cli.internal_dir.as_deref(),
            &config.local_internal_dir_name()?,
            layout::DEFAULT_INTERNAL_DIR,
            "local_internal_dir",
        )?;
        let build = effective_dir(
            cli.build_dir.as_deref(),
            &config.local_build_dir_value()?.unwrap_or_default(),
            &layout::local_build_dir_for(&internal),
            "local_build_dir",
        )?;
        layout::set_internal_dir_name(&internal);
        layout::set_build_dir_name(&build);
        let opt = effective_dir(
            cli.opt_dir.as_deref(),
            &config.local_opt_dir_value()?.unwrap_or_default(),
            &layout::local_opt_dir_for(&internal),
            "local_opt_dir",
        )?;
        layout::set_opt_dir_name(&opt);
        if let Some(backup) = effective_dir_opt(
            cli.backup_dir.as_deref(),
            &config.local_backup_dir_name()?,
            "local_backup_dir",
        )? {
            layout::set_backup_dir_name(&backup);
        }
        if let Some(dir) = effective_download_dir(
            cli.download_dir.as_deref(),
            config.download_dir_name()?.as_deref(),
            &cli.root,
            false,
        )? {
            layout::set_download_dir(dir);
        }
    }
    if builds {
        // 和节点构建日志同一个根：`<build-dir>/logs/`，build-dir 由 phprt.toml / --build-dir 决定。
        let log_root = layout::resolve(&cli.root, layout::build_dir_name()).join("logs");
        runlog::start(
            cli.log_batch.as_deref(),
            &std::env::args().collect::<Vec<_>>(),
            log_root,
        )?;
    }
    let exe = std::env::current_exe().ok();
    let resources_root =
        effective_resources_with(cli.resources.as_deref(), &cli.root, &config, exe.as_deref())?;

    if let Cmd::Buildimages { command } = &cli.cmd {
        buildenv::handle_buildimages(&cli, command, &resources_root)?;
        return Ok(());
    }
    let lib_spec = lib_target(&cli.cmd)?;
    if buildenv::maybe_forward(&cli, &resources_root, lib_spec.as_ref())? {
        return Ok(());
    }

    if let Cmd::Available { product, series } = &cli.cmd {
        print_available_bundles(&resources_root, product.as_deref(), series.as_deref())?;
        return Ok(());
    }

    if let Cmd::List {
        target,
        available,
        class,
        version,
        installed,
        pending,
    } = &cli.cmd
    {
        if let Some(target) = target {
            bail!("list 只列出安装实例；查看单个实例请用 phprt show {target}");
        }
        if *available || class.is_some() || version.is_some() {
            bail!(
                "列出仓库可用安装目标请用 phprt available [--product <逻辑产品>] [--series <系列>]"
            );
        }
        if *installed || *pending {
            bail!("--installed / --pending 只用于 phprt show <安装目标>@<系列>");
        }
        print_states(&cli.root)?;
        return Ok(());
    }

    // catalog 命令不带产品目标，不需要求解器。
    if let Cmd::Catalog { command } = &cli.cmd {
        match command {
            CatalogCmd::Update {
                dry_run,
                fill_sha256,
                components,
            } => {
                let resources = package::Resources::discover(&resources_root)?;
                let entries = package::source_file_entries(&resources.packages_root)?;
                let files = entries
                    .into_iter()
                    .map(|(component, path)| phprt_upstream::SourceTarget { component, path })
                    .collect();
                let report = phprt_upstream::run(phprt_upstream::Options {
                    files,
                    cache: layout::downloads_dir(&cli.root),
                    backup_dir: patch_check::backup_dir(&cli.root),
                    // 并发 / 分片 / 超时和 install 的默认值一致（docs/manual/USER.md §8）。
                    download: phprt_download::Options {
                        jobs: 10,
                        host_jobs: 2,
                        connections: 4,
                        timeout: 900,
                        proxy: None,
                        github_proxy: config.github_proxy()?,
                        offline: false,
                        // 和 install 的默认一致：终端里画进度框，非终端逐行输出。
                        ui: Mode::Auto,
                        reuse: Default::default(),
                    },
                    dry_run: *dry_run,
                    fill_sha256: *fill_sha256,
                    components: components.clone(),
                    lines: Vec::new(),
                    validate: Box::new(package::validate_source_file),
                })?;
                print!("{}", report.text());
                if report.partial_failure {
                    runlog::finish(3);
                    std::process::exit(3);
                }
            }
        }
        return Ok(());
    }

    if lib_spec.is_none()
        && let Cmd::Plan { lib_variant, .. } | Cmd::Install { lib_variant, .. } = &cli.cmd
        && lib_variant.is_set()
    {
        bail!(
            "--lib-variant / --deps-variant 只用于 --type=runtime-lib；产品的静态构建用 --static"
        );
    }
    let mut allow_online = true;
    loop {
        let outcome = match &lib_spec {
            Some(spec) => run_lib(&cli, &config, &resources_root, spec, allow_online)?,
            None => run_body(&cli, &config, &resources_root, &runtime_libs, allow_online)?,
        };
        match outcome {
            RunOutcome::Done => return Ok(()),
            RunOutcome::Retry => allow_online = false,
            RunOutcome::RedeclareCompiler(family) => {
                if DECLARED_COMPILER.get().is_some() {
                    bail!("编译器族声明重算后仍不一致（{family}）");
                }
                let _ = DECLARED_COMPILER.set(family);
            }
        }
    }
}

enum RunOutcome {
    Done,
    Retry,
    /// Bundle 回退选中了与 recipe 声明时不同的编译器族：按实际族重新求值一次。
    RedeclareCompiler(String),
}

/// 重新求值时 `ctx["compiler"]` 使用的编译器族（只设置一次）。
static DECLARED_COMPILER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

struct PackageRepository {
    resources: package::Resources,
    packages: package::PackageIndex,
    declarations: recipe::DeclarationCache,
    product_package_id: String,
}

struct PackageBaseResolution {
    bindings: bind::Bindings,
    dep_sources: BTreeMap<String, recipe::DepSource>,
}

/// 选中组件里属于当前产品的外部组件名；它们和依赖槽一起参与 scoped 选线。
fn selected_external_components(
    packages: &package::PackageIndex,
    product_name: &str,
    selected: &[String],
) -> BTreeSet<String> {
    selected
        .iter()
        .filter(|name| {
            packages.packages.iter().any(|package| {
                package.kind == Kind::Component
                    && package.product.as_deref() == Some(product_name)
                    && &package.name == *name
            })
        })
        .cloned()
        .collect()
}

fn package_base_needs(
    targets: &BTreeMap<String, Target>,
) -> Result<BTreeMap<String, Vec<dep_source::NeedEdge>>> {
    let mut edges: BTreeMap<String, Vec<dep_source::NeedEdge>> = BTreeMap::new();
    for target in targets.values() {
        if target.kind == Kind::Tool {
            continue;
        }
        let needs = match &target.definition {
            Some(def) => def.needs.as_slice(),
            None => target.needs.as_slice(),
        };
        for need in needs {
            let edge = dep_source::need_edge(&target.id(), "base", need)?;
            edges.entry(edge.slot.clone()).or_default().push(edge);
        }
        for need in target.runtime_lib_needs() {
            let edge = dep_source::need_edge(&target.id(), "--runtime-lib", &need)?;
            edges.entry(edge.slot.clone()).or_default().push(edge);
        }
    }
    Ok(edges)
}

fn resolve_edges_sources(
    edges: &BTreeMap<String, Vec<dep_source::NeedEdge>>,
    dep_sources: &mut BTreeMap<String, recipe::DepSource>,
) -> Result<()> {
    for (slot, slot_edges) in edges {
        let explicit = dep_sources.get(slot).copied();
        let source = dep_source::resolve_slot_source(slot, slot_edges, explicit)?;
        dep_sources.insert(slot.clone(), source);
    }
    Ok(())
}

fn managed_slots_from_edges(
    edges: &BTreeMap<String, Vec<dep_source::NeedEdge>>,
    dep_sources: &BTreeMap<String, recipe::DepSource>,
) -> BTreeSet<String> {
    edges
        .keys()
        .filter(|slot| {
            dep_sources
                .get(*slot)
                .copied()
                .unwrap_or(recipe::DepSource::Managed)
                == recipe::DepSource::Managed
        })
        .cloned()
        .collect()
}

fn prune_bound_package_deps(
    known: &mut BTreeMap<String, Target>,
    bindings: &bind::Bindings,
) -> bool {
    let before = known.len();
    known.retain(|_, target| {
        if target.kind != Kind::Dep {
            return true;
        }
        let slot = &target.name;
        let Some(bound) = bindings.lines.get(slot) else {
            return false;
        };
        if bound.package != target.package
            || bound.line != target.line
            || bound.virtual_line != target.slot_line
        {
            return false;
        }
        bindings
            .artifacts
            .get(slot)
            .is_none_or(|artifact| artifact.version == target.version)
    });
    before != known.len()
}

fn load_bound_package_deps(
    repo: &PackageRepository,
    catalog: &Catalog,
    bindings: &bind::Bindings,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
    known: &mut BTreeMap<String, Target>,
) -> Result<bool> {
    let mut changed = prune_bound_package_deps(known, bindings);
    for (slot, bound) in &bindings.lines {
        let Some(package) = repo
            .packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == bound.package)
        else {
            continue;
        };
        let Some(artifact) = bindings.artifacts.get(slot) else {
            continue;
        };
        let id = format!("dep:{slot}");
        let same = known.get(&id).is_some_and(|target| {
            target.package == bound.package
                && target.line == bound.line
                && target.slot_line == bound.virtual_line
                && target.version == artifact.version
        });
        if same {
            continue;
        }
        let target = recipe::load_package_dep_target(
            &repo.resources.packages_root,
            &repo.packages,
            catalog,
            &repo.declarations,
            package,
            slot,
            &bound.line,
            &bound.virtual_line,
            artifact,
            metas,
            platform,
        )?;
        known.insert(id, target);
        changed = true;
    }
    Ok(changed)
}

/// Package 路径阶段一：只从 BuildDefinition 顶层 `needs` 解析基础依赖闭包。
#[allow(clippy::too_many_arguments)]
fn resolve_package_base(
    repo: &PackageRepository,
    catalog: &Catalog,
    bundle: &Bundle,
    metas: &[RecipeMeta],
    product_name: &str,
    series: &str,
    product_version: &str,
    selected: &[String],
    prelim_component_lines: &BTreeMap<String, bind::SlotChoice>,
    prelim_dep_lines: &BTreeMap<String, bind::SlotChoice>,
    component_version_pins: &BTreeMap<String, String>,
    version_pins: &BTreeMap<String, String>,
    platform: &PlatformContext,
    mut dep_sources: BTreeMap<String, recipe::DepSource>,
) -> Result<PackageBaseResolution> {
    let active_components = selected_external_components(&repo.packages, product_name, selected);
    let pins = lock::EffectivePins {
        lines: prelim_dep_lines.clone(),
        component_lines: prelim_component_lines.clone(),
        versions: version_pins.clone(),
        component_versions: component_version_pins.clone(),
    };
    let empty_slots = BTreeSet::new();
    let component_bindings = if active_components.is_empty() {
        bind::Bindings::default()
    } else {
        bind::resolve_scoped_for_package(
            catalog,
            bundle,
            metas,
            product_name,
            series,
            selected,
            &pins,
            platform,
            &dep_sources,
            &active_components,
            &empty_slots,
            &repo.product_package_id,
        )?
    };
    let (product_target, _record) = recipe::load_package_product_target(
        &repo.resources.packages_root,
        &repo.packages,
        catalog,
        &repo.declarations,
        &repo.product_package_id,
        product_name,
        series,
        product_version,
        metas,
        platform,
    )?;
    let mut known: BTreeMap<String, Target> = BTreeMap::new();
    known.insert(product_target.id(), product_target.clone());
    for name in selected {
        if let Some(target) = recipe::load_package_component_target(
            &repo.resources.packages_root,
            &repo.packages,
            catalog,
            &repo.declarations,
            &product_target,
            &repo.product_package_id,
            product_name,
            series,
            product_version,
            name,
            &component_bindings,
            metas,
            platform,
        )? {
            known.insert(target.id(), target);
        }
    }

    let mut bindings;
    let mut previous_key: Option<String> = None;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    const MAX_ROUNDS: usize = 32;
    for _ in 0..MAX_ROUNDS {
        let edges = package_base_needs(&known)?;
        resolve_edges_sources(&edges, &mut dep_sources)?;
        let active_slots = managed_slots_from_edges(&edges, &dep_sources);
        bindings = bind::resolve_scoped_for_package(
            catalog,
            bundle,
            metas,
            product_name,
            series,
            selected,
            &pins,
            platform,
            &dep_sources,
            &active_components,
            &active_slots,
            &repo.product_package_id,
        )?;
        load_bound_package_deps(repo, catalog, &bindings, metas, platform, &mut known)?;
        let summary = format!(
            "bindings={:?};sources={:?};targets={:?}",
            solve_bindings_summary(&bindings),
            dep_sources
                .iter()
                .map(|(slot, source)| (slot.clone(), source.as_str().to_owned()))
                .collect::<Vec<_>>(),
            solve_targets_summary(&known),
        );
        if previous_key.as_deref() == Some(summary.as_str()) {
            return Ok(PackageBaseResolution {
                bindings,
                dep_sources,
            });
        }
        if !seen.insert(summary.clone()) {
            bail!(
                "基础依赖求解出现循环：bindings / targets 状态重复且未收敛（{} 个槽、{} 个目标）",
                bindings.lines.len(),
                known.len()
            );
        }
        previous_key = Some(summary);
    }
    bail!("基础依赖求解超过 {MAX_ROUNDS} 轮仍未收敛")
}

struct SolveLookup<'a> {
    product: &'a Target,
    platform: &'a PlatformContext,
    host: &'a crate::host_commands::Env,
    known: &'a BTreeMap<String, Target>,
    dep_sources: &'a BTreeMap<String, recipe::DepSource>,
}

impl recipe::FeatureLookup for SolveLookup<'_> {
    fn lookup_product(&self) -> Result<&Target> {
        Ok(self.product)
    }

    fn lookup_platform(&self) -> &PlatformContext {
        self.platform
    }

    fn lookup_host(&self) -> &crate::host_commands::Env {
        self.host
    }

    fn lookup_dep_source(&self, slot: &str) -> recipe::DepSource {
        self.dep_sources
            .get(slot)
            .copied()
            .unwrap_or(recipe::DepSource::Managed)
    }

    fn lookup_dep(&self, slot: &str) -> Option<&Target> {
        self.known.get(&format!("dep:{slot}"))
    }
}

type SolveClosure = (
    BTreeMap<String, Vec<dep_source::NeedEdge>>,
    BTreeMap<String, Vec<String>>,
);

fn collect_solve_edges(
    known: &BTreeMap<String, Target>,
    selected_features: &BTreeMap<String, Vec<String>>,
    dep_feature_raw: &BTreeMap<String, Vec<String>>,
    defaults: &BTreeMap<String, BTreeMap<String, bind::DepFeatureDefault>>,
    lookup: &impl recipe::FeatureLookup,
) -> Result<SolveClosure> {
    let mut edges: BTreeMap<String, Vec<dep_source::NeedEdge>> = BTreeMap::new();
    let mut active_by_target: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for target in known.values() {
        if target.kind == Kind::Tool {
            active_by_target.insert(target.id(), Vec::new());
            continue;
        }
        let base: &[recipe::Need] = match &target.definition {
            Some(def) => &def.needs,
            None => &target.needs,
        };
        for need in base {
            let edge = dep_source::need_edge(&target.id(), "base", need)?;
            edges.entry(edge.slot.clone()).or_default().push(edge);
        }
        for need in target.runtime_lib_needs() {
            let edge = dep_source::need_edge(&target.id(), "--runtime-lib", &need)?;
            edges.entry(edge.slot.clone()).or_default().push(edge);
        }
        let mut active: Vec<String> = match target.kind {
            Kind::Product | Kind::Component => selected_features
                .get(&target.id())
                .cloned()
                .unwrap_or_default(),
            Kind::Dep => {
                let raw = dep_feature_raw
                    .get(&target.name)
                    .cloned()
                    .unwrap_or_default();
                crate::plan::eval_dep_features(lookup, target, &raw, defaults)?
            }
            Kind::Tool => Vec::new(),
        };
        active.sort();
        active.dedup();
        active_by_target.insert(target.id(), active.clone());
        for name in active {
            if let Some(feature) = target.features.get(&name) {
                for need in &feature.needs {
                    let edge =
                        dep_source::need_edge(&target.id(), &format!("feature.{name}"), need)?;
                    edges.entry(edge.slot.clone()).or_default().push(edge);
                }
            }
        }
    }
    for list in edges.values_mut() {
        list.sort_by(|a, b| {
            (
                &a.consumer,
                &a.owner,
                a.sources.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
            )
                .cmp(&(
                    &b.consumer,
                    &b.owner,
                    b.sources.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                ))
        });
    }
    Ok((edges, active_by_target))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SolveSnapshot {
    bindings: Vec<(String, String, String, String)>,
    dep_sources: Vec<(String, String)>,
    targets: Vec<(String, String, String, String, String, String)>,
    active_features: Vec<(String, Vec<String>)>,
    edges: Vec<(String, Vec<String>)>,
    options: Vec<String>,
}

fn solve_bindings_summary(bindings: &bind::Bindings) -> Vec<(String, String, String, String)> {
    let mut out: Vec<(String, String, String, String)> = bindings
        .lines
        .iter()
        .map(|(slot, bound)| {
            (
                format!("dep:{slot}"),
                bound.package.clone(),
                bound.line.clone(),
                bound.virtual_line.clone(),
            )
        })
        .collect();
    out.extend(bindings.component_lines.iter().map(|(name, bound)| {
        (
            format!("component:{name}"),
            bound.package.clone(),
            bound.line.clone(),
            bound.virtual_line.clone(),
        )
    }));
    out
}

fn solve_targets_summary(
    known: &BTreeMap<String, Target>,
) -> Vec<(String, String, String, String, String, String)> {
    known
        .values()
        .map(|target| {
            (
                target.id(),
                target.kind.as_str().to_owned(),
                target.package.clone(),
                target.line.clone(),
                target.slot_line.clone(),
                target.version.clone(),
            )
        })
        .collect()
}

fn matched_options_summary(
    bundle: &Bundle,
    bindings: &bind::Bindings,
    known: &BTreeMap<String, Target>,
) -> Vec<String> {
    let series = known
        .values()
        .find(|target| target.kind == Kind::Product)
        .map(|target| target.series.clone())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (key, options) in &bundle.dep_options {
        let Some(bound) = bindings.lines.get(&key.slot) else {
            continue;
        };
        if bound.package != key.package || bound.line != key.line {
            continue;
        }
        out.push(format!(
            "dep:{} {}@{} variant={:?} features={:?}",
            key.slot, key.package, key.line, options.variant, options.features
        ));
    }
    for (key, options) in &bundle.component_options {
        let Some(component) = known.get(&format!("component:{}", key.component)) else {
            continue;
        };
        if bundle::component_scope(component, &series) != key.scope {
            continue;
        }
        out.push(format!(
            "component:{} scope={} mode={:?} features={:?} deps={:?}",
            key.component, key.scope, options.mode, options.features, options.deps
        ));
    }
    out.sort();
    out
}

impl SolveSnapshot {
    #[allow(clippy::too_many_arguments)]
    fn build(
        bindings: &bind::Bindings,
        dep_sources: &BTreeMap<String, recipe::DepSource>,
        known: &BTreeMap<String, Target>,
        active_features: &BTreeMap<String, Vec<String>>,
        edges: &BTreeMap<String, Vec<dep_source::NeedEdge>>,
        bundle: &Bundle,
    ) -> Self {
        Self {
            bindings: solve_bindings_summary(bindings),
            dep_sources: dep_sources
                .iter()
                .map(|(slot, source)| (slot.clone(), source.as_str().to_owned()))
                .collect(),
            targets: solve_targets_summary(known),
            active_features: active_features
                .iter()
                .map(|(id, features)| (id.clone(), features.clone()))
                .collect(),
            edges: edges
                .iter()
                .map(|(slot, list)| {
                    (
                        slot.clone(),
                        list.iter()
                            .map(|edge| {
                                format!(
                                    "{}|{}|{}",
                                    edge.consumer,
                                    edge.owner,
                                    edge.sources
                                        .iter()
                                        .map(|source| source.as_str())
                                        .collect::<Vec<_>>()
                                        .join(",")
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
            options: matched_options_summary(bundle, bindings, known),
        }
    }

    fn key(&self) -> String {
        format!("{self:?}")
    }
}

fn solve_cycle_message(
    snapshot: &SolveSnapshot,
    edges: &BTreeMap<String, Vec<dep_source::NeedEdge>>,
    bindings: &bind::Bindings,
    active_features: &BTreeMap<String, Vec<String>>,
    defaults: &BTreeMap<String, BTreeMap<String, bind::DepFeatureDefault>>,
) -> String {
    let mut triggers = Vec::new();
    for (slot, list) in edges {
        let Some(bound) = bindings.lines.get(slot) else {
            continue;
        };
        let Some(edge) = list.first() else {
            continue;
        };
        let features = defaults
            .get(slot)
            .map(|set| set.keys().cloned().collect::<Vec<_>>().join(","))
            .unwrap_or_default();
        let active = active_features
            .get(&format!("dep:{slot}"))
            .cloned()
            .unwrap_or_default()
            .join(",");
        triggers.push(format!(
            "{} 的 {} needs dep:{} -> dep:{} 绑定 {}@{} -> 匹配 dep_options features=[{}] -> 激活 feature [{}]",
            edge.consumer, edge.owner, slot, slot, bound.package, bound.line, features, active
        ));
    }
    let detail = if triggers.is_empty() {
        "无依赖边变化".to_owned()
    } else {
        triggers.join("\n    ")
    };
    format!(
        "多阶段求解出现循环：状态重复且未收敛（状态 {} 个槽/{} 个目标/{} 项 Options）\n  触发链：\n    {}",
        snapshot.bindings.len(),
        snapshot.targets.len(),
        snapshot.options.len(),
        detail
    )
}

/// Package 路径 Feature 展开：迭代到 bindings / effective_options / targets / closure 收敛。
#[allow(clippy::too_many_arguments)]
fn expand_package_feature_needs(
    repo: &PackageRepository,
    catalog: &Catalog,
    bundle: &Bundle,
    metas: &[RecipeMeta],
    product_name: &str,
    series: &str,
    selected: &[String],
    prelim_component_lines: &BTreeMap<String, bind::SlotChoice>,
    prelim_dep_lines: &BTreeMap<String, bind::SlotChoice>,
    component_version_pins: &BTreeMap<String, String>,
    version_pins: &BTreeMap<String, String>,
    platform: &PlatformContext,
    host: &crate::host_commands::Env,
    known: &mut BTreeMap<String, Target>,
    selected_features: &BTreeMap<String, Vec<String>>,
    dep_feature_raw: &BTreeMap<String, Vec<String>>,
    initial_bindings: &bind::Bindings,
    mut dep_sources: BTreeMap<String, recipe::DepSource>,
) -> Result<(bind::Bindings, BTreeMap<String, recipe::DepSource>)> {
    let active_components = selected_external_components(&repo.packages, product_name, selected);
    let pins = lock::EffectivePins {
        lines: prelim_dep_lines.clone(),
        component_lines: prelim_component_lines.clone(),
        versions: version_pins.clone(),
        component_versions: component_version_pins.clone(),
    };
    let mut bindings = initial_bindings.clone();
    let mut history: Vec<SolveSnapshot> = Vec::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut previous_key: Option<String> = None;
    const MAX_ROUNDS: usize = 32;
    for _round in 0..MAX_ROUNDS {
        let defaults = bind::resolve_dep_feature_defaults(bundle, &bindings);
        let (edges, _active_before) = {
            let product_target = known
                .values()
                .find(|target| target.kind == Kind::Product)
                .ok_or_else(|| anyhow!("求解前缺少产品目标"))?;
            let lookup = SolveLookup {
                product: product_target,
                platform,
                host,
                known,
                dep_sources: &dep_sources,
            };
            collect_solve_edges(
                known,
                selected_features,
                dep_feature_raw,
                &defaults,
                &lookup,
            )?
        };
        resolve_edges_sources(&edges, &mut dep_sources)?;
        let active_slots = managed_slots_from_edges(&edges, &dep_sources);
        let new_bindings = bind::resolve_scoped_for_package(
            catalog,
            bundle,
            metas,
            product_name,
            series,
            selected,
            &pins,
            platform,
            &dep_sources,
            &active_components,
            &active_slots,
            &repo.product_package_id,
        )?;
        let _ = load_bound_package_deps(repo, catalog, &new_bindings, metas, platform, known)?;
        let next_defaults = bind::resolve_dep_feature_defaults(bundle, &new_bindings);
        let (next_edges, next_active_features) = {
            let product_target = known
                .values()
                .find(|target| target.kind == Kind::Product)
                .ok_or_else(|| anyhow!("求解前缺少产品目标"))?;
            let lookup = SolveLookup {
                product: product_target,
                platform,
                host,
                known,
                dep_sources: &dep_sources,
            };
            collect_solve_edges(
                known,
                selected_features,
                dep_feature_raw,
                &next_defaults,
                &lookup,
            )?
        };
        let snapshot = SolveSnapshot::build(
            &new_bindings,
            &dep_sources,
            known,
            &next_active_features,
            &next_edges,
            bundle,
        );
        let key = snapshot.key();
        bindings = new_bindings;
        if previous_key.as_deref() == Some(key.as_str()) {
            return Ok((bindings, dep_sources));
        }
        if seen.contains_key(&key) {
            bail!(
                "{}",
                solve_cycle_message(
                    &snapshot,
                    &next_edges,
                    &bindings,
                    &next_active_features,
                    &next_defaults,
                )
            );
        }
        seen.insert(key.clone(), history.len());
        history.push(snapshot);
        previous_key = Some(key);
    }
    bail!(
        "多阶段求解超过 {MAX_ROUNDS} 轮仍未收敛；最后状态：{} 个槽、{} 个目标",
        bindings.lines.len(),
        known.len()
    )
}

#[allow(clippy::too_many_arguments)]
fn load_targets_for(
    repo: &PackageRepository,
    catalog: &Catalog,
    product_name: &str,
    series: &str,
    product_version: &str,
    metas: &[RecipeMeta],
    bindings: &bind::Bindings,
    features: &[String],
    explicit_features: &[String],
    ctx: &serde_json::Value,
    component_lines: &BTreeMap<String, String>,
    platform: &PlatformContext,
) -> Result<Registry> {
    recipe::load_package_targets(
        &repo.resources.packages_root,
        &repo.packages,
        catalog,
        &repo.declarations,
        &repo.product_package_id,
        product_name,
        series,
        product_version,
        metas,
        bindings,
        features,
        explicit_features,
        ctx,
        component_lines,
        platform,
    )
}

fn run_body(
    cli: &Cli,
    config: &config::Config,
    resources_root: &Path,
    runtime_libs: &RuntimeLibChange,
    allow_online: bool,
) -> Result<RunOutcome> {
    // 最终执行环境的唯一平台上下文：Bundle 平台条件、Recipe 平台能力、
    // 默认组件初始化都用这一份（原生读宿主发行版，OCI 容器内读容器发行版）。
    let platform = PlatformContext::current()?;
    let parallel = effective_parallel(cli.parallel, config)?;
    let nodes = effective_nodes(cli.nodes, config)?;
    // 构建子进程要注入的 GOPROXY；disable 时为 None。
    let goproxy = config.goproxy()?;
    // 构建实例自动装包用的包源镜像；只在容器内装包前生效。
    package_mirror::set(config.package_mirror()?);
    // Go 的来源和三个缓存目录；两个开关互相独立。
    let goruntime = config.goruntime()?;
    let gocache = config.gocache()?;
    let dependency_layout = config.dependency_layout()?;
    // shared-opt 的 rpath 烧的是 opt 绝对路径：全局安装树不能依赖某个项目的相对 opt。
    if dependency_layout == config::DependencyLayout::SharedOpt && layout::is_global() {
        let opt = layout::opt_dir(&cli.root);
        if !opt.is_absolute() {
            bail!(
                "dependency_layout = shared-opt 时 --global 要求 opt 目录是绝对路径，\
                 实际解析为 {}",
                opt.display()
            );
        }
    }
    // 只有 install 判定“已装/中断/该升级”，update 的语义就是跟到最新补丁。
    let install_cmd = matches!(&cli.cmd, Cmd::Install { .. });
    let reinstall = matches!(
        &cli.cmd,
        Cmd::Install {
            reinstall: true,
            ..
        }
    );
    let reset = matches!(&cli.cmd, Cmd::Install { reset: true, .. });
    // --reinstall / --reset 都要求覆盖已装树；--force 只在 add / remove / buildimages 里用。
    let force = reinstall || reset;
    let backup = !match &cli.cmd {
        Cmd::Install {
            no_backup_php_ext_ini,
            ..
        }
        | Cmd::Update {
            no_backup_php_ext_ini,
            ..
        }
        | Cmd::Add {
            no_backup_php_ext_ini,
            ..
        }
        | Cmd::Remove {
            no_backup_php_ext_ini,
            ..
        } => *no_backup_php_ext_ini,
        _ => false,
    };

    let mut scheme_list: Option<String> = None;
    // 命令行显式给了 Linker 就是 Requirement；没有时按 bundle 偏好走。
    let cli_linker = match &cli.cmd {
        Cmd::Plan { linker, .. }
        | Cmd::Install { linker, .. }
        | Cmd::Update { linker, .. }
        | Cmd::Add { linker, .. } => linker.clone(),
        _ => None,
    };
    let cli_toolchain = match &cli.cmd {
        Cmd::Plan { toolchain, .. }
        | Cmd::Install { toolchain, .. }
        | Cmd::Update { toolchain, .. }
        | Cmd::Add { toolchain, .. } => toolchain.clone(),
        _ => None,
    };
    let (target_spec, components, domain_args, download, goal, json) = match &cli.cmd {
        Cmd::Show { target, .. } => (
            target.clone(),
            ComponentArgs::default(),
            DomainArgs::default(),
            None,
            None,
            false,
        ),
        Cmd::Graph { target } => (
            target.clone(),
            ComponentArgs::default(),
            DomainArgs::default(),
            None,
            None,
            false,
        ),
        Cmd::Build { target, .. } => (
            target.clone(),
            ComponentArgs::default(),
            DomainArgs::default(),
            None,
            None,
            false,
        ),
        Cmd::Scheme { target, .. } => (
            target.clone(),
            ComponentArgs::default(),
            DomainArgs::default(),
            None,
            None,
            false,
        ),
        Cmd::Plan {
            target,
            goal,
            json,
            components,
            domain,
            ..
        } => (
            target.clone(),
            components.clone(),
            domain.clone(),
            None,
            goal.clone(),
            *json,
        ),
        Cmd::Install {
            target,
            components,
            domain,
            download,
            ..
        } => {
            let (one, list) = install_target(target)?;
            if list.is_some()
                && (!components.component.is_empty()
                    || !components.disable_default_component.is_empty())
            {
                bail!("方案列表不能和 --component / --disable-default-component 一起用");
            }
            scheme_list = list;
            (
                one,
                components.clone(),
                domain.clone(),
                Some(download.clone()),
                None,
                false,
            )
        }
        Cmd::Update {
            target,
            components,
            domain,
            download,
            ..
        } => (
            single_target(target, "install")?,
            components.clone(),
            domain.clone(),
            Some(download.clone()),
            None,
            false,
        ),
        Cmd::Add {
            target,
            component,
            dep,
            download,
            ..
        } => (
            target.clone(),
            ComponentArgs {
                component: component.iter().cloned().collect(),
                dep: dep.clone(),
                ..ComponentArgs::default()
            },
            DomainArgs::default(),
            Some(download.clone()),
            None,
            false,
        ),
        Cmd::Remove {
            target, download, ..
        } => (
            target.clone(),
            ComponentArgs::default(),
            DomainArgs::default(),
            Some(download.clone()),
            None,
            false,
        ),
        Cmd::Audit { target, json } => (
            target.clone(),
            ComponentArgs::default(),
            DomainArgs::default(),
            None,
            None,
            *json,
        ),
        Cmd::Catalog { .. } => (
            String::new(),
            ComponentArgs::default(),
            DomainArgs::default(),
            None,
            None,
            false,
        ),
        Cmd::List { .. }
        | Cmd::Available { .. }
        | Cmd::Buildimages { .. }
        | Cmd::ContainerExec { .. } => {
            unreachable!("无目标命令在 run_body 之前处理")
        }
    };
    let cli_sapi = if domain_args.sapi.is_empty() {
        None
    } else {
        Some(sections::parse_cli(&domain_args.sapi)?)
    };
    let cli_modules = if domain_args.modules.is_empty() {
        None
    } else {
        Some(sections::parse_cli(&domain_args.modules)?)
    };
    let cli_configure = if domain_args.configure.is_empty() {
        None
    } else {
        Some(domain_args.configure.as_slice())
    };
    let (requested_target, requested) = split_target(&target_spec)?;

    // 所有产品都由 packages/ + bundles/ 的 Package 布局提供。
    let resources = package::Resources::discover(resources_root)?;
    let (packages, sources) = resources.load()?;
    let catalog = sources.to_catalog();
    let declarations = recipe::DeclarationCache::default();
    let metas = recipe::load_package_metas(
        &resources.packages_root,
        &packages,
        &catalog,
        &declarations,
        &platform,
    )?;
    let bundle_index = bundle::ProductBundleIndex::load(&resources.root, &packages)?;
    let bundle_entry = bundle::resolve_bundle_request(
        &bundle_index,
        &packages,
        &catalog,
        &metas,
        &requested_target,
        &requested,
    )?;
    let identity = bundle::InstallTarget::from_entry(bundle_entry);
    identity.validate()?;
    let product_name = identity.product.clone();
    let target_name = identity.target.clone();
    let series = identity.series.clone();
    // 会修改产品树或产品状态的命令先拿 product 锁，覆盖现场判定、备份、安装和 state 保存。
    // `--downloads` 只取源码，不碰产品现场，不拿 product 锁。
    let modifies_product = match &cli.cmd {
        Cmd::Install { .. } | Cmd::Update { .. } => {
            !download.as_ref().is_some_and(|download| download.downloads)
        }
        Cmd::Add { .. } | Cmd::Remove { .. } => true,
        _ => false,
    };
    let _product_lock = if modifies_product {
        Some(filelock::lock(&layout::product_lock_path(
            &cli.root,
            &target_name,
            &series,
        ))?)
    } else {
        None
    };
    let state_file = state::state_path(&cli.root, &target_name, &series);
    let mut project = ProjectState::load(&state_file)?;
    project.check(&identity)?;
    if project.active
        && !project.installed_version.is_empty()
        && let marker::Site::Complete(tree) =
            marker::site(&cli.root, &target_name, &project.installed_version)
    {
        tree.check_identity(&identity)?;
    }
    // Platform Bundle：CLI > state 记录 > default = true；已安装实例切换需要显式重建。
    let platform_index = bundle::PlatformBundleIndex::load(&resources.root)?;
    let cli_platform = cli
        .platform_bundle
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let selected_platform = match cli_platform.as_deref() {
        Some(name) => platform_index.resolve(Some(name))?,
        None if !project.platform_bundle.is_empty() => {
            platform_index.resolve(Some(&project.platform_bundle))?
        }
        None => platform_index.resolve(None)?,
    };
    let recorded_platform = if !project.platform_bundle.is_empty() {
        Some(project.platform_bundle.clone())
    } else if project.active || !project.installed_version.is_empty() {
        Some(platform_index.resolve(None)?.name.clone())
    } else {
        None
    };
    if let Some(previous) = recorded_platform.as_deref()
        && previous != selected_platform.name
    {
        let preview = matches!(&cli.cmd, Cmd::Plan { .. } | Cmd::Graph { .. });
        let rebuilding = matches!(
            &cli.cmd,
            Cmd::Install {
                reinstall: true,
                ..
            } | Cmd::Install { reset: true, .. }
        );
        if !preview && !rebuilding {
            bail!(
                "{target_name}@{series} 当前使用 Platform Bundle {previous}；\
                 切换为 {} 需要 --reinstall 或 --reset：\n  \
                 phprt install {target_name}@{series} --reset --platform-bundle {}\n  \
                 或 phprt install {target_name}@{series} --reinstall --platform-bundle {}",
                selected_platform.name,
                selected_platform.name,
                selected_platform.name
            );
        }
    }
    project.platform_bundle = selected_platform.name.clone();

    let layers = BundleLayers::load_package_selected(
        bundle_entry,
        selected_platform,
        &packages,
        &metas,
        &platform,
    )?;
    let product_package_id = layers.product_package_id.clone().ok_or_else(|| {
        anyhow!(
            "{} 的 Product Bundle 没有关联 Product Package",
            identity.label()
        )
    })?;
    let mut repo = PackageRepository {
        resources,
        packages,
        declarations,
        product_package_id,
    };
    // 能力表每次都加载并校验，即使这次选 system：文件坏了是仓库资源的 bug。
    let linker_table = linker::Table::load(
        &repo.resources.packages_root.join("toolchain.toml"),
        &repo.resources.packages_root.join("buildflow.toml"),
    )?;
    let lto_table = lto::Table::load(&repo.resources.packages_root.join("toolchain.toml"))?;
    let ccwrap_flows =
        ccwrap::FlowRules::load(&repo.resources.packages_root.join("buildflow.toml"))?;
    let jobserver_rules =
        jobserver::Rules::load(&repo.resources.packages_root.join("buildflow.toml"))?;
    let compiler_table =
        compiler::Table::load(&repo.resources.packages_root.join("toolchain.toml"))?;
    let install_tools_table =
        install_tools::Table::load(&repo.resources.packages_root.join(install_tools::FILE_NAME))?;
    let install_tools = install_tools_table.tools;
    let explicit_patch = requested != series;
    let selected_package_id = Some(repo.product_package_id.as_str());
    let product_meta = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product_name
                && meta.series.as_deref() == Some(series.as_str())
                && selected_package_id.is_none_or(|id| meta.package_id == id)
        })
        .ok_or_else(|| {
            anyhow!(
                "没有 {product_name}@{series} 的 recipe（可用：{}）",
                available_products(&metas, &product_name)
            )
        })?;
    // 产品 recipe 的 PLATFORM 加载后立即检查；组件 / 依赖留到最终依赖图。
    recipe::check_recipe_platform(product_meta, &platform)?;
    // 按当前默认配置重来：丢掉已装记录的组件、版本选择和段配置，保留产品补丁、
    // 产品输入、构建环境和 Platform Bundle 选择。之后会和首次安装一样从 bundle
    // 默认组件开始求解。
    if reset {
        project.reset_to_defaults();
    }

    let update_cmd = matches!(&cli.cmd, Cmd::Update { .. });
    let lock = lock_requested(&cli.cmd);
    if lock && scheme_list.is_some() {
        bail!(
            "--lock 不能和完整方案列表一起用；两个来源同时决定版本会互相覆盖。\n  \
             换机器复现请用 phprt scheme {target_name}@{series} --lock"
        );
    }
    if lock && project.installed_version.is_empty() {
        bail!(
            "当前没有安装完成的产品，--lock 没有可锁定的版本；\n  \
             先 phprt install {target_name}@{series}，\
             或用 phprt scheme {target_name}@{series} --lock 导出源项目的精确方案"
        );
    }
    // 默认沿用 state 记录的产品补丁；只有 update 或显式写补丁才跟 catalog 前进。
    let version = select_product_patch(
        &metas,
        &catalog,
        &product_name,
        &series,
        &requested,
        explicit_patch,
        &project.installed_version,
        update_cmd,
    )?;

    let bundle = layers.effective(&platform)?;
    let ccwrap_defaults = ccwrap::Defaults {
        flows: ccwrap_flows,
        ..bundle.ccwrap.clone()
    };
    bundle.check_product(&product_name)?;
    // --runtime-lib：和产品一起装的运行时库。install / plan / add 追加到 state 记录的
    // 集合，remove 从集合里删；求解时作为产品的 runtime_libs 边进入闭包。
    let runtime_lib_removed = apply_runtime_lib_args(
        runtime_libs,
        &mut project,
        &metas,
        &repo.packages,
        &catalog,
        &bundle,
        &target_name,
        &series,
    )?;
    repo.declarations.set_product_runtime_libs(
        project
            .runtime_libs
            .iter()
            .map(|(slot, lib)| recipe::RuntimeLib {
                slot: slot.clone(),
                features: lib.features.clone(),
                deps_variant: lib.deps_variant,
            })
            .collect(),
    );
    if !runtime_lib_removed.is_empty() && dependency_layout == config::DependencyLayout::SharedOpt {
        println!(
            "注意: shared-opt 下移除运行时库只更新方案：产品入口 DT_RPATH 里已有的 opt 目录不删，\
             opt 条目也不删，进程仍能 dlopen 到它（{}）",
            runtime_lib_removed.join(", ")
        );
    }
    let strip_cli = command_strip_args(&cli.cmd);
    let (product_strip, build_environment_strip) =
        resolve_strip_policies(&bundle, &project, strip_cli, reset)?;
    let lto_cli = command_lto_args(&cli.cmd);
    let lto_overrides = lto::Overrides {
        product: lto_cli.product_override(),
        build_environment: lto_cli.build_environment_override(),
    };
    let (product_lto_policy, build_environment_lto_policy) =
        lto::resolve(&lto_table, &bundle, &project, lto_overrides, reset);
    // 声明阶段的 ctx["lto"] 取已解析的两个作用域策略；metas 阶段先按 false 求值，
    // 这里换用带实际策略的缓存，后续产品/依赖目标声明按各自作用域求值并分别缓存。
    repo.declarations.set_lto(
        product_lto_policy.enabled,
        build_environment_lto_policy.enabled,
    );
    // 产品 feature：CLI 表达式合成到 state 表达式上，再以 bundle 默认值为基底求值。
    // state 只保存显式表达式；bundle 默认值不写回，改了 bundle 下次构建会跟着变。
    let (cli_feature_expr, clear_features) = parse_cli_features(&components.feature)?;
    if clear_features {
        project.features.clear();
    }
    let state_feature_expr = spec::FeatureExpr::parse(&project.features)?;
    let product_feature_expr = state_feature_expr.compose(&cli_feature_expr);
    project.features = product_feature_expr.to_tokens();
    let explicit_product_features: Vec<String> =
        product_feature_expr.explicit_on().into_iter().collect();
    let product_features = product_feature_expr.eval(&bundle.features);
    let cli_compiler = cli_toolchain
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    if cli_toolchain.is_some() && cli_compiler.is_none() {
        bail!("--toolchain 不能为空");
    }
    let recorded_compiler = if reset {
        None
    } else {
        project.compiler.as_ref().map(|item| item.family.as_str())
    };
    if !project.installed_version.is_empty()
        && !reset
        && !reinstall
        && let Some(requested) = cli_compiler
    {
        let current = recorded_compiler.unwrap_or("gcc");
        if requested != current {
            bail!(
                "{target_name}@{series} 已安装且使用编译器族 {current}，切换为 {requested} 需要 --reinstall 或 --reset"
            );
        }
    }
    let compiler_request = compiler::request(
        cli_compiler,
        project.compiler.as_ref().map(|item| item.family.as_str()),
        bundle.compiler.as_deref(),
        &bundle.compiler_fallback,
        reset,
    )?;
    // recipe 声明阶段的 ctx["compiler"]：取请求的首选族，未显式选择时为 gcc。
    // Bundle 回退若最终选中别的族，按实际族重新求值一次（RunOutcome::RedeclareCompiler）。
    let declared_compiler = DECLARED_COMPILER.get().cloned().unwrap_or_else(|| {
        compiler_request
            .candidates
            .first()
            .cloned()
            .unwrap_or_else(|| compiler::DEFAULT_FAMILY.to_owned())
    });
    repo.declarations.set_compiler(&declared_compiler);
    let linker_request = linker::request(
        &linker_table,
        cli_linker.as_deref(),
        toolchain_linker(&compiler_table, &declared_compiler),
    )?;
    // 静态意向：命令行 `--static` 或 state 记住的上次意向；只声明主 link unit。
    // state 参与是为了 add / remove 等增量命令不把上次的静态构建悄悄翻回动态。
    let static_intent = requested_static(&cli.cmd) || project.default_static;
    // 产品 defaults 存在时，按全部已发现系列逐个合并并校验（§10）。
    bundle::validate_package_defaults(
        &repo.resources.root,
        &product_name,
        &bundle_index,
        selected_platform,
        &repo.packages,
        &repo.declarations,
        &metas,
        &catalog,
        &platform,
    )?;
    if identity.tag != "default" {
        bundle::validate_bundle_entry(
            &repo.resources.root,
            bundle_entry,
            selected_platform,
            &repo.packages,
            &repo.declarations,
            &metas,
            &catalog,
            &platform,
        )?;
    }

    let bundled = product_meta.bundled.clone();

    let default_names: Vec<String> = bundle.default_components.iter().cloned().collect();
    for name in &default_names {
        if bundled.iter().any(|item| item == name) {
            let has_recipe = repo
                .packages
                .product_by_id(&repo.product_package_id)
                .and_then(|package| package.components.get(name))
                .is_some_and(|entry| entry.recipe.is_some());
            if !has_recipe {
                bail!(
                    "bundle {target_name}@{series} 的 default_components 里 {name} 没有 component recipe"
                );
            }
            continue;
        }
        let external = metas.iter().any(|meta| {
            meta.kind == Kind::Component
                && meta.name == *name
                && meta.product.as_deref() == Some(product_name.as_str())
                && !meta.builtin
                && (meta.lines.is_empty()
                    || meta
                        .lines
                        .values()
                        .any(|line| line.product.iter().any(|item| item == &series)))
        });
        if !external {
            bail!(
                "bundle {target_name}@{series} 的 default_components 里 {name} \
                 不是该产品在系列 {series} 的 bundled 组件或受支持的外部组件"
            );
        }
    }

    let raw = match &scheme_list {
        Some(list) => recipe::preparse_scheme(list)?,
        // add 一次只加一个组件；`;` 在 add 里不等于多条命令。
        None if matches!(&cli.cmd, Cmd::Add { .. }) => {
            recipe::preparse_single(&components.component)?
        }
        None => recipe::preparse(&components.component)?,
    };
    let mut disabled_defaults = BTreeSet::new();
    let mut disable_all = false;
    for value in &components.disable_default_component {
        for part in value.split(',') {
            let name = part.trim();
            if name.is_empty() {
                bail!("--disable-default-component {value} 里有空的片段");
            }
            if name == "all" {
                if disable_all {
                    bail!("--disable-default-component 重复指定了 all");
                }
                if !disabled_defaults.is_empty() {
                    bail!("--disable-default-component all 只能单独使用，不能和具体组件名混用");
                }
                disable_all = true;
                continue;
            }
            if disable_all {
                bail!("--disable-default-component all 只能单独使用，不能和具体组件名混用");
            }
            if !disabled_defaults.insert(name.to_owned()) {
                bail!("--disable-default-component 重复指定了 {name}");
            }
            if !default_names.iter().any(|item| item.as_str() == name) {
                let available = if default_names.is_empty() {
                    "无".to_owned()
                } else {
                    default_names.join(", ")
                };
                bail!(
                    "--disable-default-component {name} 不是 {target_name}@{series} 的默认组件（默认：{available}）"
                );
            }
            if raw.iter().any(|item| item.name == name) {
                bail!("--component 和 --disable-default-component 同时指定了 {name}");
            }
        }
    }

    let (cli_pins, dep_specs) =
        pins_from_cli(&catalog, &raw, &components.dep, &metas, &product_name)?;

    // 方案列表是完整方案：直接替换，不补 bundle 默认集。
    // 这里只按名字铺开，mode / feature / dep 在 recipe 加载后由 parse_scheme 校验。
    if scheme_list.is_some() {
        project.components = raw
            .iter()
            .map(|item| (item.name.clone(), state::ComponentState::default()))
            .collect();
        project.active = true;
    }
    // 首次方案从 bundle 的默认组件开始；已有 state 时以 state 为准。
    // scheme 只导出已保存的方案，不凭空展示“默认会装什么”。
    // `--disable-default-component all` 先清空当前基线（state 或默认集），
    // 之后 --component 可以重新加回同名组件。
    if disable_all {
        let names: Vec<String> = project.components.keys().cloned().collect();
        for name in names {
            project.remove_component(&name);
        }
    }
    let seeded_defaults = !project.active && !matches!(&cli.cmd, Cmd::Scheme { .. });
    if seeded_defaults {
        if !disable_all {
            for name in &default_names {
                if disabled_defaults.contains(name) {
                    continue;
                }
                project.components.insert(
                    name.clone(),
                    state::ComponentState {
                        mode: String::new(),
                        installed: false,
                        ..state::ComponentState::default()
                    },
                );
            }
        }
        project.active = true;
    } else if !disable_all {
        for name in &disabled_defaults {
            project.remove_component(name);
        }
    }
    // install / update 把本次 --component 的组件一并写入最终方案；
    // state 和安装树保持一致，plan 等只读命令不写状态。
    if matches!(&cli.cmd, Cmd::Install { .. } | Cmd::Update { .. }) {
        for item in &raw {
            project.components.entry(item.name.clone()).or_default();
        }
    }

    let mut selected: Vec<String> = project.components.keys().cloned().collect();
    for item in &raw {
        if !selected.contains(&item.name) {
            selected.push(item.name.clone());
        }
    }

    // remove 之后组件不再进入当前闭包，但要保留它的源码线/版本来读取声明做清理。
    let mut removed_component: Option<(String, String, String)> = None;

    // add / remove 在解析绑定之前调整方案，避免给已移除的组件做校验。
    match &cli.cmd {
        Cmd::Add {
            component: Some(component),
            ..
        } => {
            let name = raw
                .first()
                .map(|item| item.name.clone())
                .ok_or_else(|| anyhow!("缺少组件名"))?;
            if !metas
                .iter()
                .any(|meta| meta.kind == Kind::Component && meta.name == name)
            {
                bail!("未知组件 component:{name}");
            }
            if !selected.contains(&name) {
                selected.push(name.clone());
            }
            let _ = component;
        }
        Cmd::Remove {
            name: Some(name), ..
        } => {
            let state = project.components.get(name).cloned();
            let line = state
                .as_ref()
                .map(|state| state.line.clone())
                .filter(|line| !line.is_empty())
                .or_else(|| {
                    project
                        .component_bindings
                        .get(name)
                        .map(|choice| choice.line.clone())
                })
                .unwrap_or_default();
            let version = state
                .as_ref()
                .map(|state| state.version.clone())
                .unwrap_or_default();
            if !project.remove_component(name) {
                bail!("component:{name} 不在构建方案里");
            }
            removed_component = Some((name.clone(), line, version));
            selected.retain(|item| item != name);
        }
        _ => {}
    }

    // 第一遍只按用户显式线和 state.bindings 取线，补丁仍取 catalog 当前。
    // bindings 里已删除组件的残留不加进来：它不是当前方案的节点。
    // catalog 里已经没有的 line 也不在这里报错：它可能只是已删除组件留下的
    // stale binding。真正的 pin 在第二遍按当前闭包生成，闭包内的失效线仍会报错。
    let mut prelim_component_lines = project.component_bindings.clone();
    prelim_component_lines.retain(|name, choice| {
        selected.contains(name)
            && bind::usable_component_choice(&catalog, &metas, &product_name, name, &choice.line)
    });
    for (name, pin) in &cli_pins.components {
        prelim_component_lines.insert(name.clone(), pin.choice.clone());
    }
    let mut prelim_dep_lines = project.bindings.clone();
    prelim_dep_lines.retain(|name, choice| {
        (selected.contains(name) || metas.iter().any(|m| m.kind == Kind::Dep && &m.name == name))
            && bind::usable_choice(&catalog, &metas, name, choice)
    });
    for (name, pin) in &cli_pins.deps {
        prelim_dep_lines.insert(name.clone(), pin.choice.clone());
    }
    // --runtime-lib 的根槽固定绑定到用户点名的包和线；--dep 不能再给它写版本。
    for (slot, lib) in &project.runtime_libs {
        if cli_pins.deps.contains_key(slot) || dep_specs.iter().any(|spec| &spec.name == slot) {
            bail!(
                "--dep {slot} 指向 --runtime-lib {} 的根库；runtime-lib 根库的版本只从 --runtime-lib {}@<线> 给",
                lib.package,
                lib.package
            );
        }
        let line = if lib.line.is_empty() {
            runtime_lib_default_line(
                &bundle,
                &metas,
                &catalog,
                &lib.package,
                slot,
                &target_name,
                &series,
            )?
        } else {
            lib.line.clone()
        };
        let choice = if &lib.package == slot {
            bind::SlotChoice::bare(&line)
        } else {
            bind::SlotChoice::named(&lib.package, &line)
        };
        prelim_dep_lines.insert(slot.clone(), choice);
    }
    // `--lock`：用 state 记录的实际补丁参与解析；只对本次闭包里真正绑定的
    // 槽生效，闭包外的历史依赖不会被读到。
    let mut lock_versions: BTreeMap<String, String> = BTreeMap::new();
    let mut component_lock_versions: BTreeMap<String, String> = BTreeMap::new();
    if lock {
        for (name, component) in &project.components {
            if !bundled.contains(name) && !component.version.is_empty() {
                component_lock_versions.insert(name.clone(), component.version.clone());
            }
        }
        for (name, dep) in &project.deps {
            if !dep.version.is_empty() {
                lock_versions.insert(name.clone(), dep.version.clone());
            }
        }
    }
    // CLI 精确补丁（如 --dep openssl=3.5.9）始终参与解析；显式换线时丢掉旧补丁。
    for (name, pin) in &cli_pins.deps {
        match &pin.version {
            Some(version) => {
                lock_versions.insert(name.clone(), version.clone());
            }
            None => {
                lock_versions.remove(name);
            }
        }
    }
    for (name, pin) in &cli_pins.components {
        match &pin.version {
            Some(version) => {
                component_lock_versions.insert(name.clone(), version.clone());
            }
            None => {
                component_lock_versions.remove(name);
            }
        }
    }
    // 来源在选线之前解析：非 managed 的槽不绑定线、不加载 dep recipe。
    let mut dep_sources = effective_dep_sources(&bundle, &project, &dep_specs);
    for spec in &dep_specs {
        let managed = dep_sources
            .get(&spec.name)
            .copied()
            .unwrap_or(recipe::DepSource::Managed)
            == recipe::DepSource::Managed;
        if spec.version.is_some() && !managed {
            bail!(
                "--dep {} 指定了版本线，但来源不是 managed；版本线只对 managed 有意义。\
                 需要 phprt 构建请写 --dep '{}=source:managed,version:<线>'",
                spec.name,
                spec.name
            );
        }
    }
    let cli_source_slots = crate::dep_source::cli_slots(&dep_specs);
    let mut bindings;
    let mut ctx;
    let mut reg;
    // 只解析基础顶层 needs 的真实闭包，不再预绑定所有单线槽。
    let base = resolve_package_base(
        &repo,
        &catalog,
        &bundle,
        &metas,
        &product_name,
        &series,
        &version,
        &selected,
        &prelim_component_lines,
        &prelim_dep_lines,
        &component_lock_versions,
        &lock_versions,
        &platform,
        dep_sources,
    )?;
    bindings = base.bindings;
    dep_sources = base.dep_sources;
    ctx = bind::context(&product_name, &series, &version, &bindings);
    ctx["dep_sources"] = dep_sources_json(&dep_sources);
    reg = load_targets_for(
        &repo,
        &catalog,
        &product_name,
        &series,
        &version,
        &metas,
        &bindings,
        &product_features,
        &explicit_product_features,
        &ctx,
        &bundle.component_lines,
        &platform,
    )?;
    // 产品输入（目前是 FrankenPHP 的 --php-path）：CLI > state；
    // 必填、路径和产品专属校验都在这里完成。
    let resolved_inputs = {
        let product = reg.product_any()?;
        let layer = domain::for_product(product)?;
        domain::resolve_inputs(
            product,
            &layer,
            &project.inputs,
            &cli.root,
            &cli_inputs(&cli.cmd),
            uses_resolver(&cli.cmd) && !matches!(&cli.cmd, Cmd::Scheme { .. }),
        )?
    };
    domain::apply_inputs(&mut reg, &resolved_inputs)?;

    let mut preset_sel = bundle::component_defaults(&reg, &bundle, &series, &selected)?;

    domain::check_bundle(&reg, &bundle)?;
    let no_selection = crate::recipe::TargetSelection::new();
    let selected_sapi = sections::effective_section(
        &reg,
        &bundle,
        "sapi",
        project.sections.get("sapi").unwrap_or(&no_selection),
        cli_sapi.as_ref(),
    )?;
    let selected_modules = sections::effective_section(
        &reg,
        &bundle,
        "modules",
        project.sections.get("modules").unwrap_or(&no_selection),
        cli_modules.as_ref(),
    )?;
    sections::apply_section(&mut reg, "sapi", &selected_sapi)?;
    sections::apply_section(&mut reg, "modules", &selected_modules)?;
    domain::apply_entry_override(&mut reg, &bundle)?;
    if selected_sapi.is_empty() {
        project.sections.remove("sapi");
    } else {
        project
            .sections
            .insert("sapi".to_owned(), selected_sapi.clone());
    }
    if selected_modules.is_empty() {
        project.sections.remove("modules");
    } else {
        project
            .sections
            .insert("modules".to_owned(), selected_modules.clone());
    }

    let selected_thread_safety = domain::effective_thread_safety(
        &reg,
        &bundle,
        &project.thread_safety,
        domain_args.thread_safety.as_deref(),
    )?;
    domain::apply_thread_safety(&mut reg, &selected_thread_safety)?;
    project.thread_safety = selected_thread_safety.clone();

    let selected_configure = domain::effective_configure(&reg, &project.configure, cli_configure)?;
    domain::apply_configure(&mut reg, &selected_configure)?;
    project.configure = selected_configure.clone();

    // 第一遍的 dep: 可能引用尚未通过 Feature needs 展开的依赖；
    // 等最终 Registry 组装后会在下面再做一次严格解析。
    let mut cli_sel = match &scheme_list {
        Some(list) => recipe::parse_scheme_lenient(&reg, list)?,
        None => Selection::parse_lenient(&reg, &components.component)?,
    };
    cli_sel.apply_dep_specs(&reg, &dep_specs)?;
    if static_intent {
        expand_static_modes(&reg, &mut cli_sel, &selected)?;
    }
    // Feature 求解：requires.dep 只读基础依赖的最终 managed 绑定；把激活
    // Feature 的 needs 加入依赖闭包，再把最终解析结果组装回 Registry。
    let mut names = scheme_names(&project, &raw, None);
    project.apply_scheme(&mut reg, &names)?;
    let mut sel_base = effective_selection(&project, &reg, &cli_sel, &preset_sel, &names)?;
    // 组件依赖闭包：依赖组件自动进入方案，并按依赖在前排序。闭包可能改变
    // bundle 默认 feature 的可用性，所以最多迭代到稳定。
    for _ in 0..8 {
        let (expanded, _) =
            expand_component_closure(&reg, &project, &cli_sel, &preset_sel, &names, &sel_base)?;
        if expanded == names {
            break;
        }
        names = expanded;
        for name in &names {
            if !selected.contains(name) {
                selected.push(name.clone());
            }
        }
        project.apply_scheme(&mut reg, &names)?;
        preset_sel = bundle::component_defaults(&reg, &bundle, &series, &selected)?;
        sel_base = effective_selection(&project, &reg, &cli_sel, &preset_sel, &names)?;
    }
    // 绑定与组件依赖闭包相互影响：组件 feature 可能带出新的依赖组件，而最终
    // 依赖线又决定 feature 可用性。按 Selection 快照收敛，直到选中的组件、
    // 组件 feature 与绑定都稳定。
    let mut sel_solve = sel_base;
    let mut sel_final;
    let mut product_id;
    let mut dep_defaults;
    let mut dep_variants;
    let mut round = 0;
    loop {
        let snapshot_before = selection_snapshot(&reg, &sel_solve, &selected);
        let features_base = reg_features(&reg, &sel_solve);
        let product_selected = reg.product(&product_name)?.selected_features.clone();
        let mut active_features: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let product = reg.product(&product_name)?;
        active_features.insert(product.id(), product_selected.clone());
        for component in reg.of_kind(Kind::Component) {
            let mut selected_features: Vec<String> = sel_solve
                .features_of(component)
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            selected_features.sort();
            active_features.insert(component.id(), selected_features);
        }
        let mut known: BTreeMap<String, Target> = reg
            .targets
            .iter()
            .filter(|(_, target)| target.kind != Kind::Component || selected.contains(&target.name))
            .map(|(id, target)| (id.clone(), target.clone()))
            .collect();
        let (final_bindings, final_sources) = expand_package_feature_needs(
            &repo,
            &catalog,
            &bundle,
            &metas,
            &product_name,
            &series,
            &selected,
            &prelim_component_lines,
            &prelim_dep_lines,
            &component_lock_versions,
            &lock_versions,
            &platform,
            &reg.host,
            &mut known,
            &active_features,
            &features_base,
            &bindings,
            dep_sources,
        )?;
        bindings = final_bindings;
        dep_sources = final_sources;
        ctx = bind::context(&product_name, &series, &version, &bindings);
        ctx["dep_sources"] = dep_sources_json(&dep_sources);
        reg = load_targets_for(
            &repo,
            &catalog,
            &product_name,
            &series,
            &version,
            &metas,
            &bindings,
            &product_selected,
            &explicit_product_features,
            &ctx,
            &bundle.component_lines,
            &platform,
        )?;
        dep_defaults = bind::resolve_dep_feature_defaults(&bundle, &bindings);
        bundle::validate_active_dep_options(&bundle, &bindings, &reg)?;
        dep_variants = bind::resolve_dep_variants(&bundle, &bindings);
        domain::apply_inputs(&mut reg, &resolved_inputs)?;
        sections::apply_section(&mut reg, "sapi", &selected_sapi)?;
        sections::apply_section(&mut reg, "modules", &selected_modules)?;
        domain::apply_entry_override(&mut reg, &bundle)?;
        domain::apply_thread_safety(&mut reg, &selected_thread_safety)?;
        domain::apply_configure(&mut reg, &selected_configure)?;
        preset_sel = bundle::component_defaults(&reg, &bundle, &series, &selected)?;
        cli_sel = match &scheme_list {
            Some(list) => recipe::parse_scheme(&reg, list)?,
            None => Selection::parse(&reg, &components.component)?,
        };
        cli_sel.apply_dep_specs(&reg, &dep_specs)?;
        if static_intent {
            expand_static_modes(&reg, &mut cli_sel, &selected)?;
        }
        product_id = reg.product_any()?.id();
        project.validate_scoped(&reg)?;
        project.apply_scheme(&mut reg, &names)?;
        sel_final = effective_selection(&project, &reg, &cli_sel, &preset_sel, &names)?;
        for _ in 0..32 {
            let (expanded, _) = expand_component_closure(
                &reg,
                &project,
                &cli_sel,
                &preset_sel,
                &names,
                &sel_final,
            )?;
            if expanded == names {
                break;
            }
            names = expanded;
            for name in &names {
                if !selected.contains(name) {
                    selected.push(name.clone());
                }
            }
            project.apply_scheme(&mut reg, &names)?;
            preset_sel = bundle::component_defaults(&reg, &bundle, &series, &selected)?;
            sel_final = effective_selection(&project, &reg, &cli_sel, &preset_sel, &names)?;
        }
        crate::recipe::validate_component_forwarding(&reg, &names, &mut sel_final)?;
        let snapshot_after = selection_snapshot(&reg, &sel_final, &selected);
        if snapshot_after == snapshot_before || round >= 7 {
            break;
        }
        sel_solve = sel_final;
        round += 1;
    }
    let features_final = reg_features(&reg, &sel_final);
    crate::dep_source::apply_configure_full(
        &mut reg,
        &dep_sources,
        Some(&sel_final),
        &features_final,
        &dep_defaults,
    )?;
    if !project.runtime_libs.is_empty() {
        check_runtime_libs(
            &reg,
            &product_id,
            &sel_final,
            &features_final,
            &dep_defaults,
            &project,
            &dep_specs,
        )?;
    }
    if uses_resolver(&cli.cmd) {
        let order = plan::resolve(
            &reg,
            &product_id,
            &sel_final,
            &features_final,
            &dep_defaults,
        )?;
        crate::dep_source::validate_with_registry(
            &reg,
            &order,
            &sel_final,
            &dep_sources,
            &features_final,
            &dep_defaults,
            &cli_source_slots,
        )?;
    }
    // 上游补丁检查放在真正下载/编译之前；查到新补丁后整条命令重跑一遍，
    // 让版本选择、绑定和方案都按新 catalog 重新算。只查本次方案用到的组件主线。
    if allow_online
        && !explicit_patch
        && let Some(download) = download.as_ref()
        && let Some(kind) = patch_kind(&cli.cmd)
    {
        if download.refresh && lock {
            bail!("--refresh 不能和 --lock 一起用");
        }
        let removed = match &cli.cmd {
            Cmd::Remove {
                name: Some(name), ..
            } => Some(name.as_str()),
            _ => None,
        };
        let (_, sel) = scheme_selection(
            &mut reg,
            &project,
            &bundle,
            &series,
            &cli_sel,
            &preset_sel,
            &raw,
            removed,
        )?;
        let features = reg_features(&reg, &sel);
        crate::dep_source::apply_configure(&mut reg, &dep_sources)?;
        let order = plan::resolve(&reg, &product_id, &sel, &features, &dep_defaults)?;
        crate::dep_source::validate(
            &order,
            &sel,
            &dep_sources,
            &features,
            &dep_defaults,
            &cli_source_slots,
        )?;
        let will_build = match &cli.cmd {
            Cmd::Install { .. } => {
                install_would_build(
                    &project,
                    &product_name,
                    &version,
                    &order,
                    &sel,
                    &components,
                    &domain_args,
                    &scheme_list,
                    download.downloads,
                    force,
                ) || !matches!(
                    marker::site(&cli.root, &target_name, &project.installed_version),
                    marker::Site::Complete(_)
                )
            }
            Cmd::Update { .. } => true,
            Cmd::Add {
                component: Some(component),
                force,
                ..
            } => {
                let name = component.split(['=', ',']).next().unwrap_or("");
                !matches!(
                    marker::site(&cli.root, &target_name, &project.installed_version),
                    marker::Site::Absent
                ) && (*force
                    || !project
                        .components
                        .get(name)
                        .is_some_and(|state| state.installed))
            }
            Cmd::Remove {
                name: Some(name), ..
            } => remove_needs_rebuild(
                &reg,
                name,
                &cli.root,
                &target_name,
                &project.installed_version,
            )?,
            _ => false,
        };
        let cache = layout::downloads_dir(&cli.root);
        let backup = patch_check::backup_dir(&cli.root);
        let files = repo
            .packages
            .source_files()
            .into_iter()
            .map(|(component, path)| phprt_upstream::SourceTarget { component, path })
            .collect();
        let request = patch_check::Request {
            kind,
            product: &target_name,
            series: &series,
            add_name: match &cli.cmd {
                Cmd::Add {
                    component: Some(component),
                    ..
                } => component.split(['=', ',']).next(),
                _ => None,
            },
            items: patch_items(&order, &catalog, &project, &product_name, &series, &bundle),
            will_build,
            enabled: config.catalog.ask_before_online_update
                && !download.no_refresh
                && !download.offline
                && !lock,
            force: download.refresh,
            default_yes: if kind == patch_check::Kind::Remove {
                false
            } else {
                config.catalog_default_answer()?
            },
            files,
            cache: &cache,
            backup_dir: &backup,
            download: phprt_download::Options {
                jobs: download.download_jobs,
                host_jobs: download.download_host_jobs,
                connections: download.connections,
                timeout: download.timeout,
                proxy: download.proxy.clone(),
                github_proxy: config.github_proxy()?,
                offline: false,
                ui: download.ui,
                reuse: Default::default(),
            },
        };
        if patch_check::check(request)?.changed {
            return Ok(RunOutcome::Retry);
        }
    }
    // install 的绑定提示推迟到现场判定之后打印，拒绝时不先刷“注意”；
    // scheme 的输出要能直接复制执行，也不要提示。
    if !install_cmd && !matches!(&cli.cmd, Cmd::Scheme { .. }) {
        for note in &bindings.notes {
            eprintln!("注意: {note}");
        }
    }

    match cli.cmd.clone() {
        Cmd::List { .. }
        | Cmd::Available { .. }
        | Cmd::Buildimages { .. }
        | Cmd::ContainerExec { .. } => {
            unreachable!("无目标命令在 run_body 之前处理")
        }
        Cmd::Add {
            component: None, ..
        }
        | Cmd::Remove { name: None, .. } => {
            unreachable!("add / remove --runtime-lib 在 runtime_lib_command 里改写成 install")
        }
        Cmd::Show {
            installed, pending, ..
        } => {
            println!("series {series}（{target_name} {version}）");
            println!("platform-bundle {}", selected_platform.name);
            println!(
                "lto product {} ({})",
                if product_lto_policy.enabled {
                    "on"
                } else {
                    "off"
                },
                product_lto_policy.source.as_str()
            );
            println!(
                "lto build-environment {} ({})",
                if build_environment_lto_policy.enabled {
                    "on"
                } else {
                    "off"
                },
                build_environment_lto_policy.source.as_str()
            );
            if let Some(compiler) = &project.compiler {
                println!(
                    "compiler {} {} ({})",
                    compiler.family, compiler.cc, compiler.source
                );
            }
            if let Ok(product) = reg.product(&product_name) {
                print!(
                    "{}",
                    render::product_features_text(product, &bundle.features, &project.features)
                );
            }
            print!(
                "{}",
                render::component_list_text(&reg, &project, installed, pending)
            );
            print_runtime_libs(cli, &reg, &project, &target_name, dependency_layout);
            for (name, entry) in &project.components {
                if entry.options_source == "migrated" {
                    println!(
                        "注意: component:{name} 的显式选项来自旧 State 迁移（migrated，作用域 {}）",
                        if entry.scope.is_empty() {
                            "未知"
                        } else {
                            entry.scope.as_str()
                        }
                    );
                }
            }
            for (name, dep) in &project.deps {
                if dep.options_source == "migrated" {
                    println!(
                        "注意: dep:{name} 的显式选项来自旧 State 迁移（migrated，作用域 {}@{}）",
                        dep.package_name(name),
                        if dep.line.is_empty() {
                            "未知"
                        } else {
                            dep.line.as_str()
                        }
                    );
                }
            }
        }
        Cmd::Graph { .. } => {
            let (_, sel) = scheme_selection(
                &mut reg,
                &project,
                &bundle,
                &series,
                &cli_sel,
                &preset_sel,
                &raw,
                None,
            )?;
            let features = reg_features(&reg, &sel);
            let order = plan::resolve(&reg, &product_id, &sel, &features, &dep_defaults)?;
            let build_features = plan::with_dep_defaults(&reg, &order, &features, &dep_defaults)?;
            print!(
                "{}",
                render::graph_text(&reg, &order, &sel, &build_features)?
            );
        }
        Cmd::Build {
            target: _,
            tag,
            runtime_base,
            load,
        } => {
            if project.installed_version.is_empty() {
                bail!(
                    "当前没有安装完成的产品，不能生成运行镜像；先执行 phprt install {target_name}@{series}"
                );
            }
            let tree = layout::tree_path(&cli.root, &target_name, &project.installed_version);
            if !tree.is_dir() {
                bail!("安装树不存在：{}", tree.display());
            }
            let product = reg.product_any()?;
            let spec = product.profile.image.as_ref().ok_or_else(|| {
                anyhow!(
                    "{target_name}@{series} 的产品 recipe 没有 image(...) 声明，不能生成运行镜像"
                )
            })?;
            let build_image = project
                .build
                .as_ref()
                .filter(|build| build.is_oci())
                .map(|build| build.image.as_str());
            let recipe_dir = product_meta
                .source
                .parent()
                .unwrap_or_else(|| Path::new("."));
            let out = image::build(image::Options {
                root: &cli.root,
                target: &target_name,
                version: &project.installed_version,
                tree: &tree,
                recipe_dir,
                image: spec,
                runtime_base: runtime_base.as_deref(),
                build_image,
                tag: tag.as_deref(),
                load,
            })?;
            println!("镜像：{}", out.tag);
            println!("产物：{}", relative(&cli.root, &out.dir));
            println!("  image.tar");
            println!("  manifest.json");
            println!(
                "  清单：{} 个文件，image.tar {} 字节",
                out.files, out.image_size
            );
            println!();
            println!("运行：");
            if !out.loaded {
                println!("  podman load -i {}", relative(&cli.root, &out.image_tar));
            }
            println!("  podman run --rm {} <参数>", out.tag);
            println!("（文件清单：{}）", relative(&cli.root, &out.manifest_path));
        }
        Cmd::Plan { .. } => {
            let (_, sel) = scheme_selection(
                &mut reg,
                &project,
                &bundle,
                &series,
                &cli_sel,
                &preset_sel,
                &raw,
                None,
            )?;
            let features = reg_features(&reg, &sel);
            let root = plan_root(
                &reg,
                &product_id,
                &product_name,
                &series,
                &version,
                goal.as_deref(),
            )?;
            let order = plan::resolve(&reg, &root, &sel, &features, &dep_defaults)?;
            let resolved = resolve_linker(&linker_table, &linker_request, &reg, false)?;
            linker::check_flows(&resolved, &order)?;
            let probe = resolved.probe();
            let compiler_res =
                resolve_compiler(&compiler_table, &compiler_request, &reg, false, &order)?;
            let selected_compiler = compiler_res.selected();
            if let Some(family) = redeclare_compiler(&compiler_res, &declared_compiler) {
                return Ok(RunOutcome::RedeclareCompiler(family));
            }
            if let Some(message) = compiler_lto_unavailable_message(
                &reg,
                &compiler_res,
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            ) {
                bail!("{message}");
            }
            if let Some(message) = linker_missing_message(&reg, &resolved) {
                bail!("{message}");
            }
            let product_lto = lto::activate_product(
                &lto_table,
                &product_lto_policy,
                reg.product_any()?,
                &resolved,
                selected_compiler,
            )?;
            let build_environment_lto = lto::activate_build_environment(
                &lto_table,
                &build_environment_lto_policy,
                &resolved,
                selected_compiler,
            )?;
            let prepared = prepare_order(
                &reg,
                &sel,
                order,
                &cli.root,
                &project,
                lock_requested(&cli.cmd),
                true,
                false,
                false,
                goruntime,
                resolved,
                probe,
                product_lto,
                build_environment_lto,
                &compiler_res,
                &install_tools,
                &ccwrap_defaults,
            )?;
            let mut sim = render::build(
                &reg,
                &prepared.order,
                &cli.root.display().to_string(),
                &target_name,
                &sel,
                &plan::with_dep_defaults(&reg, &prepared.order, &features, &dep_defaults)?,
                static_intent,
                dependency_layout,
                &dep_variants,
                &prepared,
            )?;
            sim.platform_bundle = selected_platform.name.clone();
            fill_ccwrap(&mut sim, &reg, &sel, &prepared.order, &ccwrap_defaults)?;
            if json {
                println!("{}", render::to_json(&sim)?);
            } else {
                print!("{}", render::to_text(&sim));
            }
        }
        Cmd::Install { .. } | Cmd::Update { .. } => {
            let (_, sel) = scheme_selection(
                &mut reg,
                &project,
                &bundle,
                &series,
                &cli_sel,
                &preset_sel,
                &raw,
                None,
            )?;
            let features = reg_features(&reg, &sel);

            let download = download.expect("install/update 一定有下载参数");
            let mut scheme_component_bindings = project.component_bindings.clone();
            scheme_component_bindings.extend(pin_component_lines(&cli_pins));
            let mut scheme_bindings = project.bindings.clone();
            scheme_bindings.extend(pin_dep_lines(&cli_pins));
            let mut scheme = marker::Scheme::new(
                &target_name,
                &series,
                &sel,
                &scheme_component_bindings,
                &scheme_bindings,
                &project.sections,
                &selected_thread_safety,
                &selected_configure,
                &resolved_inputs,
                &project.features,
            );
            scheme
                .command
                .push_str(&format!(" --platform-bundle {}", selected_platform.name));
            // 静态意向不进方案指纹，但导出的重建命令要能复现它。
            if static_intent {
                scheme.command.push_str(" --static");
            }
            // 命令行显式给了 Linker 才写进重建命令；bundle 偏好每次都重新读。
            if let Some(value) = cli_linker.as_deref() {
                scheme.command.push_str(&format!(" --linker={value}"));
            }
            append_strip_flags(
                &mut scheme.command,
                &product_strip,
                &build_environment_strip,
            );
            append_lto_flags(
                &mut scheme.command,
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            );
            append_runtime_lib_flags(&mut scheme.command, &project.runtime_libs);

            // 现场判定放在下载之前：拒绝或判定无需安装时不碰网络、不写文件。
            // `--downloads` 只取源码，不算安装，所以不判定。
            let tree_display = layout::display_path(
                &cli.root,
                &layout::tree_path(&cli.root, &target_name, &version),
            );
            let installed_tree = if project.installed_version.is_empty() {
                tree_display.clone()
            } else {
                layout::display_path(
                    &cli.root,
                    &layout::tree_path(&cli.root, &target_name, &project.installed_version),
                )
            };
            let command = command_prefix(cli);
            let order = plan::resolve(&reg, &product_id, &sel, &features, &dep_defaults)?;
            let resolved = resolve_linker(
                &linker_table,
                &linker_request,
                &reg,
                buildenv::in_container() && !download.offline && !download.downloads,
            )?;
            linker::check_flows(&resolved, &order)?;
            let probe = resolved.probe();
            let compiler_res = resolve_compiler(
                &compiler_table,
                &compiler_request,
                &reg,
                buildenv::in_container() && !download.offline && !download.downloads,
                &order,
            )?;
            let binutils = compiler_res
                .selected()
                .map(|selected| selected.binutils.as_str());
            let product_strip = product_strip.with_tool(binutils);
            let build_environment_strip = build_environment_strip.with_tool(binutils);
            let selected_compiler = compiler_res.selected();
            if let Some(family) = redeclare_compiler(&compiler_res, &declared_compiler) {
                return Ok(RunOutcome::RedeclareCompiler(family));
            }
            if let Some(message) = compiler_lto_unavailable_message(
                &reg,
                &compiler_res,
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            ) {
                bail!("{message}");
            }
            if let Some(selected) = selected_compiler {
                scheme
                    .command
                    .push_str(&format!(" --toolchain {}", selected.family));
                project.compiler = Some(compiler::CompilerState::from(selected));
            }
            if let Some(message) = linker_missing_message(&reg, &resolved) {
                bail!("{message}");
            }
            let product_lto = lto::activate_product(
                &lto_table,
                &product_lto_policy,
                reg.product_any()?,
                &resolved,
                selected_compiler,
            )?;
            let build_environment_lto = lto::activate_build_environment(
                &lto_table,
                &build_environment_lto_policy,
                &resolved,
                selected_compiler,
            )?;
            let resolution = marker::resolution_digest(
                &version,
                &build::resolution_nodes(
                    &reg,
                    &sel,
                    &plan::with_dep_defaults(&reg, &order, &features, &dep_defaults)?,
                    &order,
                )?,
            );
            let compiler_identity = selected_compiler
                .map(|selected| selected.identity_text())
                .unwrap_or_default();
            let inputs = marker::inputs_digest_with_linker(
                &order,
                &sel,
                &buildenv::signature_key(&project),
                goruntime,
                gocache,
                Some(&resolved),
                dependency_layout,
                &layout::opt_dir(&cli.root),
                &dep_variants,
                &product_strip,
                &product_lto.identity_text(),
                &compiler_identity,
            );
            let prepared = prepare_order(
                &reg,
                &sel,
                order,
                &cli.root,
                &project,
                lock_requested(&cli.cmd),
                !download.downloads,
                !download.downloads,
                buildenv::in_container() && !download.offline && !download.downloads,
                goruntime,
                resolved,
                probe,
                product_lto.clone(),
                build_environment_lto.clone(),
                &compiler_res,
                &install_tools,
                &ccwrap_defaults,
            )?;

            let sapi_scheme = sections::scheme_args("sapi", &selected_sapi);
            // 判定失败时 state 还没写，提示命令要把本次新加的 configure 参数带上。
            let mut decide_args = sapi_scheme.clone();
            for arg in &selected_configure {
                decide_args.push_str(&format!(" --configure={}", render::shell_quote(arg)));
            }
            let mut plan = marker::Plan::Install;
            if install_cmd && !download.downloads {
                plan = marker::decide(
                    &marker::InstallFacts {
                        product: &target_name,
                        series: &series,
                        target: &version,
                        installed: &project.installed_version,
                        explicit_patch,
                        site: marker::site(&cli.root, &target_name, &version),
                        scheme: &scheme.digest,
                        resolution: &resolution,
                        inputs: &inputs,
                        requested_command: &scheme.command,
                        tree: tree_display.clone(),
                        installed_tree,
                        command: &command,
                        sapi_args: &decide_args,
                    },
                    force,
                )?;
                if plan == marker::Plan::Continue {
                    println!(
                        "上次安装没有收尾（缺 {tree_display}/{}），继续安装",
                        marker::FILE_NAME
                    );
                }
                if plan == marker::Plan::Rebuild {
                    println!("已装版本不变，构建参数有变化：按签名增量重编，不备份原安装树");
                }
            }

            // 显式修改 Build Environment Strip 时，Product marker 的输入可能不变
            // （例如没有 managed Dep / Tool），不能因此把本次策略修改当作 UpToDate。
            let next_strip =
                crate::strip::StripState::from_configs(&product_strip, &build_environment_strip);
            let strip_changed = project.strip.as_ref() != Some(&next_strip);
            let next_lto = lto::LtoState::from_enabled(
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            );
            let lto_changed = project.lto.as_ref() != Some(&next_lto);
            // 版本、方案、解析结果都一样，且 Strip / LTO 策略也没变：已经是目标状态。
            if plan == marker::Plan::UpToDate && !strip_changed && !lto_changed {
                println!(
                    "{target_name} {version} 已安装（{tree_display}），方案与本次一致，没有改动"
                );
                println!("  要按现在这套重装（旧树改名备份后全新安装）：");
                println!("    {command} install {target_name}@{version}{sapi_scheme} --reinstall");
                return Ok(RunOutcome::Done);
            }
            // install 的绑定提示放在判定之后：拒绝时不该先刷“注意”。
            if install_cmd {
                for note in &bindings.notes {
                    eprintln!("注意: {note}");
                }
            }

            // 默认 Feature 只进入本次构建，不写回 State（避免默认值变成 sticky）。
            let build_features =
                plan::with_dep_defaults(&reg, &prepared.order, &features, &dep_defaults)?;
            let mut sim = render::build(
                &reg,
                &prepared.order,
                &cli.root.display().to_string(),
                &target_name,
                &sel,
                &build_features,
                static_intent,
                dependency_layout,
                &dep_variants,
                &prepared,
            )?;
            sim.platform_bundle = selected_platform.name.clone();
            fill_ccwrap(&mut sim, &reg, &sel, &prepared.order, &ccwrap_defaults)?;
            print!("{}", render::to_text(&sim));
            let build_key = buildenv::signature_key(&project);
            let build_opts = build::Options {
                root: &cli.root,
                target: &identity,
                ui: download.ui,
                parallel,
                nodes,
                scheme: &scheme,
                tools: &prepared.tools,
                toolchain: prepared.toolchain.resolved.as_ref(),
                compiler: prepared.compiler.as_ref(),
                linker: Some(&prepared.linker),
                backup,
                build: &build_key,
                goproxy: goproxy.as_deref(),
                gocache,
                goruntime,
                static_link: static_intent,
                dependency_layout,
                dep_variants: &dep_variants,
                build_environment_strip: build_environment_strip.clone(),
                product_strip: product_strip.clone(),
                product_lto: product_lto.clone(),
                build_environment_lto: build_environment_lto.clone(),
                ccwrap: ccwrap_defaults.clone(),
                ccwrap_audit: config.ccwrap_audit,
                jobserver: jobserver_rules.clone(),
                root_dep: None,
            };
            // 复用判定只在下载前做一次；`--downloads` 不判定，下载后直接返回。
            let dep_plan = if download.downloads {
                None
            } else {
                Some(build::plan(
                    &reg,
                    &prepared.order,
                    &sel,
                    &build_features,
                    &build_opts,
                )?)
            };
            if fetch_sources(
                &cli.root,
                &reg,
                &target_name,
                &prepared.order,
                &download,
                dep_plan.as_ref(),
                config,
            )? {
                return Ok(RunOutcome::Done);
            }

            // 下载、解压都成功了才动现场：--reinstall / --reset 重装时把旧树改名备份，
            // 中途失败不会让原来的安装不可用。
            if plan == marker::Plan::InstallAfterBackup {
                let from = marker::tree_path(&cli.root, &target_name, &version);
                let to = marker::backup_tree(&cli.root, &target_name, &version)?;
                println!(
                    "已把旧版本改名：{} → {}",
                    relative(&cli.root, &from),
                    relative(&cli.root, &to)
                );
            }

            build::run(
                &reg,
                &prepared.order,
                &sel,
                &build_features,
                &build_opts,
                dep_plan
                    .as_ref()
                    .expect("非 --downloads 一定先做过复用判定"),
            )?;

            project
                .component_bindings
                .extend(pin_component_lines(&cli_pins));
            project.bindings.extend(pin_dep_lines(&cli_pins));
            project.installed_version = version.clone();
            project.inputs = resolved_inputs.clone();
            // install / update 的最终方案（含 --component 和禁用结果）写进 state。
            let persist: Vec<String> = project.components.keys().cloned().collect();
            project.sync_selection(&reg, &sel, &persist)?;
            let requests = dep_plan
                .as_ref()
                .expect("非 --downloads 一定先做过复用判定")
                .requests();
            project.set_deps(&prepared.order, &features, requests, &sel.dep_intents);
            project.set_tools(&prepared.tools);
            project.set_installed_all();
            project.default_static = static_intent;
            project.strip = Some(crate::strip::StripState::from_configs(
                &product_strip,
                &build_environment_strip,
            ));
            project.lto = Some(next_lto);
            project.save(&state_file)?;
            println!();
            println!("已写入 {}", state_file.display());
        }
        Cmd::Scheme { lock: locked, .. } => {
            if !project.active {
                bail!("当前没有构建过 {target_name} {series}");
            }
            let sel = project.as_selection_for(&reg);
            if locked {
                if project.installed_version.is_empty() {
                    bail!(
                        "当前没有安装完成的产品，scheme --lock 没有可导出的补丁；\
                         先 phprt install {target_name}@{series}"
                    );
                }
                // 只导出当前闭包里的节点：已删除组件留下的历史依赖不写进命令。
                // 求解时按组件依赖闭包展开；导出的命令仍只写 state 里的显式组件。
                let (_, resolved_sel) = scheme_selection(
                    &mut reg,
                    &project,
                    &bundle,
                    &series,
                    &cli_sel,
                    &preset_sel,
                    &raw,
                    None,
                )?;
                let features = reg_features(&reg, &resolved_sel);
                let order =
                    plan::resolve(&reg, &product_id, &resolved_sel, &features, &dep_defaults)?;
                let desired_components: BTreeSet<String> = order
                    .iter()
                    .filter(|t| t.kind == Kind::Component)
                    .map(|t| t.name.clone())
                    .collect();
                let desired_deps: BTreeSet<String> = order
                    .iter()
                    .filter(|t| t.kind == Kind::Dep)
                    .map(|t| t.name.clone())
                    .collect();
                let bundled_set: BTreeSet<String> = bundled.iter().cloned().collect();
                // 版本来源：state 记录优先；state 没记录的闭包节点用本次解析的
                // artifact 补齐（bindings 已经过两遍解析，反映 state 里的线）。
                let exact = lock::exact_versions(
                    &catalog,
                    &metas,
                    &project,
                    &product_name,
                    &bundled_set,
                    &desired_components,
                    &desired_deps,
                    &bindings,
                )?;
                // 旧 state 或手工写入的闭包外 binding 不导出：命令里只保留当前节点。
                let mut scheme_component_lines: BTreeMap<String, bind::SlotChoice> = project
                    .component_bindings
                    .iter()
                    .filter(|(name, _)| desired_components.contains(*name))
                    .map(|(name, choice)| (name.clone(), choice.clone()))
                    .collect();
                let mut scheme_lines: BTreeMap<String, bind::SlotChoice> = project
                    .bindings
                    .iter()
                    .filter(|(name, _)| desired_deps.contains(*name))
                    .map(|(name, choice)| (name.clone(), choice.clone()))
                    .collect();
                // 闭包里的组件 / 依赖用解析后的具体包，保证 provider 不丢。
                for name in exact.components.keys() {
                    if let Some(bound) = bindings.component_lines.get(name) {
                        scheme_component_lines.insert(
                            name.clone(),
                            bind::SlotChoice::named(&bound.package, &bound.line),
                        );
                    }
                }
                for name in exact.deps.keys() {
                    if let Some(bound) = bindings.lines.get(name) {
                        scheme_lines.insert(
                            name.clone(),
                            bind::SlotChoice::named(&bound.package, &bound.line),
                        );
                    }
                }
                let command = marker::scheme_command_locked_scoped(
                    &target_name,
                    &series,
                    &project.installed_version,
                    &sel,
                    &scheme_component_lines,
                    &scheme_lines,
                    &project.sections,
                    &selected_thread_safety,
                    &selected_configure,
                    &project.inputs,
                    &exact.components,
                    &exact.deps,
                    &project.features,
                );
                let mut command = with_static_intent(command, static_intent);
                command.push_str(&format!(" --platform-bundle {}", selected_platform.name));
                append_strip_flags(&mut command, &product_strip, &build_environment_strip);
                append_lto_flags(
                    &mut command,
                    product_lto_policy.enabled,
                    build_environment_lto_policy.enabled,
                );
                append_runtime_lib_flags(&mut command, &project.runtime_libs);
                append_toolchain_arg(&mut command, project.compiler.as_ref());
                print!("{}", buildenv::scheme_text(&project, command));
            } else {
                let command = marker::scheme_command_scoped(
                    &target_name,
                    &series,
                    &sel,
                    &project.component_bindings,
                    &project.bindings,
                    &project.sections,
                    &selected_thread_safety,
                    &selected_configure,
                    &project.inputs,
                    &project.features,
                );
                let mut command = with_static_intent(command, static_intent);
                command.push_str(&format!(" --platform-bundle {}", selected_platform.name));
                append_strip_flags(&mut command, &product_strip, &build_environment_strip);
                append_lto_flags(
                    &mut command,
                    product_lto_policy.enabled,
                    build_environment_lto_policy.enabled,
                );
                append_runtime_lib_flags(&mut command, &project.runtime_libs);
                append_toolchain_arg(&mut command, project.compiler.as_ref());
                print!("{}", buildenv::scheme_text(&project, command));
            }
        }
        Cmd::Audit { .. } => {
            scheme_selection(
                &mut reg,
                &project,
                &bundle,
                &series,
                &cli_sel,
                &preset_sel,
                &raw,
                None,
            )?;
            bundle::validate_all_bundle_options(
                &repo.resources.root,
                selected_platform,
                &repo.packages,
                &repo.declarations,
                &metas,
                &catalog,
                &platform,
            )?;
            let product = reg.product_any()?.clone();
            let report = audit::run(
                &reg,
                &audit::Options {
                    root: &cli.root,
                    target: &target_name,
                    product: &product,
                    series: &series,
                    bundle: &bundle,
                    tools: &project.tools,
                },
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", audit::text(&report));
            }
            let missing = report.missing();
            let unaudited: Vec<String> = report
                .components
                .iter()
                .filter(|component| component.audited && component.options.is_empty())
                .map(|component| format!("{}（{}）", component.id, component.note))
                .collect();
            let stale: Vec<_> = report
                .components
                .iter()
                .filter(|component| component.audited)
                .flat_map(|component| {
                    component
                        .stale
                        .iter()
                        .map(move |(flag, _)| (component.id.clone(), flag.clone()))
                })
                .collect();
            if !missing.is_empty() || !stale.is_empty() || !unaudited.is_empty() {
                let mut lines = Vec::new();
                for (component, row) in missing {
                    lines.push(format!("{} {}", component.id, row.option));
                }
                for (id, flag) in stale {
                    lines.push(format!("{id} {flag}（ignored 但上游没有这个选项）"));
                }
                lines.extend(unaudited);
                bail!(
                    "{} 项没有通过 audit：\n  {}\n\
                     处置方式：写进 features，或用 ignored 写明不暴露的理由；\
                     源码没解压的先安装一次",
                    lines.len(),
                    lines.join("\n  ")
                );
            }
        }
        // catalog update 在前面已经 early-return，这里是编译要求的兜底。
        Cmd::Catalog { .. } => unreachable!("catalog update 已经在前面处理"),
        Cmd::Add { force, .. } => {
            let download = download.expect("add 一定带下载参数");
            let name = raw
                .first()
                .map(|item| item.name.clone())
                .ok_or_else(|| anyhow!("缺少组件名"))?;
            let product = reg.product_any()?.clone();
            let component = reg.component(&name)?.clone();
            let explicit = cli_sel
                .per_component
                .get(&name)
                .and_then(|spec| spec.mode.as_deref());
            let mode =
                manage::mode_for_add(&reg, &product, &series, &component, explicit, static_intent)?;
            let compiler_res = resolve_compiler(
                &compiler_table,
                &compiler_request,
                &reg,
                buildenv::in_container() && !download.offline && !download.downloads,
                &[],
            )?;
            let binutils = compiler_res
                .selected()
                .map(|selected| selected.binutils.as_str());
            let product_strip = product_strip.with_tool(binutils);
            let build_environment_strip = build_environment_strip.with_tool(binutils);
            if matches!(compiler_res, compiler::Resolved::Unavailable { .. }) {
                bail!(
                    "选定编译器当前不可用：\n{}",
                    compiler_failure_details(&reg, &compiler_res)
                );
            }
            let selected_compiler_state =
                compiler_res.selected().map(compiler::CompilerState::from);
            let compiler_changed = selected_compiler_state.is_some()
                && project.compiler.as_ref() != selected_compiler_state.as_ref();
            if let Some(state) = selected_compiler_state {
                project.compiler = Some(state);
            }

            let tree_version = project.installed_version.clone();
            let tree = marker::tree_path(&cli.root, &target_name, &tree_version);
            let site = if tree_version.is_empty() {
                marker::Site::Absent
            } else {
                marker::site(&cli.root, &target_name, &tree_version)
            };
            let installed = match &site {
                marker::Site::Complete(installed) => Some(installed.clone()),
                _ => None,
            };

            let in_scheme = project.components.contains_key(&name);
            let stored_mode = project
                .components
                .get(&name)
                .map(|entry| entry.mode.clone())
                .unwrap_or_default();
            if in_scheme && !stored_mode.is_empty() && stored_mode != mode {
                bail!(
                    "{name} 已经在方案里，挂载方式是 {stored_mode}；\
                     要换成 {mode} 先 phprt remove {target_name}@{series} {name}"
                );
            }

            manage::check_add(
                &product,
                &component,
                &mode,
                &tree,
                installed.as_ref(),
                force,
            )?;

            // 已在方案里、产物齐全：只有本次 CLI 没有带来任何变化才不重复加。
            // `add 'zip=dep:libzip[-bzip2]'` 对这种已在方案里的组件必须生效，
            // 不能因为组件名已存在就提前返回。
            if in_scheme && !force {
                let names = scheme_names(&project, &raw, None);
                let effective = effective_selection(&project, &reg, &cli_sel, &preset_sel, &names)?;
                let baseline = effective_selection(
                    &project,
                    &reg,
                    &Selection::default(),
                    &preset_sel,
                    &names,
                )?;
                let same =
                    component_spec_equivalent(
                        effective.per_component.get(&name),
                        baseline.per_component.get(&name),
                    ) && dep_intents_equivalent(&effective.dep_intents, &baseline.dep_intents);
                if same {
                    if compiler_changed {
                        project.save(&state_file)?;
                    }
                    println!("{name} 已在方案里（{mode}），产物齐全");
                    return Ok(RunOutcome::Done);
                }
            }

            // 静态组件要把产品整个重编，和 remove 一样先提示代价、确认。
            let rebuild = reg.product_mode(&component, &mode)?.strategy_kind()? == Strategy::Fold;
            if rebuild && !matches!(site, marker::Site::Absent) && !force {
                let tree_display = layout::display_path(
                    &cli.root,
                    &layout::tree_path(&cli.root, &target_name, &tree_version),
                );
                let warning = manage::rebuild_warning(&product, &name, &mode, &tree_display);
                if !manage::interactive() {
                    bail!("{warning}\n\n非交互环境用 --force 确认重编");
                }
                println!("{warning}");
                if !manage::confirm("继续？")? {
                    bail!("已取消；确认重编就再跑一次并回答 y，或用 --force");
                }
            }
            if !in_scheme {
                let mut spec = preset_sel
                    .per_component
                    .get(&name)
                    .cloned()
                    .unwrap_or_default();
                spec.mode = Some(mode.clone());
                project.add_component_with_preset(&reg, &name, Some(&spec))?;
            }

            let (_, sel) = scheme_selection(
                &mut reg,
                &project,
                &bundle,
                &series,
                &cli_sel,
                &preset_sel,
                &raw,
                None,
            )?;
            // 闭包只进入本次方案；state 只保存显式组件。
            let persist: Vec<String> = project.components.keys().cloned().collect();
            let features = reg_features(&reg, &sel);
            let mut scheme_component_bindings = project.component_bindings.clone();
            scheme_component_bindings.extend(pin_component_lines(&cli_pins));
            let mut scheme_bindings = project.bindings.clone();
            scheme_bindings.extend(pin_dep_lines(&cli_pins));
            let mut scheme = marker::Scheme::new(
                &target_name,
                &series,
                &sel,
                &scheme_component_bindings,
                &scheme_bindings,
                &project.sections,
                &selected_thread_safety,
                &selected_configure,
                &resolved_inputs,
                &project.features,
            );
            scheme
                .command
                .push_str(&format!(" --platform-bundle {}", selected_platform.name));
            append_strip_flags(
                &mut scheme.command,
                &product_strip,
                &build_environment_strip,
            );
            append_lto_flags(
                &mut scheme.command,
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            );
            append_runtime_lib_flags(&mut scheme.command, &project.runtime_libs);
            let order = plan::resolve(&reg, &product_id, &sel, &features, &dep_defaults)?;
            if let Some(selected) = compiler_res.selected()
                && let Some(reason) = compiler::conflict_reason(&order, selected)
            {
                bail!("{reason}");
            }

            // 没有安装树时不代跑 install，只记方案。
            if matches!(site, marker::Site::Absent) {
                project
                    .component_bindings
                    .extend(pin_component_lines(&cli_pins));
                project.bindings.extend(pin_dep_lines(&cli_pins));
                project.sync_selection(&reg, &sel, &persist)?;
                // 变体要按求解时实际用的 feature 集合算；bundle 的 [dep_options]
                // 默认值只在求解时应用，原始 features 里没有，直接传会漏依赖。
                let build_features =
                    plan::with_dep_defaults(&reg, &order, &features, &dep_defaults)?;
                let requests = build::variant_requests(
                    &reg,
                    &sel,
                    &build_features,
                    &order,
                    variant::main_variant(static_intent),
                    &dep_variants,
                )?;
                project.set_deps(&order, &features, &requests, &sel.dep_intents);
                project.save(&state_file)?;
                println!();
                println!(
                    "已加入 {name}（{mode}）；这个版本还没装过，先 phprt install {target_name}@{series}"
                );
                println!("已写入 {}", state_file.display());
                return Ok(RunOutcome::Done);
            }

            let resolved = resolve_linker(
                &linker_table,
                &linker_request,
                &reg,
                buildenv::in_container() && !download.offline && !download.downloads,
            )?;
            linker::check_flows(&resolved, &order)?;
            let probe = resolved.probe();
            let selected_compiler = compiler_res.selected();
            if let Some(selected) = selected_compiler {
                scheme
                    .command
                    .push_str(&format!(" --toolchain {}", selected.family));
            }
            if let Some(message) = linker_missing_message(&reg, &resolved) {
                bail!("{message}");
            }
            let product_lto = lto::activate_product(
                &lto_table,
                &product_lto_policy,
                reg.product_any()?,
                &resolved,
                selected_compiler,
            )?;
            let build_environment_lto = lto::activate_build_environment(
                &lto_table,
                &build_environment_lto_policy,
                &resolved,
                selected_compiler,
            )?;
            let prepared = prepare_order(
                &reg,
                &sel,
                order,
                &cli.root,
                &project,
                lock_requested(&cli.cmd),
                !download.downloads,
                !download.downloads,
                buildenv::in_container() && !download.offline && !download.downloads,
                goruntime,
                resolved,
                probe,
                product_lto.clone(),
                build_environment_lto.clone(),
                &compiler_res,
                &install_tools,
                &ccwrap_defaults,
            )?;
            let build_features =
                plan::with_dep_defaults(&reg, &prepared.order, &features, &dep_defaults)?;
            let build_key = buildenv::signature_key(&project);
            let build_opts = build::Options {
                root: &cli.root,
                target: &identity,
                ui: download.ui,
                parallel,
                nodes,
                scheme: &scheme,
                tools: &prepared.tools,
                toolchain: prepared.toolchain.resolved.as_ref(),
                compiler: prepared.compiler.as_ref(),
                linker: Some(&prepared.linker),
                backup,
                build: &build_key,
                goproxy: goproxy.as_deref(),
                gocache,
                goruntime,
                static_link: static_intent,
                dependency_layout,
                dep_variants: &dep_variants,
                build_environment_strip: build_environment_strip.clone(),
                product_strip: product_strip.clone(),
                product_lto: product_lto.clone(),
                build_environment_lto: build_environment_lto.clone(),
                ccwrap: ccwrap_defaults.clone(),
                ccwrap_audit: config.ccwrap_audit,
                jobserver: jobserver_rules.clone(),
                root_dep: None,
            };
            let dep_plan = if download.downloads {
                None
            } else {
                Some(build::plan(
                    &reg,
                    &prepared.order,
                    &sel,
                    &build_features,
                    &build_opts,
                )?)
            };
            if fetch_sources(
                &cli.root,
                &reg,
                &target_name,
                &prepared.order,
                &download,
                dep_plan.as_ref(),
                config,
            )? {
                return Ok(RunOutcome::Done);
            }
            build::run(
                &reg,
                &prepared.order,
                &sel,
                &build_features,
                &build_opts,
                dep_plan
                    .as_ref()
                    .expect("非 --downloads 一定先做过复用判定"),
            )?;

            project
                .component_bindings
                .extend(pin_component_lines(&cli_pins));
            project.bindings.extend(pin_dep_lines(&cli_pins));
            project.installed_version = version.clone();
            project.sync_selection(&reg, &sel, &persist)?;
            let requests = dep_plan
                .as_ref()
                .expect("非 --downloads 一定先做过复用判定")
                .requests();
            project.set_deps(&prepared.order, &features, requests, &sel.dep_intents);
            project.set_tools(&prepared.tools);
            project.set_installed_all();
            project.strip = Some(crate::strip::StripState::from_configs(
                &product_strip,
                &build_environment_strip,
            ));
            project.lto = Some(lto::LtoState::from_enabled(
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            ));
            project.save(&state_file)?;
            println!();
            println!("已加入 {name}（{mode}）并完成编译");
            println!("已写入 {}", state_file.display());
        }
        Cmd::Remove {
            name: Some(name),
            force,
            lock,
            ..
        } => {
            let download = download.expect("remove 一定带下载参数");
            let product = reg.product_any()?.clone();
            let component = if let Some(component) = reg.get(&format!("component:{name}")) {
                component.clone()
            } else {
                let (_, line, version) = removed_component
                    .as_ref()
                    .filter(|(removed, _, _)| removed == &name)
                    .cloned()
                    .unwrap_or((name.clone(), String::new(), String::new()));
                recipe::load_package_component_target_for_remove(
                    &repo.resources.packages_root,
                    &repo.packages,
                    &catalog,
                    &repo.declarations,
                    &product,
                    &repo.product_package_id,
                    &product_name,
                    &series,
                    &product.version,
                    &name,
                    &line,
                    &version,
                    &metas,
                    &platform,
                )?
                .ok_or_else(|| anyhow!("未知组件 component:{name}"))?
            };
            reg.targets
                .entry(component.id())
                .or_insert_with(|| component.clone());

            // 方案里已经从 project / selected 移除了；组件依赖闭包仍按剩余组件展开，
            // state 只保存剩余显式组件。
            let persist = scheme_names(&project, &raw, Some(&name));
            let (_, sel) = scheme_selection(
                &mut reg,
                &project,
                &bundle,
                &series,
                &cli_sel,
                &preset_sel,
                &raw,
                Some(&name),
            )?;
            let features = reg_features(&reg, &sel);
            let order = plan::resolve(&reg, &product_id, &sel, &features, &dep_defaults)?;
            // remove 已经得到最终闭包：闭包外的显式线不再有语义意义。
            // 必须在生成 Scheme 之前收窄，marker 里的指纹/命令才和 state 一致。
            project
                .component_bindings
                .extend(pin_component_lines(&cli_pins));
            project.bindings.extend(pin_dep_lines(&cli_pins));
            let desired_components: BTreeSet<String> = order
                .iter()
                .filter(|t| t.kind == Kind::Component)
                .map(|t| t.name.clone())
                .collect();
            let desired_deps: BTreeSet<String> = order
                .iter()
                .filter(|t| t.kind == Kind::Dep)
                .map(|t| t.name.clone())
                .collect();
            project.prune_bindings(&desired_components, &desired_deps);
            let mut scheme = marker::Scheme::new(
                &target_name,
                &series,
                &sel,
                &project.component_bindings,
                &project.bindings,
                &project.sections,
                &selected_thread_safety,
                &selected_configure,
                &resolved_inputs,
                &project.features,
            );
            scheme
                .command
                .push_str(&format!(" --platform-bundle {}", selected_platform.name));
            append_strip_flags(
                &mut scheme.command,
                &product_strip,
                &build_environment_strip,
            );
            append_lto_flags(
                &mut scheme.command,
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            );
            append_runtime_lib_flags(&mut scheme.command, &project.runtime_libs);

            let tree_version = project.installed_version.clone();
            let tree = marker::tree_path(&cli.root, &target_name, &tree_version);
            let site = if tree_version.is_empty() {
                marker::Site::Absent
            } else {
                marker::site(&cli.root, &target_name, &tree_version)
            };
            let mut rebuilt = false;
            let mut stale_artifacts: Vec<String> = Vec::new();
            match &site {
                marker::Site::Complete(installed) => {
                    let removal = manage::remove_plan(&reg, &component, installed, &tree, force)?;
                    if removal.fold {
                        stale_artifacts = removal.facts.artifacts.clone();
                        let tree_display = layout::display_path(
                            &cli.root,
                            &layout::tree_path(&cli.root, &target_name, &tree_version),
                        );
                        let warning = manage::rebuild_warning(
                            &product,
                            &name,
                            &removal.facts.mode,
                            &tree_display,
                        );
                        if !force {
                            if !manage::interactive() {
                                bail!("{warning}\n\n非交互环境用 --force 确认重编");
                            }
                            println!("{warning}");
                            if !manage::confirm("继续？")? {
                                bail!("已取消；确认重编就再跑一次并回答 y，或用 --force");
                            }
                        }
                        invalidate_marker(&cli.root, &target_name, &tree_version)?;
                        rebuilt = true;
                    } else {
                        invalidate_marker(&cli.root, &target_name, &tree_version)?;
                        let deleted = manage::apply(
                            &cli.root,
                            &tree,
                            &removal,
                            product.profile.backup.as_ref(),
                            backup,
                        )?;
                        if deleted.is_empty() {
                            println!(
                                "已移除 {name}（{}），磁盘上没有可删的文件",
                                removal.facts.mode
                            );
                        } else {
                            println!(
                                "已移除 {name}（{}），删掉 {} 个文件：",
                                removal.facts.mode,
                                deleted.len()
                            );
                            for item in &deleted {
                                println!("  {item}");
                            }
                        }
                    }
                }
                _ => println!("这个版本没有装完，只更新方案"),
            }

            let resolved = resolve_linker(
                &linker_table,
                &linker_request,
                &reg,
                rebuilt && buildenv::in_container() && !download.offline && !download.downloads,
            )?;
            linker::check_flows(&resolved, &order)?;
            let probe = resolved.probe();
            let compiler_res = resolve_compiler(
                &compiler_table,
                &compiler_request,
                &reg,
                rebuilt && buildenv::in_container() && !download.offline && !download.downloads,
                &order,
            )?;
            let binutils = compiler_res
                .selected()
                .map(|selected| selected.binutils.as_str());
            let product_strip = product_strip.with_tool(binutils);
            let build_environment_strip = build_environment_strip.with_tool(binutils);
            let selected_compiler = compiler_res.selected();
            if let Some(family) = redeclare_compiler(&compiler_res, &declared_compiler) {
                return Ok(RunOutcome::RedeclareCompiler(family));
            }
            if let Some(message) = compiler_lto_unavailable_message(
                &reg,
                &compiler_res,
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            ) {
                bail!("{message}");
            }
            if let Some(selected) = selected_compiler {
                scheme
                    .command
                    .push_str(&format!(" --toolchain {}", selected.family));
                project.compiler = Some(compiler::CompilerState::from(selected));
            }
            if let Some(message) = linker_missing_message(&reg, &resolved) {
                bail!("{message}");
            }
            let product_lto = lto::activate_product(
                &lto_table,
                &product_lto_policy,
                reg.product_any()?,
                &resolved,
                selected_compiler,
            )?;
            let build_environment_lto = lto::activate_build_environment(
                &lto_table,
                &build_environment_lto_policy,
                &resolved,
                selected_compiler,
            )?;

            if rebuilt {
                let prepared = prepare_order(
                    &reg,
                    &sel,
                    order.clone(),
                    &cli.root,
                    &project,
                    lock,
                    !download.downloads,
                    !download.downloads,
                    buildenv::in_container() && !download.offline && !download.downloads,
                    goruntime,
                    resolved.clone(),
                    probe.clone(),
                    product_lto.clone(),
                    build_environment_lto.clone(),
                    &compiler_res,
                    &install_tools,
                    &ccwrap_defaults,
                )?;
                let build_features =
                    plan::with_dep_defaults(&reg, &prepared.order, &features, &dep_defaults)?;
                let build_key = buildenv::signature_key(&project);
                let build_opts = build::Options {
                    root: &cli.root,
                    target: &identity,
                    ui: download.ui,
                    parallel,
                    nodes,
                    scheme: &scheme,
                    tools: &prepared.tools,
                    toolchain: prepared.toolchain.resolved.as_ref(),
                    compiler: prepared.compiler.as_ref(),
                    linker: Some(&prepared.linker),
                    backup,
                    build: &build_key,
                    goproxy: goproxy.as_deref(),
                    gocache,
                    goruntime,
                    static_link: static_intent,
                    dependency_layout,
                    dep_variants: &dep_variants,
                    build_environment_strip: build_environment_strip.clone(),
                    product_strip: product_strip.clone(),
                    product_lto: product_lto.clone(),
                    build_environment_lto: build_environment_lto.clone(),
                    ccwrap: ccwrap_defaults.clone(),
                    ccwrap_audit: config.ccwrap_audit,
                    jobserver: jobserver_rules.clone(),
                    root_dep: None,
                };
                let dep_plan = if download.downloads {
                    None
                } else {
                    Some(build::plan(
                        &reg,
                        &prepared.order,
                        &sel,
                        &build_features,
                        &build_opts,
                    )?)
                };
                if !fetch_sources(
                    &cli.root,
                    &reg,
                    &target_name,
                    &prepared.order,
                    &download,
                    dep_plan.as_ref(),
                    config,
                )? {
                    build::run(
                        &reg,
                        &prepared.order,
                        &sel,
                        &build_features,
                        &build_opts,
                        dep_plan
                            .as_ref()
                            .expect("非 --downloads 一定先做过复用判定"),
                    )?;
                    project.set_tools(&prepared.tools);
                    let deleted = manage::delete_stale_artifacts(&tree, &stale_artifacts)?;
                    if !deleted.is_empty() {
                        println!("已删除旧产物 {} 个：", deleted.len());
                        for item in &deleted {
                            println!("  {item}");
                        }
                    }
                }
            }

            if rebuilt {
                project.installed_version = version.clone();
                project.set_installed_all();
            }
            project.sync_selection(&reg, &sel, &persist)?;
            if rebuilt {
                let build_features =
                    plan::with_dep_defaults(&reg, &order, &features, &dep_defaults)?;
                let requests = build::variant_requests(
                    &reg,
                    &sel,
                    &build_features,
                    &order,
                    variant::main_variant(static_intent),
                    &dep_variants,
                )?;
                project.set_deps(&order, &features, &requests, &sel.dep_intents);
            } else {
                // 不重编时不要按当前 catalog 重写版本：记录的是上次真正编过的补丁。
                project.prune_deps(&order, &features);
            }
            project.strip = Some(crate::strip::StripState::from_configs(
                &product_strip,
                &build_environment_strip,
            ));
            project.lto = Some(lto::LtoState::from_enabled(
                product_lto_policy.enabled,
                build_environment_lto_policy.enabled,
            ));
            project.save(&state_file)?;

            // 动态组件删完不用重编，标记里的组件和方案指纹跟着改。
            if let marker::Site::Complete(installed) = &site
                && !rebuilt
            {
                let mut record = installed.clone();
                record.components.retain(|item| item.name != name);
                record.scheme = scheme.digest.clone();
                record.resolution = marker::resolution_digest(
                    &version,
                    &build::resolution_nodes(
                        &reg,
                        &sel,
                        &plan::with_dep_defaults(&reg, &order, &features, &dep_defaults)?,
                        &order,
                    )?,
                );
                record.inputs = marker::inputs_digest_with_linker(
                    &order,
                    &sel,
                    &buildenv::signature_key(&project),
                    goruntime,
                    gocache,
                    Some(&resolved),
                    dependency_layout,
                    &layout::opt_dir(&cli.root),
                    &dep_variants,
                    &product_strip,
                    &product_lto.identity_text(),
                    &compiler_res
                        .selected()
                        .map(|selected| selected.identity_text())
                        .unwrap_or_default(),
                );
                record.scheme_cmd = scheme.command.clone();
                marker::write(&cli.root, &target_name, &tree_version, &record)?;
            }
            println!("已移除组件 {name}");
            println!("已写入 {}", state_file.display());
        }
    }
    Ok(RunOutcome::Done)
}

/// 解析显式选择的编译器族；容器里缺命令时按宿主提示装包后重试。
fn resolve_compiler(
    table: &compiler::Table,
    request: &compiler::Request,
    reg: &Registry,
    auto_install: bool,
    nodes: &[&Target],
) -> Result<compiler::Resolved> {
    let reject = |selected: &compiler::Selected| compiler::conflict_reason(nodes, selected);
    let mut auto = auto_install;
    loop {
        let resolved = compiler::resolve_with(table, request, &reject)?;
        if !auto {
            return Ok(resolved);
        }
        let compiler::Resolved::Unavailable {
            missing, blocked, ..
        } = &resolved
        else {
            return Ok(resolved);
        };
        if missing.is_empty() {
            return Ok(resolved);
        }
        let Some(report) = reg
            .host
            .report(missing, &[], BTreeMap::new(), blocked.clone())
        else {
            return Ok(resolved);
        };
        buildenv::install_missing(&report)?;
        auto = false;
    }
}

/// 显式选择的编译器不可用时，汇总缺失命令、探测失败和候选说明。
fn compiler_failure_details(reg: &Registry, compiler_res: &compiler::Resolved) -> String {
    let mut parts: Vec<String> = Vec::new();
    let missing = compiler_res.missing();
    if !missing.is_empty() {
        if let Some(report) = reg.host.report(missing, &[], BTreeMap::new(), Vec::new()) {
            parts.push(report.error_message());
        } else {
            parts.push(format!("缺少编译器命令：{}", missing.join(" ")));
        }
    }
    if !compiler_res.blocked().is_empty() {
        let mut text = String::from("编译器探测失败：");
        for reason in compiler_res.blocked() {
            text.push_str(&format!("\n  {reason}"));
        }
        parts.push(text);
    }
    if !compiler_res.notes().is_empty() {
        let mut text = String::from("候选编译器不可用：");
        for note in compiler_res.notes() {
            text.push_str(&format!("\n  {note}"));
        }
        parts.push(text);
    }
    if parts.is_empty() {
        parts.push("没有可用的编译器候选".to_owned());
    }
    parts.join("\n")
}

/// 显式编译器不可用且要启用 LTO 时，不能吞掉缺失/探测失败原因。
/// recipe 的 `ctx["compiler"]` 按首选族求值；Bundle 回退选中别的族时返回实际族，
/// 由调用方按它重新求值，不用一个族的声明去构建另一个族。
fn redeclare_compiler(resolved: &compiler::Resolved, declared: &str) -> Option<String> {
    resolved
        .selected()
        .filter(|selected| selected.family != declared)
        .map(|selected| selected.family.clone())
}

fn compiler_lto_unavailable_message(
    reg: &Registry,
    compiler_res: &compiler::Resolved,
    product_lto: bool,
    build_environment_lto: bool,
) -> Option<String> {
    if !matches!(compiler_res, compiler::Resolved::Unavailable { .. }) {
        return None;
    }
    if !(product_lto || build_environment_lto) {
        return None;
    }
    // 缺的是编译器命令：报缺命令和安装方法，不是 LTO 的问题，不提示关 LTO。
    let missing = compiler_res.missing();
    if !missing.is_empty()
        && let Some(report) = reg.host.report(missing, &[], BTreeMap::new(), Vec::new())
    {
        return Some(report.error_message());
    }
    let mut disable = Vec::new();
    if product_lto {
        disable.push("--no-lto");
    }
    if build_environment_lto {
        disable.push("--no-lto-build-environment");
    }
    Some(format!(
        "选定编译器当前不可用，无法启用 LTO：\n{}\n请先准备编译器，或加 {} 关闭对应作用域的 LTO",
        compiler_failure_details(reg, compiler_res),
        disable.join(" ")
    ))
}

/// 选中编译器族自带的 Linker（`[compilers.<族>] linker`）；没声明时为 None。
fn toolchain_linker<'a>(table: &'a compiler::Table, family: &str) -> Option<&'a str> {
    table
        .families
        .get(family)
        .and_then(|entry| entry.linker.as_deref())
}

/// 选中的 Linker 缺可执行文件时，先报缺命令和安装方法（宿主 `sudo dnf install lld` 等）；
/// 不让后面的 LTO 校验把它说成「指定 --linker 或关闭 LTO」。
fn linker_missing_message(reg: &Registry, resolved: &linker::Resolved) -> Option<String> {
    let linker::Resolved::Unavailable { tried, .. } = resolved else {
        return None;
    };
    let (missing, reasons) = linker::missing(tried);
    if missing.is_empty() {
        return None;
    }
    // 缺可执行文件靠装包解决，不算「不能靠装包解决」；只留平台不支持这类原因。
    let blocked = tried
        .iter()
        .filter(|item| !matches!(item, linker::Tried::Missing { .. }))
        .map(|item| item.reason())
        .collect();
    Some(match reg.host.report(&[], &missing, reasons, blocked) {
        Some(report) => report.error_message(),
        None => format!("宿主缺少 Linker 命令：{}", missing.join(" ")),
    })
}

/// 解析 Linker；容器里整条链都不可用时先装包，再按 §3.2 重新解析一次。
fn resolve_linker(
    table: &linker::Table,
    request: &linker::Request,
    reg: &Registry,
    auto_install: bool,
) -> Result<linker::Resolved> {
    let mut auto = auto_install;
    loop {
        let resolved =
            linker::resolve(table, request, std::env::consts::OS, &crate::tools::on_path);
        if !auto {
            return Ok(resolved);
        }
        let linker::Resolved::Unavailable { tried, .. } = &resolved else {
            return Ok(resolved);
        };
        let (missing, reasons) = linker::missing(tried);
        let Some(report) = reg.host.report(&[], &missing, reasons, Vec::new()) else {
            return Ok(resolved);
        };
        buildenv::install_missing(&report)?;
        auto = false;
    }
}

/// 一次解析的产物：构建顺序、工具、编译器检查、宿主命令提示。
pub struct Prepared<'a> {
    pub order: Vec<&'a Target>,
    pub tools: tools::Resolution,
    pub toolchain: toolchain::Checked,
    /// 本次解析出的 Linker；始终有值，`system` 也不注入。
    pub linker: linker::Resolved,
    /// 探测到的 Linker 可执行文件和版本；只用于 plan 展示。
    pub probe: Option<linker::Probed>,
    /// 显式选择的编译器族；None 表示沿用默认 CC / CXX 行为。
    pub compiler: Option<compiler::Selected>,
    pub host: Option<host_commands::Report>,
    /// 本次生效的 Product LTO 配方与编译器；关闭时 enabled=false。
    pub product_lto: lto::Effective,
    /// 本次生效的 Build Environment LTO 配方与编译器；关闭时 enabled=false。
    pub build_environment_lto: lto::Effective,
}

/// `plan` 输出每个节点的编译器传参方式（和构建时同一个推导）；fold 组件随产品编译，不单列。
fn fill_ccwrap(
    sim: &mut render::Sim,
    reg: &Registry,
    sel: &Selection,
    order: &[&Target],
    defaults: &ccwrap::Defaults,
) -> Result<()> {
    for node in &mut sim.order {
        if node.strategy == "fold" {
            continue;
        }
        if let Some(target) = order.iter().find(|t| t.id() == node.id) {
            node.ccwrap = build::ccwrap_decision(reg, sel, target, defaults)?
                .label()
                .to_owned();
        }
    }
    Ok(())
}

/// 解析整条构建顺序的工具，并把需要构建的工具节点排到最前面。
///
/// 工具节点只依赖其它工具，所以统一前置是拓扑序；宿主满足的工具不产生节点。
/// 解析始终收集全部缺失项：`strict` 时一次报全，`plan` 只把结果放进 `Sim`。
#[allow(clippy::too_many_arguments)]
fn prepare_order<'a>(
    reg: &'a Registry,
    sel: &Selection,
    order: Vec<&'a Target>,
    root: &Path,
    project: &ProjectState,
    lock: bool,
    check_host: bool,
    strict: bool,
    auto_install: bool,
    goruntime: config::GoRuntime,
    linker: linker::Resolved,
    probe: Option<linker::Probed>,
    product_lto: lto::Effective,
    build_environment_lto: lto::Effective,
    compiler_res: &compiler::Resolved,
    install_tools: &[recipe::ToolSpec],
    ccwrap: &ccwrap::Defaults,
) -> Result<Prepared<'a>> {
    // `lib:` 单独构建依赖时没有产品节点。
    let product = reg.product_any().ok();
    let locked = if lock {
        project.locked_tools()
    } else {
        BTreeMap::new()
    };
    let resolution = tools::resolve(
        &order,
        &tools::Options {
            reg,
            product,
            sel,
            build_root: root,
            locked,
            lock,
            lenient: true,
            goruntime,
            install_tools,
            ccwrap,
        },
    )?;
    let mut full: Vec<&Target> = Vec::new();
    for id in &resolution.tool_ids {
        let node = reg
            .get(id)
            .ok_or_else(|| anyhow!("工具节点 {id} 不在 registry 里"))?;
        full.push(node);
    }
    full.extend(order.iter().copied());
    let toolchain = if !check_host {
        toolchain::Checked::default()
    } else if let Some(selected) = compiler_res.selected() {
        toolchain::check_selected(product, selected)?
    } else {
        // 选中的编译器当前不可用：缺失命令并入宿主提示，不能再探测默认 gcc。
        toolchain::Checked::default()
    };

    // 缺命令用命令名；feature_check 的 need_packages 用它给的键，和缺命令同一条聚合。
    let mut missing: Vec<String> = compiler_res.missing().to_vec();
    // 依赖 / 自建工具自己声明的编译器要求（如 C++ 依赖的 gxx）：只查存在和版本。
    // 构建前还不知道哪些 dep 会命中缓存，所以检查本次闭包里全部 dep。
    if check_host {
        let deps: Vec<&Target> = order
            .iter()
            .copied()
            .filter(|node| node.kind == Kind::Dep)
            .collect();
        let built_tools: Vec<&Target> = full
            .iter()
            .copied()
            .filter(|node| node.kind == Kind::Tool && !node.prebuilt)
            .collect();
        for name in toolchain::check_nodes(product, &deps, &built_tools, compiler_res)? {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
    }
    // 工具节点按宿主默认编译器（CC，缺省 gcc）构建，不跟随显式选择的编译器族；
    // 显式选择时宿主默认编译器可能不存在，要并入缺失清单，而不是在构建期探测失败。
    if check_host && compiler_res.selected().is_some() {
        let host_cc = toolchain::cc_name(product);
        let builds_tool = full
            .iter()
            .any(|node| node.kind == Kind::Tool && !node.prebuilt);
        if builds_tool && !tools::on_path(&host_cc) && !missing.contains(&host_cc) {
            missing.push(host_cc);
        }
    }
    let mut reasons: BTreeMap<String, String> = BTreeMap::new();
    for item in resolution
        .unresolved
        .iter()
        .filter(|item| item.kind.is_missing_command())
    {
        if item.packages.is_empty() {
            missing.push(item.name.clone());
        } else {
            for name in &item.packages {
                if !item.note.is_empty() {
                    reasons.entry(name.clone()).or_insert(item.note.clone());
                }
            }
            missing.extend(item.packages.iter().cloned());
        }
    }
    let mut seen = BTreeSet::new();
    let mut blocked: Vec<String> = resolution
        .unresolved
        .iter()
        .filter(|item| !item.kind.is_missing_command())
        .map(|item| item.reason.clone())
        .filter(|reason| seen.insert(reason.clone()))
        .collect();
    // Linker 的可执行文件并入同一张缺命令报告；system 不探测、不出现。
    if check_host && let linker::Resolved::Unavailable { tried, .. } = &linker {
        let (names, notes) = linker::missing(tried);
        for name in names {
            if !missing.contains(&name) {
                missing.push(name);
            }
        }
        for (name, note) in notes {
            reasons.entry(name).or_insert(note);
        }
        for item in tried {
            let reason = item.reason();
            if seen.insert(reason.clone()) {
                blocked.push(reason);
            }
        }
    }
    for reason in compiler_res.blocked() {
        if seen.insert(reason.clone()) {
            blocked.push(reason.clone());
        }
    }
    for note in compiler_res.notes() {
        if seen.insert(note.clone()) {
            blocked.push(note.clone());
        }
    }
    let host = if check_host {
        reg.host.report(
            &toolchain.missing,
            &missing,
            reasons.clone(),
            blocked.clone(),
        )
    } else {
        None
    };

    if strict && check_host {
        if let Some(report) = &host {
            if auto_install && !report.missing.is_empty() {
                buildenv::install_missing(report)?;
                return prepare_order(
                    reg,
                    sel,
                    order,
                    root,
                    project,
                    lock,
                    check_host,
                    strict,
                    false,
                    goruntime,
                    linker,
                    probe,
                    product_lto,
                    build_environment_lto,
                    compiler_res,
                    install_tools,
                    ccwrap,
                );
            }
            bail!("{}", report.error_message());
        }
        if let Some(reason) = blocked.first() {
            bail!("{reason}");
        }
    }

    Ok(Prepared {
        order: full,
        tools: resolution,
        toolchain,
        linker,
        probe,
        compiler: compiler_res.selected().cloned(),
        host,
        product_lto,
        build_environment_lto,
    })
}

/// 下载并解压；返回 true 表示这次只下载（`--downloads`），不继续编译。
///
/// `plan` 是下载前做的复用判定：命中的依赖不下载、不解压。`--downloads` 永远
/// 不传 plan（它要全量下载源码，供之后离线安装），也不调用 `build::plan`。
fn fetch_sources(
    root: &Path,
    reg: &Registry,
    target_name: &str,
    order: &[&Target],
    download: &DownloadArgs,
    plan: Option<&build::DepPlan>,
    config: &config::Config,
) -> Result<bool> {
    let cache = layout::downloads_dir(root);
    let product = reg.product_any().ok();
    let sources = sources::collect(product, target_name, order, root, &cache, plan)?;
    // native / provider 可以共用同一个源码包：下载按 archive 去重，解压各做一次。
    let mut downloads = Vec::new();
    let mut seen = BTreeSet::new();
    for source in &sources {
        if seen.insert(source.archive.clone()) {
            downloads.push(source.clone());
        }
    }
    // 下载复用判定只在正常安装里生效；`--downloads` 保持全量。
    let reuse_archives = match plan.filter(|_| !download.downloads) {
        Some(plan) => {
            // 一个 dep 的所有变体都可复用时，源码才不用再下载。
            let ready = |name: &str| {
                plan.requests().get(name).is_some_and(|items| {
                    !items.is_empty() && items.keys().all(|variant| plan.is_ready(name, *variant))
                })
            };
            let mut by_archive: BTreeMap<&Path, Vec<&phprt_source::Source>> = BTreeMap::new();
            for source in &sources {
                by_archive
                    .entry(source.archive.as_path())
                    .or_default()
                    .push(source);
            }
            // 一个 archive 的所有节点都复用才跳过；provider / 共享源码段里有
            // 任一节点要重建，这个包就还得下载。
            by_archive
                .into_iter()
                .filter(|(_, group)| {
                    group
                        .iter()
                        .all(|source| source.label == "deps" && ready(&source.name))
                })
                .map(|(archive, _)| archive.to_path_buf())
                .collect()
        }
        None => Default::default(),
    };
    let options = phprt_download::Options {
        jobs: download.download_jobs,
        host_jobs: download.download_host_jobs,
        connections: download.connections,
        timeout: download.timeout,
        proxy: download.proxy.clone(),
        github_proxy: config.github_proxy()?,
        offline: download.offline,
        ui: download.ui,
        reuse: reuse_archives,
    };
    phprt_download::run(&downloads, &cache, &options)?;

    if download.downloads {
        println!();
        println!("源码已下载到 {}（未解压）", cache.display());
        return Ok(true);
    }

    // 产品、组件和工具的源码在这里统一解压；依赖源码在各依赖的 dep 锁内按会话解压。
    let non_dep: Vec<phprt_source::Source> = sources
        .into_iter()
        .filter(|source| source.label != "deps")
        .collect();
    phprt_extract::run(&non_dep, &BTreeSet::new(), download.ui)?;
    Ok(false)
}

/// `install` 的位置参数：一个产品，后面可以再跟一份完整方案列表。
fn install_target(target: &[String]) -> Result<(String, Option<String>)> {
    match target {
        [one] => Ok((one.clone(), None)),
        [one, list] => {
            // `install php@8.5 nginx@1.29` 仍然是“多个产品”而不是方案列表。
            if list.contains('@') && !list.contains('=') && !list.contains(':') {
                bail!(
                    "install 只接受一个产品，例如 phprt install php@8.5；\
                     多个产品请分多条命令"
                );
            }
            Ok((one.clone(), Some(list.clone())))
        }
        [] => bail!("install 需要指定一个产品，例如 phprt install php@8.5"),
        _ => bail!("install 最多接一个产品和一个方案列表，例如 phprt install php@8.5 'swoole'"),
    }
}

fn path_value(value: &str) -> std::result::Result<PathBuf, String> {
    Ok(PathBuf::from(value))
}

/// `--internal-dir` / `--build-dir`：命令行优先于 phprt.toml，空值按未指定处理。
fn effective_dir(
    given: Option<&Path>,
    configured: &str,
    default: &str,
    key: &str,
) -> Result<String> {
    let raw = match given {
        Some(path) if !path.as_os_str().is_empty() => path.to_string_lossy().into_owned(),
        _ => configured.to_owned(),
    };
    Ok(config::dir_value(key, &raw)?.unwrap_or_else(|| default.to_owned()))
}

/// 全局模式的目录：命令行 > phprt.toml > 默认；相对路径按 `$HOME` 解析。
fn effective_global_dir(
    given: Option<&Path>,
    configured: &str,
    default: &str,
    key: &str,
) -> Result<String> {
    let raw = match given {
        Some(path) if !path.as_os_str().is_empty() => path.to_string_lossy().into_owned(),
        _ => configured.to_owned(),
    };
    let value = config::dir_value(key, &raw)?.unwrap_or_else(|| default.to_owned());
    Ok(layout::resolve_home(&value)?.display().to_string())
}

/// 下载目录：命令行 > phprt.toml > 模式默认。
/// 本地默认 `<internal>/downloads`（返回 None，让 layout 用默认），全局默认 `~/phprtdownloads`。
/// 相对路径：本地按项目根，全局按 `$HOME`。
fn effective_download_dir(
    given: Option<&Path>,
    configured: Option<&str>,
    root: &Path,
    global: bool,
) -> Result<Option<PathBuf>> {
    let raw = match given {
        Some(path) if !path.as_os_str().is_empty() => path.to_string_lossy().into_owned(),
        _ => configured.unwrap_or("").to_owned(),
    };
    let value = config::dir_value("download_dir", &raw)?;
    match (value, global) {
        (Some(value), true) => Ok(Some(layout::resolve_home(&value)?)),
        (Some(value), false) => Ok(Some(layout::resolve(root, &value))),
        (None, true) => Ok(Some(layout::resolve_home("~/phprtdownloads")?)),
        (None, false) => Ok(None),
    }
}

/// `--backup-dir`：空表示用产品 recipe 的默认位置。
fn effective_dir_opt(
    given: Option<&Path>,
    configured: &Option<String>,
    key: &str,
) -> Result<Option<String>> {
    let raw = match given {
        Some(path) if !path.as_os_str().is_empty() => path.to_string_lossy().into_owned(),
        _ => configured.clone().unwrap_or_default(),
    };
    config::dir_value(key, &raw)
}

/// 配置文件路径：`-c/--config` 优先，否则用 `<root>/phprt.toml`。
fn effective_config(cli: &Cli) -> PathBuf {
    match &cli.config {
        Some(path) if !path.as_os_str().is_empty() => path.clone(),
        _ => cli.root.join(config::FILE_NAME),
    }
}

/// 示例命令的前缀：全局模式带上 `--global --prefix`。
fn command_prefix(cli: &Cli) -> String {
    match &cli.prefix {
        Some(prefix) if cli.global => {
            format!("phprt --global --prefix {}", prefix.display())
        }
        _ => "phprt".to_owned(),
    }
}

/// 同时构建的节点数：命令行 `--nodes` 优先，其次 `phprt.toml` 的 `nodes`；都没写为 None（自动）。
fn effective_nodes(given: Option<usize>, config: &config::Config) -> Result<Option<usize>> {
    match given {
        Some(0) => bail!("--nodes 至少为 1"),
        Some(n) => Ok(Some(n)),
        None => config.nodes(),
    }
}

/// 编译并发数：命令行 `--parallel` 优先，其次 `phprt.toml` 的 `parallel`，最后 CPU 数 - 1。
fn effective_parallel(given: Option<usize>, config: &config::Config) -> Result<usize> {
    match given {
        Some(0) => bail!("--parallel 至少为 1"),
        Some(n) => Ok(n),
        None => config.parallel(),
    }
}

/// 资源根目录：命令行 `--resources` > `phprt.toml` 的 `resources` > 自动查找。
fn effective_resources_with(
    given: Option<&Path>,
    root: &Path,
    config: &config::Config,
    exe: Option<&Path>,
) -> Result<PathBuf> {
    if let Some(path) = given
        && !path.as_os_str().is_empty()
    {
        ensure_resources_dir(path, "--resources")?;
        return Ok(path.to_path_buf());
    }
    if let Some(path) = config.resources_path() {
        let path = if path.is_absolute() {
            path
        } else {
            root.join(path)
        };
        ensure_resources_dir(&path, "phprt.toml 的 resources")?;
        return Ok(path);
    }
    effective_resources(root, exe)
}

fn ensure_resources_dir(path: &Path, source: &str) -> Result<()> {
    if path.join("packages").is_dir() && path.join("bundles").is_dir() {
        Ok(())
    } else {
        bail!(
            "{} 指向的目录 {} 缺少 packages/ 或 bundles/",
            source,
            path.display()
        )
    }
}

/// 默认资源根目录的优先级：`<root>` > 可执行文件所在目录；候选必须含 `packages/`。
fn effective_resources(root: &Path, exe: Option<&Path>) -> Result<PathBuf> {
    let mut candidates = vec![root.to_path_buf()];
    if let Some(dir) = exe.and_then(Path::parent)
        && dir != root
    {
        candidates.push(dir.to_path_buf());
    }
    for candidate in &candidates {
        if candidate.join("packages").is_dir() {
            return Ok(candidate.clone());
        }
    }
    let tried = candidates
        .iter()
        .map(|path| format!("  {}", path.display()))
        .collect::<Vec<_>>()
        .join("\n");
    bail!(
        "找不到资源目录：以下候选都没有 packages/：\n{tried}\n请在仓库根目录运行，或把 phprt 与 packages/、bundles/ 放在同一目录"
    );
}

fn single_target(target: &[String], command: &str) -> Result<String> {
    match target {
        [one] => Ok(one.clone()),
        [] => bail!("{command} 需要指定一个产品，例如 phprt {command} php@8.5"),
        _ => bail!(
            "{command} 只接受一个产品，例如 phprt {command} php@8.5；\
             多个产品请分多条命令"
        ),
    }
}

/// 打印路径时优先去掉项目根前缀；全局模式保留绝对路径。
fn relative(root: &Path, path: &Path) -> String {
    layout::display_path(root, path)
}

fn split_target(spec: &str) -> Result<(String, String)> {
    let (product, series) = spec
        .split_once('@')
        .ok_or_else(|| anyhow!("目标要写成 产品@系列，例如 php@8.5；实际是 {spec}"))?;
    if product.is_empty() || series.is_empty() {
        bail!("目标要写成 产品@系列，例如 php@8.5；实际是 {spec}");
    }
    Ok((product.to_owned(), series.to_owned()))
}

fn available_products(metas: &[RecipeMeta], product: &str) -> String {
    let mut out: Vec<String> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Product && meta.name == product)
        .filter_map(|meta| meta.series.clone())
        .collect();
    out.sort();
    if out.is_empty() {
        "无".to_owned()
    } else {
        out.join(", ")
    }
}

fn compare_series(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) => {
                let ord = match (l.parse::<u64>(), r.parse::<u64>()) {
                    (Ok(l), Ok(r)) => l.cmp(&r),
                    _ => l.cmp(r),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (None, None) => return Ordering::Equal,
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
        }
    }
}

fn print_available_bundles(
    resources_root: &Path,
    product: Option<&str>,
    series: Option<&str>,
) -> Result<()> {
    let resources = package::Resources::discover(resources_root)?;
    let (packages, _) = resources.load()?;
    let index = bundle::ProductBundleIndex::load(&resources.root, &packages)?;
    let platform_index = bundle::PlatformBundleIndex::load(&resources.root)?;
    let mut rows: Vec<_> = index
        .entries
        .iter()
        .filter(|entry| product.is_none_or(|product| entry.product == product))
        .filter(|entry| series.is_none_or(|series| entry.series == series))
        .collect();
    rows.sort_by(|a, b| {
        a.product
            .cmp(&b.product)
            .then_with(|| compare_series(&b.series, &a.series))
            .then_with(|| (a.tag != "default").cmp(&(b.tag != "default")))
            .then_with(|| a.target_name.cmp(&b.target_name))
            .then_with(|| a.package_name.cmp(&b.package_name))
    });
    let mut current: Option<&str> = None;
    for entry in rows {
        if current != Some(entry.product.as_str()) {
            if current.is_some() {
                println!();
            }
            println!("{}", entry.product);
            current = Some(entry.product.as_str());
        }
        println!("{}@{}", entry.target_name, entry.series);
    }
    if product.is_none() && series.is_none() {
        println!();
        println!("platform");
        for entry in &platform_index.entries {
            if entry.default {
                println!("{} (default)", entry.name);
            } else {
                println!("{}", entry.name);
            }
        }
    }
    Ok(())
}

fn print_states(root: &Path) -> Result<()> {
    if let Some(prefix) = layout::global_prefix() {
        let file = prefix.join(".phprt-state.json");
        if !file.is_file() {
            println!(
                "没有已安装的产品（{} 不是 phprt 安装目录）",
                prefix.display()
            );
            return Ok(());
        }
        let state = ProjectState::load(&file)?;
        println!(
            "{:<14} {:<12} {:<12} tree",
            "product", "version", "platform"
        );
        let state_target = if state.target.is_empty() {
            state.product.as_str()
        } else {
            state.target.as_str()
        };
        println!(
            "{:<14} {:<12} {:<12} {}",
            format!("{state_target}@{}", state.series),
            state.installed_version,
            if state.platform_bundle.is_empty() {
                "-"
            } else {
                state.platform_bundle.as_str()
            },
            prefix.display()
        );
        return Ok(());
    }
    let dir = layout::internal_dir(root);
    if !dir.is_dir() {
        println!("没有已安装的产品（{} 不存在）", dir.display());
        return Ok(());
    }
    let mut rows = Vec::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("读不到 {}", dir.display()))? {
        let path = entry?.path();
        if !path.is_dir() || !path.join("state.json").is_file() {
            continue;
        }
        let state = ProjectState::load(&path.join("state.json"))?;
        let target = if state.target.is_empty() {
            state.product
        } else {
            state.target
        };
        rows.push((
            target,
            state.series,
            state.installed_version,
            state.platform_bundle,
            path,
        ));
    }
    rows.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    println!(
        "{:<14} {:<12} {:<12} tree",
        "product", "version", "platform"
    );
    for (product, series, version, platform, path) in rows {
        let root_dir = path.parent().unwrap_or(&path);
        let tree = root_dir
            .join(format!("{product}-{version}"))
            .display()
            .to_string();
        println!(
            "{:<14} {:<12} {:<12} {}",
            format!("{product}@{series}"),
            version,
            if platform.is_empty() { "-" } else { &platform },
            tree
        );
    }
    Ok(())
}

fn pins_from_cli(
    catalog: &Catalog,
    raw: &[RawComponent],
    deps: &[String],
    metas: &[RecipeMeta],
    product: &str,
) -> Result<(lock::CliPins, Vec<lock::DepSpec>)> {
    let mut pins = lock::CliPins::default();
    for component in raw {
        if let Some(version) = &component.version {
            let Some(meta) = metas
                .iter()
                .find(|meta| meta.kind == Kind::Component && meta.name == component.name)
            else {
                bail!("--component 里指定了未知组件 {} 的版本线", component.name);
            };
            if meta.lines.is_empty() {
                if metas
                    .iter()
                    .any(|meta| meta.kind == Kind::Dep && meta.name == component.name)
                {
                    bail!(
                        "component:{} 是内置组件，没有自己的版本线；\
                         依赖库 {} 的版本请用 --dep {}=<线>",
                        component.name,
                        component.name,
                        component.name
                    );
                }
                bail!("component:{} 是内置组件，没有自己的版本线", component.name);
            }
            pins.components.insert(
                component.name.clone(),
                lock::cli_component_pin(catalog, metas, product, &component.name, version)?,
            );
        }
    }
    let dep_specs = lock::parse_dep_specs(deps)?;
    for spec in &dep_specs {
        let name = spec.name.as_str();
        // 只有来源的 spec 可能指向没有 dep recipe 的槽（例如 GreatSQL 的 lz4），
        // 槽是否被消费边引用留到 recipe 加载后按 sources 校验。
        if !spec.needs_pin() && spec.features.is_empty() {
            continue;
        }
        if let Some(meta) = metas
            .iter()
            .find(|meta| meta.kind == Kind::Dep && meta.name == name)
        {
            if meta.is_provider() {
                bail!(
                    "「{name}」是 provider 包，不能直接选择；\
                     请用 --dep {}=provider:{name},version:<线> 通过依赖槽选择",
                    meta.provider_slot().unwrap_or("依赖名")
                );
            }
        } else if !bind::slot_exists(metas, name) {
            bail!("--dep {name} 不是依赖库");
        }
        // feature 名字在 recipe 加载后由 Selection::apply_dep_specs 按真实
        // contract 校验（dep 的 TARGET 是函数，元数据里没有 features）。
        if !spec.needs_pin() {
            continue;
        }
        let pin = lock::pin(catalog, metas, spec)?;
        bind::resolve_choice(catalog, metas, name, &pin.choice)
            .map_err(|err| anyhow::anyhow!("--dep {name}={} 不合法：{err}", spec.render_value()))?;
        if pins.deps.insert(name.to_owned(), pin).is_some() {
            bail!("--dep 里重复指定了 {name}");
        }
    }
    Ok((pins, dep_specs))
}

/// 写回 state 时只存版本线；精确补丁属于一次解析结果，不进 bindings。
fn pin_component_lines(pins: &lock::CliPins) -> BTreeMap<String, bind::SlotChoice> {
    pins.components
        .iter()
        .map(|(name, pin)| (name.clone(), pin.choice.clone()))
        .collect()
}

fn pin_dep_lines(pins: &lock::CliPins) -> BTreeMap<String, bind::SlotChoice> {
    pins.deps
        .iter()
        .map(|(name, pin)| (name.clone(), pin.choice.clone()))
        .collect()
}

fn lock_requested(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Plan { lock, .. }
        | Cmd::Install { lock, .. }
        | Cmd::Add { lock, .. }
        | Cmd::Remove { lock, .. }
        | Cmd::Scheme { lock, .. } => *lock,
        _ => false,
    }
}

fn command_strip_args(cmd: &Cmd) -> StripArgs {
    match cmd {
        Cmd::Plan { strip, .. } | Cmd::Install { strip, .. } | Cmd::Update { strip, .. } => *strip,
        _ => StripArgs::default(),
    }
}

fn command_lto_args(cmd: &Cmd) -> LtoArgs {
    match cmd {
        Cmd::Plan { lto, .. } | Cmd::Install { lto, .. } | Cmd::Update { lto, .. } => *lto,
        _ => LtoArgs::default(),
    }
}

/// 解析两个有效 Strip 策略：已有 state 优先（旧已安装 state 缺失视为关闭），
/// 首次安装使用 Bundle 默认值；CLI 只覆盖 enabled。
fn resolve_strip_policies(
    bundle: &Bundle,
    project: &ProjectState,
    args: StripArgs,
    reset: bool,
) -> Result<(crate::strip::StripConfig, crate::strip::StripConfig)> {
    let state_configs = if reset {
        None
    } else if let Some(strip) = &project.strip {
        Some((
            strip.product.to_config("state.strip.product")?,
            strip
                .build_environment
                .to_config("state.strip.build_environment")?,
        ))
    } else if !project.installed_version.is_empty() {
        Some((
            crate::strip::StripConfig::default(),
            crate::strip::StripConfig::default(),
        ))
    } else {
        None
    };
    let (mut product, mut build_environment) = state_configs.unwrap_or_else(|| {
        (
            bundle.product_strip.clone(),
            bundle.build_environment_strip.clone(),
        )
    });
    if let Some(value) = args.product_override() {
        product.enabled = value;
    }
    if let Some(value) = args.build_environment_override() {
        build_environment.enabled = value;
    }
    product.validate("strip.product")?;
    build_environment.validate("strip.build_environment")?;
    Ok((product, build_environment))
}

/// 直接修改已有安装树前使旧完成标记失效。
fn invalidate_marker(root: &Path, target: &str, version: &str) -> Result<()> {
    let marker_path = marker::marker_path(root, target, version);
    match fs::remove_file(&marker_path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => {
            Err(err).with_context(|| format!("删除旧完成标记 {} 失败", marker_path.display()))
        }
    }
}

fn append_toolchain_arg(command: &mut String, compiler: Option<&compiler::CompilerState>) {
    if let Some(compiler) = compiler
        && !compiler.family.is_empty()
    {
        command.push_str(&format!(" --toolchain {}", compiler.family));
    }
}

/// 重建命令带上 `--runtime-lib`：state 里记的包和线。
///
/// 方案指纹不含运行时库：加 / 删运行时库靠构建输入指纹判出增量重建（`src/marker.rs`
/// inputs 指纹序列化整个节点，含产品节点的 `runtime_libs`，见 `src/recipe.rs` 该字段），
/// 不要求 --reinstall。
fn append_runtime_lib_flags(command: &mut String, libs: &BTreeMap<String, state::RuntimeLibState>) {
    for lib in libs.values() {
        let value = libinstall::render_runtime_lib(
            &lib.package,
            &lib.line,
            &lib.features,
            lib.deps_variant,
        );
        command.push_str(&format!(" --runtime-lib {}", render::shell_quote(&value)));
    }
}

fn append_lto_flags(command: &mut String, product: bool, build_environment: bool) {
    command.push_str(if product { " --lto" } else { " --no-lto" });
    command.push_str(if build_environment {
        " --lto-build-environment"
    } else {
        " --no-lto-build-environment"
    });
}

fn append_strip_flags(
    command: &mut String,
    product: &crate::strip::StripConfig,
    build_environment: &crate::strip::StripConfig,
) {
    command.push_str(if product.enabled {
        " --strip"
    } else {
        " --no-strip"
    });
    command.push_str(if build_environment.enabled {
        " --strip-build-environment"
    } else {
        " --no-strip-build-environment"
    });
}

/// 本次命令是否显式要求静态构建（`--static`）。
fn requested_static(cmd: &Cmd) -> bool {
    match cmd {
        Cmd::Plan { components, .. }
        | Cmd::Install { components, .. }
        | Cmd::Update { components, .. } => components.static_,
        _ => false,
    }
}

/// 导出的重建命令带上静态意向；`--static` 是 CLI 参数，必须出现在命令里。
fn with_static_intent(command: String, static_intent: bool) -> String {
    if static_intent {
        format!("{command} --static")
    } else {
        command
    }
}

/// 把 `--static` 意图展开到组件挂载方式：能 fold 的组件改成 static。
///
/// 只填本次 CLI 没写的 mode，所以显式 `name=mode:shared` 仍然优先。
/// 写进 cli 层而不是直接改最终选择，是为了让意图覆盖 state / bundle 记住的
/// 默认 mode：state 保存的是上次解析结果，不区分“用户显式选的”和“默认推出来的”。
fn expand_static_modes(reg: &Registry, sel: &mut Selection, names: &[String]) -> Result<()> {
    for name in names {
        let component = reg.component(name)?;
        if !component.modes.iter().any(|mode| mode == "static") {
            continue;
        }
        if reg.product_mode(component, "static")?.strategy_kind()? != Strategy::Fold {
            continue;
        }
        let spec = sel.per_component.entry(name.clone()).or_default();
        if spec.mode.is_none() {
            spec.mode = Some("static".to_owned());
        }
    }
    Ok(())
}

/// 需要走 resolver 的命令才生成 EffectivePins；list / scheme / audit 不参与解析。
/// 命令行显式给出的产品输入：输入名 -> 值。
///
/// 目前只有 `--php-path`（输入名 `php_path`）；输入必须先在产品 profile 里声明。
fn cli_inputs(cmd: &Cmd) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    let php_path = match cmd {
        Cmd::Plan { php_path, .. }
        | Cmd::Install { php_path, .. }
        | Cmd::Update { php_path, .. } => php_path.as_ref(),
        _ => None,
    };
    if let Some(path) = php_path {
        out.insert("php_path".to_owned(), path.clone());
    }
    out
}

fn uses_resolver(cmd: &Cmd) -> bool {
    match cmd {
        // 普通 scheme 只导出已保存的方案，不解析；--lock 要先走两遍解析，
        // 才能拿到方案实际选中的 artifact，用来补齐 state 没记录的版本。
        Cmd::Scheme { lock, .. } => *lock,
        _ => matches!(
            cmd,
            Cmd::Graph { .. }
                | Cmd::Plan { .. }
                | Cmd::Build { .. }
                | Cmd::Install { .. }
                | Cmd::Update { .. }
                | Cmd::Add { .. }
                | Cmd::Remove { .. }
        ),
    }
}

/// 产品补丁：显式写补丁 > update 跟 catalog；其他情况沿用 state.installed_version。
#[allow(clippy::too_many_arguments)]
fn select_product_patch(
    metas: &[RecipeMeta],
    catalog: &Catalog,
    product: &str,
    series: &str,
    requested: &str,
    explicit_patch: bool,
    installed: &str,
    update: bool,
) -> Result<String> {
    // catalog 没有产品段：版本由 recipe 决定，也没有旧补丁要在 catalog 里核对。
    if catalog.lines(product).is_none() {
        return recipe::product_version(metas, catalog, product, series, requested);
    }
    if explicit_patch || update || installed.is_empty() {
        return catalog.product_version_for(product, series, requested);
    }
    catalog
        .product_version_for(product, series, installed)
        .map_err(|_| {
            let versions: Vec<&str> = catalog
                .lines(product)
                .and_then(|lines| lines.get(series))
                .map(|artifacts| {
                    artifacts
                        .iter()
                        .map(|artifact| artifact.version.as_str())
                        .collect()
                })
                .unwrap_or_default();
            anyhow!(
                "state 里的 {product} {installed} 不在 catalog（{series} 线可用：{}）；\
                 用 phprt update {product}@{series} 升级，或在 catalog 里保留旧补丁",
                versions.join(", ")
            )
        })
}

/// 上游补丁检查只对这几条命令开放。
fn patch_kind(cmd: &Cmd) -> Option<patch_check::Kind> {
    match cmd {
        Cmd::Install { .. } => Some(patch_check::Kind::Install),
        Cmd::Update { .. } => Some(patch_check::Kind::Update),
        Cmd::Add { .. } => Some(patch_check::Kind::Add),
        Cmd::Remove { .. } => Some(patch_check::Kind::Remove),
        _ => None,
    }
}

/// `install` 这次会不会真的下载或构建；不会时不查上游补丁。
#[allow(clippy::too_many_arguments)]
fn install_would_build(
    project: &ProjectState,
    product: &str,
    version: &str,
    order: &[&Target],
    sel: &Selection,
    components: &ComponentArgs,
    domain_args: &DomainArgs,
    scheme_list: &Option<String>,
    downloads: bool,
    force: bool,
) -> bool {
    if downloads
        || force
        || project.installed_version.is_empty()
        || version != project.installed_version
        || scheme_list.is_some()
        || !components.component.is_empty()
        || !components.dep.is_empty()
        || !components.disable_default_component.is_empty()
        || !domain_args.sapi.is_empty()
        || domain_args.thread_safety.is_some()
        || !domain_args.configure.is_empty()
    {
        return true;
    }
    for (name, spec) in &sel.per_component {
        let Some(state) = project.components.get(name) else {
            return true;
        };
        if let Some(mode) = &spec.mode
            && mode != &state.mode
        {
            return true;
        }
        if let Some(expr) = &spec.feature_expr {
            if expr.to_tokens() != state.features {
                return true;
            }
        } else if let Some(features) = &spec.features {
            let selected: Vec<String> = features.iter().cloned().collect();
            if selected != state.features {
                return true;
            }
        }
        if !spec.deps.is_empty() && spec.deps != state.deps {
            return true;
        }
    }
    for &target in order {
        if target.kind == Kind::Tool || target.version.is_empty() {
            continue;
        }
        let state_version = if target.kind == Kind::Product && target.name == product {
            Some(project.installed_version.as_str())
        } else if let Some(state) = project.components.get(&target.name) {
            Some(state.version.as_str())
        } else {
            project
                .deps
                .get(&target.name)
                .map(|state| state.version.as_str())
        };
        match state_version {
            Some(state_version) if state_version == target.version => {}
            _ => return true,
        }
    }
    false
}

fn remove_needs_rebuild(
    reg: &Registry,
    name: &str,
    root: &Path,
    product: &str,
    installed_version: &str,
) -> Result<bool> {
    if installed_version.is_empty() {
        return Ok(false);
    }
    let marker::Site::Complete(installed) = marker::site(root, product, installed_version) else {
        return Ok(false);
    };
    let Some(facts) = installed.component(name) else {
        return Ok(false);
    };
    if facts.mode.is_empty() {
        return Ok(false);
    }
    let component = reg.component(name)?;
    Ok(reg.product_mode(component, &facts.mode)?.strategy_kind()? == Strategy::Fold)
}

/// 当前闭包里需要检查上游补丁的主线：有 catalog 条目、绑定了线。
fn patch_items(
    order: &[&Target],
    catalog: &Catalog,
    project: &ProjectState,
    product: &str,
    series: &str,
    bundle: &Bundle,
) -> Vec<patch_check::Item> {
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    // 产品排第一，后面按构建顺序；进度行和提示清单都更容易读。
    let mut ordered: Vec<&Target> = order.to_vec();
    ordered.sort_by_key(|target| match target.kind {
        Kind::Product => 0,
        Kind::Dep => 1,
        _ => 2,
    });
    for target in ordered {
        if target.kind == Kind::Tool {
            continue;
        }
        let section = target.catalog_key();
        let Some(lines) = catalog.lines(section) else {
            continue;
        };
        let line = if target.name == product {
            series.to_owned()
        } else {
            target.line.clone()
        };
        if line.is_empty() || !lines.contains_key(&line) {
            continue;
        }
        // 同一个组件可能同时以 dep 和 bundled 组件出现（zlib、openssl），只取一次；
        // dep 节点排在组件前面，检查的是真正的源码包。
        if !seen.insert(target.name.clone()) {
            continue;
        }
        let Some(artifact) = catalog.get(section, &line) else {
            continue;
        };
        // Bundle pin 固定的组件 / 依赖在用户命令里跳过主线补丁检查：不查询、
        // 不写 source.toml，直接使用 pin 的补丁版本。
        let pinned = match target.kind {
            Kind::Component => bundle.component_pinned_version(&target.name, &line),
            Kind::Dep => bundle.dep_pinned_version(&target.name, &line),
            _ => None,
        };
        if pinned.is_some() {
            continue;
        }
        let installed = match target.kind {
            Kind::Product => project.installed_version.clone(),
            Kind::Dep => project
                .deps
                .get(&target.name)
                .map(|state| state.version.clone())
                .unwrap_or_default(),
            Kind::Component => project
                .components
                .get(&target.name)
                .filter(|state| state.installed)
                .map(|state| state.version.clone())
                .unwrap_or_default(),
            Kind::Tool => String::new(),
        };
        items.push(patch_check::Item {
            name: section.to_owned(),
            package: target.package.clone(),
            line,
            installed,
            local: artifact.version.clone(),
        });
    }
    items
}

/// 组件依赖闭包：把组件 needs / 选中 feature needs 里的组件目标补进方案。
///
/// 返回依赖在前的组件顺序和一个包含所有闭包成员 spec 的选择。
/// 只在显式方案之外补隐式依赖；state 仍由调用方按显式名字同步。
fn expand_component_closure(
    reg: &crate::recipe::Registry,
    project: &state::ProjectState,
    cli_sel: &recipe::Selection,
    preset_sel: &recipe::Selection,
    names: &[String],
    sel: &recipe::Selection,
) -> Result<(Vec<String>, recipe::Selection)> {
    let mut names = names.to_vec();
    let mut sel = sel.clone();
    loop {
        let mut added: Vec<String> = Vec::new();
        let product = reg.product_any()?;
        for need in crate::behavior::effective_component_needs(product, Some(&sel), None) {
            if !names.contains(&need) && !added.contains(&need) {
                added.push(need);
            }
        }
        for name in &names {
            let component = reg.component(name)?;
            for need in crate::behavior::effective_component_needs(component, Some(&sel), None) {
                if !names.contains(&need) && !added.contains(&need) {
                    added.push(need);
                }
            }
        }
        if added.is_empty() {
            break;
        }
        for name in added {
            let target = reg.component(&name)?;
            if target.product != product.name {
                anyhow::bail!(
                    "component:{name} 属于产品 {}，不能在 {} 的方案里作为组件依赖",
                    target.product,
                    product.name
                );
            }
            let one = effective_selection(
                project,
                reg,
                cli_sel,
                preset_sel,
                std::slice::from_ref(&name),
            )?;
            if let Some(spec) = one.per_component.get(&name) {
                sel.per_component.insert(name.clone(), spec.clone());
            }
            names.push(name);
        }
    }

    // 依赖在前；没有依赖关系的组件保持传入顺序。
    let mut out = Vec::new();
    let mut state: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    for name in &names {
        visit_component(reg, &sel, name, &mut state, &mut stack, &mut out)?;
    }
    Ok((out, sel))
}

fn visit_component(
    reg: &crate::recipe::Registry,
    sel: &recipe::Selection,
    name: &str,
    state: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    out: &mut Vec<String>,
) -> Result<()> {
    match state.get(name).copied().unwrap_or(0) {
        2 => return Ok(()),
        1 => {
            let pos = stack.iter().position(|item| item == name).unwrap_or(0);
            let mut cycle = stack[pos..].to_vec();
            cycle.push(name.to_owned());
            anyhow::bail!("组件依赖成环: {}", cycle.join(" -> "));
        }
        _ => {}
    }
    let component = reg.component(name)?;
    state.insert(name.to_owned(), 1);
    stack.push(name.to_owned());
    for need in crate::behavior::effective_component_needs(component, Some(sel), None) {
        visit_component(reg, sel, &need, state, stack, out)?;
    }
    stack.pop();
    state.insert(name.to_owned(), 2);
    out.push(name.to_owned());
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn scheme_selection(
    reg: &mut crate::recipe::Registry,
    project: &state::ProjectState,
    bundle: &Bundle,
    series: &str,
    cli_sel: &recipe::Selection,
    preset_sel: &recipe::Selection,
    raw: &[RawComponent],
    removed: Option<&str>,
) -> Result<(Vec<String>, recipe::Selection)> {
    let mut names = scheme_names(project, raw, removed);
    let mut preset = preset_sel.clone();
    project.apply_scheme(reg, &names)?;
    let mut sel = effective_selection(project, reg, cli_sel, &preset, &names)?;
    for _ in 0..8 {
        let (expanded, _) = expand_component_closure(reg, project, cli_sel, &preset, &names, &sel)?;
        if expanded == names {
            break;
        }
        names = expanded;
        project.apply_scheme(reg, &names)?;
        preset = bundle::component_defaults(reg, bundle, series, &names)?;
        sel = effective_selection(project, reg, cli_sel, &preset, &names)?;
    }
    crate::recipe::validate_component_forwarding(reg, &names, &mut sel)?;
    Ok((names, sel))
}

fn scheme_names(
    project: &ProjectState,
    raw: &[RawComponent],
    removed: Option<&str>,
) -> Vec<String> {
    let cli_names: Vec<String> = raw.iter().map(|item| item.name.clone()).collect();
    let mut names = project.scheme_with(&cli_names);
    if let Some(removed) = removed {
        names.retain(|name| name != removed);
    }
    names
}

/// 依赖来源的生效值：CLI > State > Bundle > managed。
fn effective_dep_sources(
    bundle: &Bundle,
    project: &ProjectState,
    specs: &[lock::DepSpec],
) -> BTreeMap<String, recipe::DepSource> {
    let mut out: BTreeMap<String, recipe::DepSource> = BTreeMap::new();
    for (slot, source) in &bundle.dep_sources {
        if let Some(source) = recipe::DepSource::parse(source) {
            out.insert(slot.clone(), source);
        }
    }
    for (slot, dep) in &project.deps {
        if let Some(source) = recipe::DepSource::parse(&dep.source) {
            out.insert(slot.clone(), source);
        }
    }
    for spec in specs {
        if let Some(source) = spec.source.as_deref().and_then(recipe::DepSource::parse) {
            out.insert(spec.name.clone(), source);
        }
    }
    out
}

fn dep_sources_json(sources: &BTreeMap<String, recipe::DepSource>) -> serde_json::Value {
    serde_json::Value::Object(
        sources
            .iter()
            .map(|(slot, source)| {
                (
                    slot.clone(),
                    serde_json::Value::String(source.as_str().to_owned()),
                )
            })
            .collect(),
    )
}

/// 解析 `--feature`：逗号分隔、可重复；整条值为空表示清空显式选择。
///
/// 多个参数按顺序合成，后一个在前一个的结果上加减（`-*` 替换）。遇到空值时丢弃它之前
/// 累积的 CLI 表达式，之后的参数重新从空开始；state 的清空由调用方完成。
fn parse_cli_features(raw: &[String]) -> Result<(spec::FeatureExpr, bool)> {
    let mut expr = spec::FeatureExpr::default();
    let mut clear = false;
    for arg in raw {
        if arg.is_empty() {
            clear = true;
            expr = spec::FeatureExpr::default();
            continue;
        }
        let items: Vec<String> = arg.split(',').map(|item| item.trim().to_owned()).collect();
        if items.iter().any(String::is_empty) {
            bail!("--feature {arg:?} 的列表里有空项");
        }
        let next =
            spec::FeatureExpr::parse(&items).map_err(|err| anyhow!("--feature {arg:?}: {err}"))?;
        expr = expr.compose(&next);
    }
    Ok((expr, clear))
}

/// 判断两次选择对同一个组件是否语义相同（忽略 CLI 脏标记等内部字段）。
fn component_spec_equivalent(
    left: Option<&recipe::ComponentSpec>,
    right: Option<&recipe::ComponentSpec>,
) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.mode == right.mode
                && left.features == right.features
                && left.deps == right.deps
                && left.component_deps == right.component_deps
                && left.version == right.version
        }
        _ => false,
    }
}

/// 判断依赖意图是否语义相同（忽略 `explicit_dirty`）。
fn dep_intents_equivalent(
    left: &BTreeMap<String, recipe::DepIntent>,
    right: &BTreeMap<String, recipe::DepIntent>,
) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter().all(|(name, intent)| {
        right.get(name).is_some_and(|other| {
            intent.source == other.source
                && intent.variant == other.variant
                && intent.features == other.features
        })
    })
}

/// 合并 State / CLI / Bundle 选择，并应用组件依赖的 feature 转发。
fn effective_selection(
    project: &state::ProjectState,
    reg: &crate::recipe::Registry,
    cli_sel: &recipe::Selection,
    preset_sel: &recipe::Selection,
    names: &[String],
) -> Result<recipe::Selection> {
    let mut sel = project.effective_selection(reg, cli_sel, preset_sel, names)?;
    crate::recipe::apply_component_forwarding(reg, preset_sel, names, &mut sel)?;
    Ok(sel)
}

fn selection_snapshot(reg: &Registry, sel: &Selection, selected: &[String]) -> String {
    let mut out = format!("selected={selected:?}\n");
    for (name, spec) in &sel.per_component {
        if let Ok(component) = reg.component(name)
            && let Some(features) = sel.features_of(component)
        {
            out.push_str(&format!("{name}={features:?}\n"));
        }
        let _ = spec;
    }
    out
}

fn reg_features(reg: &Registry, sel: &Selection) -> BTreeMap<String, Vec<String>> {
    let mut features = sel.features(reg);
    if let Ok(product) = reg.product_any() {
        // --runtime-lib 值上的 feature:[...] 是根库的用户选择，和 --dep x=feature: 同一层。
        for lib in &product.runtime_libs {
            if lib.features.is_empty() {
                continue;
            }
            let user = crate::spec::FeatureExpr::parse(&lib.features).unwrap_or_default();
            let expr = crate::spec::FeatureExpr::parse(
                features
                    .get(&lib.slot)
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            )
            .unwrap_or_default()
            .compose(&user);
            if expr.is_unset() {
                features.remove(&lib.slot);
            } else {
                features.insert(lib.slot.clone(), expr.to_tokens());
            }
        }
        for (dep, deps) in &product.deps {
            let delta = crate::spec::FeatureExpr::parse(deps).unwrap_or_default();
            let mut expr = crate::spec::FeatureExpr::parse(
                features.get(dep).map(Vec::as_slice).unwrap_or_default(),
            )
            .unwrap_or_default();
            expr.merge_delta(&delta);
            if expr.is_unset() {
                features.remove(dep);
            } else {
                features.insert(dep.clone(), expr.to_tokens());
            }
        }
    }
    features
}

fn plan_root(
    reg: &Registry,
    product_id: &str,
    product: &str,
    series: &str,
    version: &str,
    goal: Option<&str>,
) -> Result<String> {
    let Some(goal) = goal else {
        return Ok(product_id.to_owned());
    };
    if goal == series
        || goal == version
        || goal == product_id
        || goal == format!("{product}@{version}")
    {
        return Ok(product_id.to_owned());
    }
    if let Some(rest) = goal.strip_prefix("product:") {
        if rest == product_id.trim_start_matches("product:")
            || rest == version
            || rest == format!("{product}@{version}")
            || rest == series
        {
            return Ok(product_id.to_owned());
        }
        bail!("当前加载的是 {product}@{series}（{version}），不能 plan product:{rest}");
    }
    reg.resolve_name(goal)
}

/// 命令的 `--type`；没有这个参数的命令按 product。
fn command_type(cmd: &Cmd) -> (Option<&'static str>, TargetType) {
    match cmd {
        Cmd::Show { type_arg, .. } => (Some("show"), type_arg.kind),
        Cmd::Plan { type_arg, .. } => (Some("plan"), type_arg.kind),
        Cmd::Scheme { type_arg, .. } => (Some("scheme"), type_arg.kind),
        Cmd::Install { type_arg, .. } => (Some("install"), type_arg.kind),
        Cmd::Update { type_arg, .. } => (Some("update"), type_arg.kind),
        Cmd::Add { type_arg, .. } => (Some("add"), type_arg.kind),
        Cmd::Remove { type_arg, .. } => (Some("remove"), type_arg.kind),
        _ => (None, TargetType::Product),
    }
}

/// `show` 的运行时库表：只列 `--runtime-lib` 的根库；`path` 是库文件实际所在位置
/// （product-local 是安装树里的运行时库目录，shared-opt 是 opt 条目），没装时为 `-`。
fn print_runtime_libs(
    cli: &Cli,
    reg: &Registry,
    project: &ProjectState,
    target_name: &str,
    layout: config::DependencyLayout,
) {
    if project.runtime_libs.is_empty() {
        return;
    }
    let tree = layout::tree_path(&cli.root, target_name, &project.installed_version);
    let recorded: serde_json::Value = fs::read_to_string(tree.join(".phprt-deps.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let lib_dir = reg
        .product_any()
        .map(|product| product.profile.runtime.lib_dir.clone())
        .unwrap_or_default();
    let mut rows: Vec<(String, String, String)> = Vec::new();
    for (slot, lib) in &project.runtime_libs {
        let version = project
            .deps
            .get(slot)
            .map(|dep| dep.version.clone())
            .filter(|version| !version.is_empty())
            .unwrap_or_else(|| lib.line.clone());
        let path = runtime_lib_path(cli, reg, slot, &recorded, &tree, &lib_dir, layout)
            .map(|path| relative(&cli.root, &path))
            .unwrap_or_else(|| "-".to_owned());
        rows.push((lib.package.clone(), version, path));
    }
    println!();
    println!("{:<16} {:<10} path", "runtime-lib", "version");
    for (name, version, path) in rows {
        println!("{name:<16} {version:<10} {path}");
    }
}

fn runtime_lib_path(
    cli: &Cli,
    reg: &Registry,
    slot: &str,
    recorded: &serde_json::Value,
    tree: &Path,
    lib_dir: &str,
    layout: config::DependencyLayout,
) -> Option<PathBuf> {
    let entry = recorded.get(slot)?.get("shared")?;
    let package = entry.get("package")?.as_str()?;
    let version = entry.get("version")?.as_str()?;
    let build_id = entry.get("build_id")?.as_str()?;
    let prefix = layout::opt_prefix(&layout::opt_dir(&cli.root), package, version, build_id);
    let patterns = reg
        .get(&format!("dep:{slot}"))
        .and_then(|target| target.build.as_ref())
        .map(|flow| flow.artifacts_for("shared"))
        .unwrap_or_default();
    let mut files: Vec<PathBuf> = Vec::new();
    for pattern in &patterns {
        let (dir, glob) = pattern.rsplit_once('/').unwrap_or(("", pattern.as_str()));
        let stem = glob.trim_end_matches('*');
        let Ok(entries) = fs::read_dir(prefix.join(dir)) else {
            continue;
        };
        for item in entries.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with(stem) {
                files.push(prefix.join(dir).join(name));
            }
        }
    }
    files.sort_by_key(|path| path.as_os_str().len());
    let file = files.into_iter().next()?;
    let path = match layout {
        config::DependencyLayout::SharedOpt => file,
        config::DependencyLayout::ProductLocal => tree.join(lib_dir).join(file.file_name()?),
    };
    path.exists().then_some(path)
}

/// `--runtime-lib` 和产品闭包的边界：
/// - 根库的槽已经被产品链接用到时报错，改用 `--dep`；
/// - `--dep <槽>=variant:` 写在只属于运行时库闭包的槽上报错（运行时库闭包固定 shared）。
fn check_runtime_libs(
    reg: &Registry,
    product_id: &str,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &plan::DepFeatureDefaults,
    project: &ProjectState,
    dep_specs: &[lock::DepSpec],
) -> Result<()> {
    let order = plan::resolve(reg, product_id, sel, features, dep_defaults)?;
    let build_features = plan::with_dep_defaults(reg, &order, features, dep_defaults)?;
    let linked = build::product_link_slots(reg, sel, &build_features, &order)?;
    for (slot, lib) in &project.runtime_libs {
        if linked.contains(slot) {
            bail!(
                "--runtime-lib {}: 产品已经链接了依赖槽 {slot}，不能再作为运行时库带上；\
                 要换它的版本或包用 --dep {slot}=...",
                lib.package
            );
        }
    }
    let product = reg.product_any()?;
    for lib in &product.runtime_libs {
        let Some(dep) = reg.get(&format!("dep:{}", lib.slot)) else {
            continue;
        };
        let expr = crate::spec::FeatureExpr::parse(&lib.features)
            .map_err(|err| anyhow!("--runtime-lib {} 的 feature 不合法：{err}", lib.slot))?;
        for feature in expr.on.iter().chain(expr.off.iter()) {
            if !dep.features.contains_key(feature) {
                let mut known: Vec<&str> = dep.features.keys().map(String::as_str).collect();
                known.sort();
                let hint = if known.is_empty() {
                    "它没有声明任何 feature".to_owned()
                } else {
                    format!("可写：{}", known.join(", "))
                };
                bail!(
                    "--runtime-lib {}: dep:{} 没有 feature {feature}（{hint}）",
                    lib.slot,
                    lib.slot
                );
            }
        }
    }
    let runtime = build::runtime_lib_closure(reg, &build_features, product);
    for spec in dep_specs {
        if spec.variant.is_some() && runtime.contains(&spec.name) && !linked.contains(&spec.name) {
            bail!(
                "--dep {}=variant:... 不生效：{} 只在 --runtime-lib 的闭包里，--dep 的形态只管产品链接的那份；\
                 运行时库闭包的形态写在值上，如 --runtime-lib '<包>@<线>=deps-variant:static'",
                spec.name,
                spec.name
            );
        }
    }
    Ok(())
}

/// 本次命令对 state 里运行时库集合的改动。
enum RuntimeLibChange {
    Add(Vec<String>),
    Remove(Vec<String>),
}

/// `add` / `remove` 的 `--runtime-lib` 改写成增量 install：运行时库不编进产品，加 / 删后
/// 产品和依赖按签名复用，只重新整理运行时布局；state 由 install 写回。
/// 组件名和 `--runtime-lib` 二选一由 clap 保证。
fn runtime_lib_command(cmd: Cmd) -> Result<(Cmd, RuntimeLibChange)> {
    let pair = match cmd {
        Cmd::Add {
            target,
            type_arg,
            runtime_lib,
            component,
            dep,
            download,
            force,
            no_backup_php_ext_ini,
            lock,
            linker,
            toolchain,
            image,
            instance,
            instance_name,
        } if type_arg.kind == TargetType::Product && !runtime_lib.runtime_lib.is_empty() => {
            let _ = (component, force);
            if no_backup_php_ext_ini {
                bail!("--no-backup-php-ext-ini 只用于组件：add --runtime-lib 不改 PHP 扩展 ini");
            }
            let change = RuntimeLibChange::Add(runtime_lib.runtime_lib.clone());
            let cmd = Cmd::Install {
                target: vec![target],
                type_arg,
                runtime_lib,
                lib_variant: LibVariantArgs::default(),
                components: ComponentArgs {
                    dep,
                    ..ComponentArgs::default()
                },
                domain: DomainArgs::default(),
                strip: StripArgs::default(),
                lto: LtoArgs::default(),
                download,
                reinstall: false,
                reset: false,
                no_backup_php_ext_ini: false,
                lock,
                linker,
                toolchain,
                image,
                instance,
                instance_name,
                php_path: None,
            };
            (cmd, change)
        }
        Cmd::Remove {
            target,
            type_arg,
            runtime_lib,
            name,
            download,
            force,
            no_backup_php_ext_ini,
            lock,
        } if type_arg.kind == TargetType::Product && !runtime_lib.runtime_lib.is_empty() => {
            let _ = (name, force);
            if no_backup_php_ext_ini {
                bail!("--no-backup-php-ext-ini 只用于组件：remove --runtime-lib 不改 PHP 扩展 ini");
            }
            let change = RuntimeLibChange::Remove(runtime_lib.runtime_lib);
            let cmd = Cmd::Install {
                target: vec![target],
                type_arg,
                runtime_lib: RuntimeLibArgs::default(),
                lib_variant: LibVariantArgs::default(),
                components: ComponentArgs::default(),
                domain: DomainArgs::default(),
                strip: StripArgs::default(),
                lto: LtoArgs::default(),
                download,
                reinstall: false,
                reset: false,
                no_backup_php_ext_ini: false,
                lock,
                linker: None,
                toolchain: None,
                image: None,
                instance: None,
                instance_name: None,
                php_path: None,
            };
            (cmd, change)
        }
        other => {
            let change = match &other {
                Cmd::Plan { runtime_lib, .. } | Cmd::Install { runtime_lib, .. } => {
                    RuntimeLibChange::Add(runtime_lib.runtime_lib.clone())
                }
                _ => RuntimeLibChange::Add(Vec::new()),
            };
            (other, change)
        }
    };
    Ok(pair)
}

/// 把本次 `--runtime-lib` 合进 state 的集合；返回 remove 要删的依赖槽。
///
/// 值是 `<包>[@线]`：包必须是 dep 包；线写了就校验存在，不写时求解按产品 bundle
/// `[deps]` > Platform `[deps]` 取（都没有时报错），和产品的依赖槽同一套规则。
#[allow(clippy::too_many_arguments)]
fn apply_runtime_lib_args(
    change: &RuntimeLibChange,
    project: &mut ProjectState,
    metas: &[RecipeMeta],
    packages: &package::PackageIndex,
    catalog: &Catalog,
    bundle: &Bundle,
    target_name: &str,
    series: &str,
) -> Result<Vec<String>> {
    let (values, removing) = match change {
        RuntimeLibChange::Add(values) => (values.as_slice(), false),
        RuntimeLibChange::Remove(values) => (values.as_slice(), true),
    };
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let products: BTreeSet<String> = packages
        .packages
        .iter()
        .filter(|package| package.kind == Kind::Product)
        .filter_map(|package| {
            package
                .product
                .clone()
                .or_else(|| Some(package.name.clone()))
        })
        .collect();
    let mut removed = Vec::new();
    let mut seen = BTreeSet::new();
    for value in values {
        let parsed =
            libinstall::parse_runtime_lib(value).map_err(|err| anyhow!("--runtime-lib {err}"))?;
        if removing
            && parsed
                != (libinstall::RuntimeLibValue {
                    spec: parsed.spec.clone(),
                    features: Vec::new(),
                    deps_variant: None,
                })
        {
            bail!("remove --runtime-lib {value}: 删除只写包名，不写属性");
        }
        let spec = parsed.spec.clone();
        if !seen.insert(spec.package.clone()) {
            bail!("--runtime-lib 里重复写了 {}", spec.package);
        }
        if removing {
            let Some(slot) = project
                .runtime_libs
                .iter()
                .find(|(_, state)| state.package == spec.package)
                .map(|(slot, _)| slot.clone())
            else {
                let installed: Vec<&str> = project
                    .runtime_libs
                    .values()
                    .map(|state| state.package.as_str())
                    .collect();
                bail!(
                    "{} 不是 {target_name}@{series} 的运行时库（已有：{}）",
                    spec.package,
                    if installed.is_empty() {
                        "无".to_owned()
                    } else {
                        installed.join(", ")
                    }
                );
            };
            project.runtime_libs.remove(&slot);
            removed.push(slot);
            continue;
        }
        libinstall::ensure_dep(metas, &products, &spec, &libinstall::LibUsage::WithProduct)?;
        let slot = libinstall::root_slot(metas, &spec.package);
        if let Some(line) = &spec.line
            && !catalog
                .lines(bind::section_of(metas, &spec.package))
                .is_some_and(|lines| lines.contains_key(line))
        {
            let available: Vec<String> = catalog
                .lines(bind::section_of(metas, &spec.package))
                .map(|lines| lines.keys().cloned().collect())
                .unwrap_or_default();
            bail!(
                "--runtime-lib {}: 没有版本线 {line}（可用：{}）",
                spec.package,
                available.join(", ")
            );
        }
        if let Some(previous) = project.runtime_libs.get(&slot)
            && previous.package != spec.package
        {
            bail!(
                "--runtime-lib {} 和已有的 {} 都填依赖槽 {slot}；先 phprt remove {target_name}@{series} --runtime-lib {}",
                spec.package,
                previous.package,
                previous.package
            );
        }
        let line = match &spec.line {
            Some(line) => line.clone(),
            None => project
                .runtime_libs
                .get(&slot)
                .map(|state| state.line.clone())
                .unwrap_or_default(),
        };
        if line.is_empty() {
            runtime_lib_default_line(
                bundle,
                metas,
                catalog,
                &spec.package,
                &slot,
                target_name,
                series,
            )?;
        }
        // 没写的属性沿用 state；feature 在 state 上加减（-* 替换），deps-variant 写了就覆盖
        // （deps-variant:shared 回默认）。
        let previous = project.runtime_libs.get(&slot);
        let features = {
            let state = spec::FeatureExpr::parse(
                &previous.map(|lib| lib.features.clone()).unwrap_or_default(),
            )?;
            let cli = spec::FeatureExpr::parse(&parsed.features)?;
            state.compose(&cli).to_tokens()
        };
        let deps_variant = parsed
            .deps_variant
            .or_else(|| previous.and_then(|lib| lib.deps_variant))
            .filter(|variant| *variant != variant::Variant::Shared);
        project.runtime_libs.insert(
            slot,
            state::RuntimeLibState {
                package: spec.package.clone(),
                line,
                features,
                deps_variant,
            },
        );
    }
    Ok(removed)
}

/// `--runtime-lib` 没写线时的线：合并后 bundle `[deps]`（产品 > Platform）里这个槽的线，
/// 必须指向同一个包；没有时报错，不默认取最新线。
fn runtime_lib_default_line(
    bundle: &Bundle,
    metas: &[RecipeMeta],
    catalog: &Catalog,
    package: &str,
    slot: &str,
    target_name: &str,
    series: &str,
) -> Result<String> {
    let spec = libinstall::LibSpec {
        package: package.to_owned(),
        line: None,
    };
    let file = bundle
        .dep_line_source
        .get(slot)
        .map(|source| source.source_file.clone())
        .unwrap_or_else(|| PathBuf::from(format!("{target_name}@{series} 的 Bundle")));
    let usage = format!("phprt install {target_name}@{series} --runtime-lib");
    Ok(libinstall::root_choice(
        &spec,
        &usage,
        slot,
        &bundle.dep_lines,
        &file,
        catalog,
        metas,
    )?
    .line)
}

/// `--type=runtime-lib` 的目标；不是时返回 None。只有 install / plan 支持。
fn lib_target(cmd: &Cmd) -> Result<Option<libinstall::LibSpec>> {
    let (command, kind) = command_type(cmd);
    if kind != TargetType::RuntimeLib {
        return Ok(None);
    }
    let command = command.unwrap_or_default();
    let target = match cmd {
        Cmd::Install { target, .. } => match target.as_slice() {
            [one] => one.as_str(),
            [] => bail!(
                "install --type=runtime-lib 需要一个依赖库，例如 phprt install --type=runtime-lib lmdb@0.9"
            ),
            _ => bail!("install --type=runtime-lib 一次只接受一个依赖库"),
        },
        Cmd::Plan { target, goal, .. } => {
            if goal.is_some() {
                bail!("plan --type=runtime-lib 不接受第二个目标");
            }
            target.as_str()
        }
        _ => bail!(
            "--type=runtime-lib 单独装的库没有 state，不支持 {command}；只能用于 install / plan"
        ),
    };
    Ok(Some(libinstall::parse(target)?))
}

/// `install --type=runtime-lib` / `plan --type=runtime-lib`：不带产品，只构建依赖库闭包到 opt。
///
/// 返回 `Retry` 表示主线补丁检查写回了 catalog，调用方重跑一次。
fn run_lib(
    cli: &Cli,
    config: &config::Config,
    resources_root: &Path,
    spec: &libinstall::LibSpec,
    allow_online: bool,
) -> Result<RunOutcome> {
    let (
        components,
        download,
        strip_args,
        lto_args,
        cli_linker,
        cli_toolchain,
        is_plan,
        lib_variant,
    ) = match &cli.cmd {
        Cmd::Install {
            lib_variant,
            runtime_lib,
            components,
            domain,
            download,
            strip,
            lto,
            linker,
            toolchain,
            reinstall,
            reset,
            lock,
            no_backup_php_ext_ini,
            php_path,
            ..
        } => {
            if *reinstall
                || *reset
                || *lock
                || *no_backup_php_ext_ini
                || !runtime_lib.runtime_lib.is_empty()
            {
                bail!(
                    "--type=runtime-lib 没有 state 和安装树，不支持 --reinstall / --reset / --lock / --no-backup-php-ext-ini / --runtime-lib"
                );
            }
            check_lib_undeclared(spec, domain, php_path.is_some())?;
            (
                components.clone(),
                Some(download.clone()),
                *strip,
                *lto,
                linker.clone(),
                toolchain.clone(),
                false,
                *lib_variant,
            )
        }
        Cmd::Plan {
            lib_variant,
            runtime_lib,
            components,
            domain,
            strip,
            lto,
            linker,
            toolchain,
            lock,
            php_path,
            ..
        } => {
            if *lock || !runtime_lib.runtime_lib.is_empty() {
                bail!("--type=runtime-lib 没有 state 和安装树，不支持 --lock / --runtime-lib");
            }
            check_lib_undeclared(spec, domain, php_path.is_some())?;
            (
                components.clone(),
                None,
                *strip,
                *lto,
                linker.clone(),
                toolchain.clone(),
                true,
                *lib_variant,
            )
        }
        _ => unreachable!("lib_target 只放行 install / plan"),
    };
    if components.static_ {
        bail!(
            "--static 对 runtime-lib 不明确：根库自己的形态用 --lib-variant static，依赖的形态用 --deps-variant static"
        );
    }
    let root_variant = lib_variant
        .lib_variant
        .map(VariantArg::variant)
        .unwrap_or(variant::Variant::Shared);
    let deps_variant = lib_variant
        .deps_variant
        .map(VariantArg::variant)
        .unwrap_or(variant::Variant::Shared);
    for (flag, set) in [
        ("--component", !components.component.is_empty()),
        (
            "--disable-default-component",
            !components.disable_default_component.is_empty(),
        ),
    ] {
        if set {
            bail!("dep:{} 没有组件，不能使用 {flag}", spec.package);
        }
    }

    let platform = PlatformContext::current()?;
    let parallel = effective_parallel(cli.parallel, config)?;
    let nodes = effective_nodes(cli.nodes, config)?;
    let goproxy = config.goproxy()?;
    package_mirror::set(config.package_mirror()?);
    let goruntime = config.goruntime()?;
    let gocache = config.gocache()?;

    let resources = package::Resources::discover(resources_root)?;
    let (packages, sources) = resources.load()?;
    let catalog = sources.to_catalog();
    let mut declarations = recipe::DeclarationCache::default();
    let metas = recipe::load_package_metas(
        &resources.packages_root,
        &packages,
        &catalog,
        &declarations,
        &platform,
    )?;
    let product_names: BTreeSet<String> = packages
        .packages
        .iter()
        .filter(|package| package.kind == Kind::Product)
        .filter_map(|package| {
            package
                .product
                .clone()
                .or_else(|| Some(package.name.clone()))
        })
        .collect();
    let command = if is_plan { "plan" } else { "install" };
    libinstall::ensure_dep(
        &metas,
        &product_names,
        spec,
        &libinstall::LibUsage::Standalone { command },
    )?;
    let root_slot = libinstall::root_slot(&metas, &spec.package);
    let platform_index = bundle::PlatformBundleIndex::load(&resources.root)?;
    let selected_platform = platform_index.resolve(
        cli.platform_bundle
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty()),
    )?;
    let layers = BundleLayers::load_platform_only(selected_platform, &metas, &platform)?;
    let bundle = layers.effective(&platform)?;

    let linker_table = linker::Table::load(
        &resources.packages_root.join("toolchain.toml"),
        &resources.packages_root.join("buildflow.toml"),
    )?;
    let lto_table = lto::Table::load(&resources.packages_root.join("toolchain.toml"))?;
    let ccwrap_defaults = ccwrap::Defaults {
        flows: ccwrap::FlowRules::load(&resources.packages_root.join("buildflow.toml"))?,
        ..bundle.ccwrap.clone()
    };
    let jobserver_rules = jobserver::Rules::load(&resources.packages_root.join("buildflow.toml"))?;
    let compiler_table = compiler::Table::load(&resources.packages_root.join("toolchain.toml"))?;

    // Strip / LTO：没有 state，只取 Platform Bundle 默认 + 本次 CLI。根库用产品作用域
    // （--strip / --lto），闭包里其余依赖用构建环境作用域（--*-build-environment）。
    let empty_state = ProjectState::default();
    let (product_strip, build_environment_strip) =
        resolve_strip_policies(&bundle, &empty_state, strip_args, false)?;
    let (product_lto_policy, build_environment_lto_policy) = lto::resolve(
        &lto_table,
        &bundle,
        &empty_state,
        lto::Overrides {
            product: lto_args.product_override(),
            build_environment: lto_args.build_environment_override(),
        },
        false,
    );
    // 声明阶段的 ctx["lto"] 按 dep 角色取构建环境作用域；根库的 LTO 注入在构建时按
    // 产品作用域单独算（build::Options::root_dep）。
    declarations.set_lto(false, build_environment_lto_policy.enabled);
    let compiler_request = compiler::request(
        cli_toolchain
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty()),
        None,
        bundle.compiler.as_deref(),
        &bundle.compiler_fallback,
        false,
    )?;
    if cli_toolchain
        .as_deref()
        .is_some_and(|name| name.trim().is_empty())
    {
        bail!("--toolchain 不能为空");
    }
    let declared_compiler = compiler_request
        .candidates
        .first()
        .cloned()
        .unwrap_or_else(|| compiler::DEFAULT_FAMILY.to_owned());
    declarations.set_compiler(&declared_compiler);
    let linker_request = linker::request(
        &linker_table,
        cli_linker.as_deref(),
        toolchain_linker(&compiler_table, &declared_compiler),
    )?;

    // 版本求解：根用 @线 / Platform 主线；闭包槽用 --dep / Platform 主线 / 唯一可用线。
    let mut dep_specs = lock::parse_dep_specs(&components.dep)?;
    libinstall::reject_root_dep(spec, &root_slot, &dep_specs)?;
    let root_features = libinstall::parse_features(&components.feature);
    if !root_features.is_empty() {
        dep_specs.push(lock::DepSpec {
            name: root_slot.clone(),
            features: root_features,
            ..Default::default()
        });
    }
    let mut pins: BTreeMap<String, bind::SlotChoice> = BTreeMap::new();
    let mut pinned_versions: BTreeMap<String, String> = BTreeMap::new();
    for dep in &dep_specs {
        if dep.needs_pin() {
            let pin = lock::pin(&catalog, &metas, dep)?;
            if let Some(version) = &pin.version {
                pinned_versions.insert(dep.name.clone(), version.clone());
            }
            pins.insert(dep.name.clone(), pin.choice);
        }
    }
    let mut dep_sources: BTreeMap<String, recipe::DepSource> = BTreeMap::new();
    for (slot, source) in &bundle.dep_sources {
        if let Some(source) = recipe::DepSource::parse(source) {
            dep_sources.insert(slot.clone(), source);
        }
    }
    for dep in &dep_specs {
        if let Some(source) = dep.source.as_deref().and_then(recipe::DepSource::parse) {
            dep_sources.insert(dep.name.clone(), source);
        }
    }
    let platform_file = selected_platform.source_file.clone();
    let root_choice = libinstall::root_choice(
        spec,
        "phprt install --type=runtime-lib",
        &root_slot,
        &bundle.dep_lines,
        &platform_file,
        &catalog,
        &metas,
    )?;
    let mut notes: Vec<String> = Vec::new();
    let mut bindings = bind::Bindings::default();
    let mut known: BTreeMap<String, Target> = BTreeMap::new();
    let mut pending: Vec<String> = vec![root_slot.clone()];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut features: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for dep in &dep_specs {
        if !dep.features.is_empty() {
            features.insert(dep.name.clone(), dep.features.clone());
        }
    }
    // 依赖闭包按 needs 逐层展开：每加载一个 dep recipe，就按它启用的 feature 找下一层。
    let host = host_commands::Env::load(&resources.packages_root, &platform.os)?;
    while let Some(slot) = pending.pop() {
        if !seen.insert(slot.clone()) {
            continue;
        }
        let choice = if slot == root_slot {
            root_choice.clone()
        } else {
            libinstall::closure_choice(
                &slot,
                &pins,
                &bundle.dep_lines,
                &catalog,
                &metas,
                &mut notes,
            )?
        };
        let pinned = if slot == root_slot {
            bundle
                .dep_pinned_version(&slot, &choice.line)
                .map(str::to_owned)
        } else {
            pinned_versions.get(&slot).cloned().or_else(|| {
                bundle
                    .dep_pinned_version(&slot, &choice.line)
                    .map(str::to_owned)
            })
        };
        let (bound, artifact) =
            libinstall::bind_choice(&slot, &choice, &catalog, &metas, pinned.as_deref())?;
        let package = packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == bound.package)
            .ok_or_else(|| anyhow!("没有 dep 包 {}", bound.package))?;
        let target = recipe::load_package_dep_target(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            package,
            &slot,
            &bound.line,
            &bound.virtual_line,
            &artifact,
            &metas,
            &platform,
        )?;
        bindings.lines.insert(slot.clone(), bound);
        bindings.artifacts.insert(slot.clone(), artifact);
        let dep_defaults = bind::resolve_dep_feature_defaults(&bundle, &bindings);
        let raw = features.get(&slot).cloned().unwrap_or_default();
        let lookup = LibLookup {
            platform: &platform,
            host: &host,
            known: &known,
            dep_sources: &dep_sources,
        };
        let enabled = plan::eval_dep_features(&lookup, &target, &raw, &dep_defaults)?;
        for next in libinstall::active_slots(&target, &enabled, &dep_sources) {
            if !seen.contains(&next) {
                pending.push(next);
            }
        }
        known.insert(target.id(), target);
    }
    let closure: BTreeSet<String> = bindings.lines.keys().cloned().collect();
    libinstall::check_dep_specs(spec, &root_slot, &dep_specs, &closure)?;
    let dep_defaults = bind::resolve_dep_feature_defaults(&bundle, &bindings);
    let dep_variants = bind::resolve_dep_variants(&bundle, &bindings);

    let mut reg = recipe::load_lib_registry(
        &resources.packages_root,
        &packages,
        &catalog,
        &declarations,
        &metas,
        &platform,
        known.into_values().collect(),
        &dep_sources,
    )?;
    bundle::validate_active_dep_options(&bundle, &bindings, &reg)?;
    let mut sel = Selection::default();
    sel.apply_dep_specs(&reg, &dep_specs)?;
    let features = sel.features(&reg);
    crate::dep_source::apply_configure_full(
        &mut reg,
        &dep_sources,
        Some(&sel),
        &features,
        &dep_defaults,
    )?;
    let root_id = format!("dep:{root_slot}");
    let order = plan::resolve(&reg, &root_id, &sel, &features, &dep_defaults)?;
    let build_features = plan::with_dep_defaults(&reg, &order, &features, &dep_defaults)?;

    let offline = download.as_ref().is_some_and(|download| download.offline);
    let only_download = download.as_ref().is_some_and(|download| download.downloads);
    let auto_install = buildenv::in_container() && !offline && !only_download && !is_plan;
    let resolved = resolve_linker(&linker_table, &linker_request, &reg, auto_install)?;
    linker::check_flows(&resolved, &order)?;
    let probe = resolved.probe();
    let compiler_res = resolve_compiler(
        &compiler_table,
        &compiler_request,
        &reg,
        auto_install,
        &order,
    )?;
    if let Some(selected) = compiler_res.selected()
        && selected.family != declared_compiler
    {
        bail!(
            "Platform Bundle 回退选中了编译器族 {}，和 recipe 声明时的 {declared_compiler} 不同；请用 --toolchain {} 显式指定",
            selected.family,
            selected.family
        );
    }
    if let Some(message) = compiler_lto_unavailable_message(
        &reg,
        &compiler_res,
        product_lto_policy.enabled,
        build_environment_lto_policy.enabled,
    ) {
        bail!("{message}");
    }
    let selected_compiler = compiler_res.selected();
    let binutils = selected_compiler.map(|selected| selected.binutils.as_str());
    let build_environment_strip = build_environment_strip.with_tool(binutils);
    let product_strip = product_strip.with_tool(binutils);
    if let Some(message) = linker_missing_message(&reg, &resolved) {
        bail!("{message}");
    }
    let build_environment_lto = lto::activate_build_environment(
        &lto_table,
        &build_environment_lto_policy,
        &resolved,
        selected_compiler,
    )?;
    let product_lto = lto::activate_build_environment(
        &lto_table,
        &product_lto_policy,
        &resolved,
        selected_compiler,
    )?;
    let install_tools: Vec<recipe::ToolSpec> = Vec::new();
    let prepared = prepare_order(
        &reg,
        &sel,
        order,
        &cli.root,
        &empty_state,
        false,
        !only_download,
        !is_plan && !only_download,
        auto_install,
        goruntime,
        resolved,
        probe,
        product_lto.clone(),
        build_environment_lto.clone(),
        &compiler_res,
        &install_tools,
        &ccwrap_defaults,
    )?;

    let label = format!("runtime-lib-{}", spec.package);
    let build_key = buildenv::lib_build_key();
    let identity = bundle::InstallTarget {
        target: label.clone(),
        product: String::new(),
        series: String::new(),
        tag: String::new(),
        package_name: String::new(),
    };
    let scheme = marker::Scheme {
        digest: String::new(),
        command: String::new(),
    };
    let build_opts = build::Options {
        root: &cli.root,
        target: &identity,
        ui: download
            .as_ref()
            .map(|download| download.ui)
            .unwrap_or(Mode::Auto),
        parallel,
        nodes,
        scheme: &scheme,
        tools: &prepared.tools,
        toolchain: prepared.toolchain.resolved.as_ref(),
        compiler: prepared.compiler.as_ref(),
        linker: Some(&prepared.linker),
        backup: false,
        build: &build_key,
        goproxy: goproxy.as_deref(),
        gocache,
        goruntime,
        static_link: deps_variant == variant::Variant::Static,
        dependency_layout: config.dependency_layout()?,
        dep_variants: &dep_variants,
        build_environment_strip: build_environment_strip.clone(),
        product_strip: product_strip.clone(),
        product_lto,
        build_environment_lto,
        ccwrap: ccwrap_defaults.clone(),
        ccwrap_audit: config.ccwrap_audit,
        jobserver: jobserver_rules.clone(),
        root_dep: Some(&root_slot),
    };
    for note in &notes {
        eprintln!("注意: {note}");
    }
    let dep_plan = if only_download {
        None
    } else {
        Some(build::plan_lib(
            &reg,
            &prepared.order,
            &sel,
            &build_features,
            &build_opts,
            &root_slot,
            root_variant,
            deps_variant,
        )?)
    };
    print_lib_plan(
        cli,
        spec,
        &selected_platform.name,
        &prepared,
        dep_plan.as_ref(),
        &bindings,
        build_features.get(&root_slot).map(Vec::as_slice),
    );
    if is_plan {
        if let Some(report) = &prepared.host {
            println!();
            println!("{}", report.error_message());
        }
        return Ok(RunOutcome::Done);
    }
    let download = download.expect("install 一定有下载参数");
    // 主线补丁检查：和产品 install 一样，会编译时先问；查到新补丁就重跑一遍。
    if allow_online {
        let will_build = download.downloads
            || dep_plan
                .as_ref()
                .is_some_and(|plan| plan.dep_entries().iter().any(|entry| entry.built));
        let cache = layout::downloads_dir(&cli.root);
        let backup = patch_check::backup_dir(&cli.root);
        let files = packages
            .source_files()
            .into_iter()
            .map(|(component, path)| phprt_upstream::SourceTarget { component, path })
            .collect();
        let items = lib_patch_items(&prepared.order, &catalog, &bundle);
        let line = bindings
            .lines
            .get(&root_slot)
            .map(|bound| bound.line.clone())
            .unwrap_or_default();
        let request = patch_check::Request {
            kind: patch_check::Kind::Install,
            product: &spec.package,
            series: &line,
            add_name: None,
            items,
            will_build,
            enabled: config.catalog.ask_before_online_update
                && !download.no_refresh
                && !download.offline,
            force: download.refresh,
            default_yes: config.catalog_default_answer()?,
            files,
            cache: &cache,
            backup_dir: &backup,
            download: phprt_download::Options {
                jobs: download.download_jobs,
                host_jobs: download.download_host_jobs,
                connections: download.connections,
                timeout: download.timeout,
                proxy: download.proxy.clone(),
                github_proxy: config.github_proxy()?,
                offline: false,
                ui: download.ui,
                reuse: Default::default(),
            },
        };
        if patch_check::check(request)?.changed {
            return Ok(RunOutcome::Retry);
        }
    }
    if fetch_sources(
        &cli.root,
        &reg,
        &label,
        &prepared.order,
        &download,
        dep_plan.as_ref(),
        config,
    )? {
        return Ok(RunOutcome::Done);
    }
    let dep_plan = dep_plan.expect("非 --downloads 一定先做过复用判定");
    build::run_lib(&prepared.order, &build_opts, &dep_plan)?;
    check_lib_install(cli, &dep_plan)?;
    Ok(RunOutcome::Done)
}

/// runtime-lib 闭包里要检查上游补丁的主线：dep 节点，跳过 Bundle pin 固定的。
fn lib_patch_items(
    order: &[&Target],
    catalog: &Catalog,
    bundle: &Bundle,
) -> Vec<patch_check::Item> {
    let mut items = Vec::new();
    let mut seen = BTreeSet::new();
    for target in order.iter().filter(|target| target.kind == Kind::Dep) {
        let section = target.catalog_key();
        let Some(lines) = catalog.lines(section) else {
            continue;
        };
        if target.line.is_empty() || !lines.contains_key(&target.line) {
            continue;
        }
        if !seen.insert(target.name.clone()) {
            continue;
        }
        let Some(artifact) = catalog.get(section, &target.line) else {
            continue;
        };
        if bundle
            .dep_pinned_version(&target.name, &target.line)
            .is_some()
        {
            continue;
        }
        items.push(patch_check::Item {
            name: section.to_owned(),
            package: target.package.clone(),
            line: target.line.clone(),
            installed: String::new(),
            local: artifact.version.clone(),
        });
    }
    items
}

/// runtime-lib 只是依赖库，产品域参数（--sapi / --modules / ...）没有意义。
/// dep 没有 domain 段和产品输入：用了这些参数按「目标没有声明」报错，写法同产品。
fn check_lib_undeclared(
    spec: &libinstall::LibSpec,
    domain: &DomainArgs,
    php_path: bool,
) -> Result<()> {
    let id = format!("dep:{}", spec.package);
    for (section, set) in [
        ("sapi", !domain.sapi.is_empty()),
        ("modules", !domain.modules.is_empty()),
        ("configure", !domain.configure.is_empty()),
        ("thread_safety", domain.thread_safety.is_some()),
    ] {
        if set {
            let flag = section.replace('_', "-");
            bail!("{id} 没有声明 {section} 段，不能使用 --{flag}");
        }
    }
    if php_path {
        bail!("{id} 没有声明 php_path 输入，不能使用 --php-path");
    }
    Ok(())
}

struct LibLookup<'a> {
    platform: &'a PlatformContext,
    host: &'a host_commands::Env,
    known: &'a BTreeMap<String, Target>,
    dep_sources: &'a BTreeMap<String, recipe::DepSource>,
}

impl recipe::FeatureLookup for LibLookup<'_> {
    fn lookup_product(&self) -> Result<&Target> {
        bail!("runtime-lib 没有产品；依赖 feature 不能按产品系列或线程模型限定")
    }

    fn lookup_platform(&self) -> &PlatformContext {
        self.platform
    }

    fn lookup_host(&self) -> &host_commands::Env {
        self.host
    }

    fn lookup_dep_source(&self, slot: &str) -> recipe::DepSource {
        self.dep_sources
            .get(slot)
            .copied()
            .unwrap_or(recipe::DepSource::Managed)
    }

    fn lookup_dep(&self, slot: &str) -> Option<&Target> {
        self.known.get(&format!("dep:{slot}"))
    }
}

fn print_lib_plan(
    cli: &Cli,
    spec: &libinstall::LibSpec,
    platform_bundle: &str,
    prepared: &Prepared<'_>,
    plan: Option<&build::DepPlan>,
    bindings: &bind::Bindings,
    root_features: Option<&[String]>,
) {
    println!(
        "runtime-lib {}  Platform Bundle {platform_bundle}",
        spec.package
    );
    // 求值后的根库 feature：复用的条目不会再跑安装后检查，靠这一行确认参数生效了。
    println!(
        "  feature [{}]",
        root_features.unwrap_or_default().join(",")
    );
    if let Some(selected) = &prepared.compiler {
        println!("  编译器: {} {}", selected.family, selected.version);
    }
    for target in &prepared.order {
        match target.kind {
            Kind::Tool => println!("  [tool] {} {}", target.name, target.version),
            Kind::Dep => {
                let line = bindings
                    .lines
                    .get(&target.name)
                    .map(|bound| bound.line.as_str())
                    .unwrap_or_default();
                let Some(plan) = plan else {
                    println!("  [deps] {} {} (线 {line})", target.name, target.version);
                    continue;
                };
                for entry in plan
                    .dep_entries()
                    .iter()
                    .filter(|entry| entry.name == target.name)
                {
                    let variant = entry.variant.map(|variant| variant.as_str()).unwrap_or("-");
                    let state = if entry.built { "编译" } else { "已复用" };
                    println!(
                        "  [deps] {} {} (线 {line}, {variant}) {state} → {}  build_id={}",
                        target.name,
                        target.version,
                        relative(&cli.root, &entry.prefix),
                        &entry.build_id[..entry.build_id.len().min(16)]
                    );
                }
            }
            _ => {}
        }
    }
}

/// 安装后检查：只查本次实际编译的条目；复用的不查。
fn check_lib_install(cli: &Cli, plan: &build::DepPlan) -> Result<()> {
    let entries = plan.dep_entries();
    let closure: Vec<libinstall::ClosurePrefix> = entries
        .iter()
        .map(|entry| libinstall::ClosurePrefix {
            name: entry.name.clone(),
            prefix: entry.prefix.clone(),
        })
        .collect();
    let providers = libinstall::providers(&closure);
    let static_closure: Vec<libinstall::ClosurePrefix> = entries
        .iter()
        .filter(|entry| entry.variant == Some(variant::Variant::Static))
        .map(|entry| libinstall::ClosurePrefix {
            name: entry.name.clone(),
            prefix: entry.prefix.clone(),
        })
        .collect();
    let statics = libinstall::static_sonames(&static_closure);
    let mut violations: Vec<libinstall::Violation> = Vec::new();
    println!();
    println!("安装后检查（只查本次编译的条目）：");
    let mut checked = 0;
    for entry in entries.iter().filter(|entry| entry.built) {
        checked += 1;
        let own = libinstall::ClosurePrefix {
            name: entry.name.clone(),
            prefix: entry.prefix.clone(),
        };
        let shown = relative(&cli.root, &entry.prefix);
        let is_static = entry.variant == Some(variant::Variant::Static);
        let mut found = Vec::new();
        if is_static {
            found.extend(libinstall::check_static(&own));
        }
        let dirs: &[&str] = if is_static {
            &["bin"]
        } else {
            &["lib", "lib64", "bin"]
        };
        let report = libinstall::check_dynamic(&own, dirs, &closure, &providers)?;
        found.extend(libinstall::check_static_needed(&own, &statics)?);
        println!(
            "  {}{}: {} 个动态 ELF，{} 条违规",
            shown,
            if is_static { " (static)" } else { "" },
            report.files,
            report.violations.len() + found.len()
        );
        violations.extend(found);
        for (file, libs) in &report.system {
            let names: Vec<String> = libs
                .iter()
                .map(|(soname, path)| format!("{soname} => {path}"))
                .collect();
            println!(
                "    系统库 {}: {}",
                relative(&cli.root, file),
                names.join(", ")
            );
        }
        violations.extend(report.violations);
    }
    if checked == 0 {
        println!("  全部复用，没有检查");
    }
    if violations.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = violations
        .iter()
        .map(|item| format!("  {}: {}", relative(&cli.root, &item.file), item.message))
        .collect();
    bail!(
        "runtime-lib 安装后检查发现 {} 条依赖隔离违规（opt 条目已写入）：\n{}",
        violations.len(),
        lines.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn strip_policy_resolution_uses_state_then_bundle_and_cli_overrides() {
        let mut bundle = Bundle::default();
        bundle.product_strip.enabled = true;
        bundle.product_strip.gnu.executable_args = "--strip-debug".to_owned();
        bundle.build_environment_strip.enabled = true;

        let project = ProjectState::default();
        let (product, build) =
            resolve_strip_policies(&bundle, &project, StripArgs::default(), false).unwrap();
        assert!(product.enabled && build.enabled);
        assert_eq!(product.gnu.executable_args, "--strip-debug");

        // 已有 state 优先；旧已安装 state 没有 strip 时按关闭处理。
        let old = ProjectState {
            installed_version: "1.0.0".to_owned(),
            ..Default::default()
        };
        let (product, build) =
            resolve_strip_policies(&bundle, &old, StripArgs::default(), false).unwrap();
        assert!(!product.enabled && !build.enabled);

        let state = ProjectState {
            installed_version: "1.0.0".to_owned(),
            strip: Some(crate::strip::StripState::from_configs(
                &crate::strip::StripConfig::default(),
                &crate::strip::StripConfig::default(),
            )),
            ..Default::default()
        };
        let args = StripArgs {
            strip: true,
            ..StripArgs::default()
        };
        let (product, build) = resolve_strip_policies(&bundle, &state, args, false).unwrap();
        assert!(product.enabled);
        assert!(!build.enabled);
        // --reset 忽略旧 state，重新读取 Bundle。
        let reset = resolve_strip_policies(&bundle, &state, args, true).unwrap();
        assert!(reset.0.enabled && reset.1.enabled);

        let mut cli = Cli::parse_from([
            "phprt",
            "plan",
            "php@8.6",
            "--strip",
            "--no-strip-build-environment",
        ]);
        let strip = match &mut cli.cmd {
            Cmd::Plan { strip, .. } => strip,
            _ => panic!("expected plan"),
        };
        assert_eq!(strip.product_override(), Some(true));
        assert_eq!(strip.build_environment_override(), Some(false));
        assert!(
            Cli::try_parse_from(["phprt", "plan", "php@8.6", "--strip", "--no-strip"]).is_err()
        );
    }

    #[test]
    fn lto_args_keep_product_and_build_environment_scopes_separate() {
        let mut cli = Cli::parse_from([
            "phprt",
            "plan",
            "php@8.6",
            "--lto",
            "--no-lto-build-environment",
        ]);
        let lto = match &mut cli.cmd {
            Cmd::Plan { lto, .. } => lto,
            _ => panic!("expected plan"),
        };
        assert_eq!(lto.product_override(), Some(true));
        assert_eq!(lto.build_environment_override(), Some(false));
        assert!(Cli::try_parse_from(["phprt", "plan", "php@8.6", "--lto", "--no-lto"]).is_err());
        assert!(
            Cli::try_parse_from([
                "phprt",
                "plan",
                "php@8.6",
                "--lto-build-environment",
                "--no-lto-build-environment",
            ])
            .is_err()
        );
    }

    #[test]
    fn scheme_appends_explicit_lto_flags() {
        let mut command = String::from("phprt install php@8.6");
        append_lto_flags(&mut command, true, false);
        assert_eq!(
            command,
            "phprt install php@8.6 --lto --no-lto-build-environment"
        );
    }

    #[test]
    fn scheme_appends_explicit_strip_flags() {
        let mut command = String::from("phprt install php@8.6");
        let product = crate::strip::StripConfig {
            enabled: true,
            ..Default::default()
        };
        let build = crate::strip::StripConfig::default();
        append_strip_flags(&mut command, &product, &build);
        assert_eq!(
            command,
            "phprt install php@8.6 --strip --no-strip-build-environment"
        );
    }

    #[test]
    fn config_path_prefers_the_flag() {
        let cli = Cli::parse_from(["phprt", "list"]);
        assert_eq!(
            effective_config(&cli),
            PathBuf::from(".").join("phprt.toml")
        );

        let cli = Cli::parse_from(["phprt", "-c", "/tmp/x.toml", "list"]);
        assert_eq!(effective_config(&cli), PathBuf::from("/tmp/x.toml"));

        let cli = Cli::parse_from(["phprt", "-c", "", "list"]);
        assert_eq!(
            effective_config(&cli),
            PathBuf::from(".").join("phprt.toml")
        );
    }

    #[test]
    fn download_dir_follows_mode_defaults() {
        let root = Path::new("/proj");
        assert_eq!(
            effective_download_dir(None, None, root, false).unwrap(),
            None
        );
        assert_eq!(
            effective_download_dir(None, None, root, true).unwrap(),
            Some(layout::resolve_home("~/phprtdownloads").unwrap())
        );
        assert_eq!(
            effective_download_dir(Some(Path::new("/data/d")), None, root, false).unwrap(),
            Some(PathBuf::from("/data/d"))
        );
        assert_eq!(
            effective_download_dir(None, Some("d"), root, false).unwrap(),
            Some(PathBuf::from("/proj/d"))
        );
        assert_eq!(
            effective_download_dir(None, Some("/data/d"), root, true).unwrap(),
            Some(PathBuf::from("/data/d"))
        );
    }

    #[test]
    fn dirs_precedence_is_cli_then_config_then_default() {
        assert_eq!(
            effective_dir(Some(Path::new("/x")), "cfg", "build", "build_dir").unwrap(),
            "/x"
        );
        assert_eq!(
            effective_dir(None, "cfg", "build", "build_dir").unwrap(),
            "cfg"
        );
        assert_eq!(
            effective_dir(Some(Path::new("")), "", "build", "build_dir").unwrap(),
            "build"
        );
        assert!(effective_dir(Some(Path::new("../x")), "", "build", "build_dir").is_err());

        assert_eq!(
            effective_dir_opt(None, &Some("backups".into()), "backup_dir")
                .unwrap()
                .as_deref(),
            Some("backups")
        );
        assert_eq!(effective_dir_opt(None, &None, "backup_dir").unwrap(), None);
    }

    #[test]
    fn nodes_prefers_cli_then_config_then_auto() {
        let mut config: config::Config = toml::from_str("nodes = 3\n").unwrap();
        assert_eq!(effective_nodes(Some(1), &config).unwrap(), Some(1));
        assert_eq!(effective_nodes(None, &config).unwrap(), Some(3));
        config.nodes = None;
        assert_eq!(effective_nodes(None, &config).unwrap(), None);
        assert!(effective_nodes(Some(0), &config).is_err());
    }

    #[test]
    fn parallel_prefers_cli_then_config_then_default() {
        let mut config: config::Config = toml::from_str("parallel = 4\n").unwrap();
        assert_eq!(effective_parallel(Some(2), &config).unwrap(), 2);
        assert_eq!(effective_parallel(None, &config).unwrap(), 4);

        config.parallel = None;
        assert_eq!(
            effective_parallel(None, &config).unwrap(),
            config::default_parallel()
        );
        assert!(effective_parallel(Some(0), &config).is_err());
    }

    #[test]
    fn cli_values_still_override_layered_config() {
        let dir = std::env::temp_dir().join(format!("phprt-cli-layered-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(config::FILE_NAME), "parallel = 8\n").unwrap();
        std::fs::write(dir.join(config::LOCAL_FILE_NAME), "parallel = 4\n").unwrap();

        let config = config::Config::load_project(&dir.join(config::FILE_NAME)).unwrap();
        assert_eq!(effective_parallel(Some(2), &config).unwrap(), 2);
        assert_eq!(effective_parallel(None, &config).unwrap(), 4);
        assert_eq!(
            effective_download_dir(Some(Path::new("/cli/dl")), Some("/cfg/dl"), &dir, false)
                .unwrap(),
            Some(PathBuf::from("/cli/dl"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resources_prefer_root_then_executable_dir() {
        let base = std::env::temp_dir().join(format!("phprt-resources-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("proj");
        let exe = base.join("bin");
        std::fs::create_dir_all(root.join("packages")).unwrap();
        std::fs::create_dir_all(exe.join("packages")).unwrap();
        let exe_file = exe.join("phprt");
        assert_eq!(effective_resources(&root, Some(&exe_file)).unwrap(), root);
        let empty_root = base.join("empty");
        std::fs::create_dir_all(&empty_root).unwrap();
        assert_eq!(
            effective_resources(&empty_root, Some(&exe_file)).unwrap(),
            exe
        );
        let err = effective_resources(&empty_root, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("找不到资源目录"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    fn catalog() -> Catalog {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let resources = package::Resources::discover(&root).unwrap();
        resources.load().unwrap().1.to_catalog()
    }

    fn metas() -> Vec<RecipeMeta> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let resources = package::Resources::discover(&root).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        recipe::load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &recipe::DeclarationCache::default(),
            &PlatformContext::default(),
        )
        .unwrap()
    }

    fn raw(name: &str, version: &str) -> RawComponent {
        RawComponent {
            name: name.to_owned(),
            version: Some(version.to_owned()),
        }
    }

    #[test]
    fn target_requires_product_and_series() {
        assert_eq!(
            split_target("php@8.5").unwrap(),
            ("php".to_owned(), "8.5".to_owned())
        );
        assert!(split_target("php").is_err());
        assert!(split_target("@8.5").is_err());
        assert!(split_target("php@").is_err());
    }

    #[test]
    fn install_accepts_only_one_target() {
        assert_eq!(
            single_target(&["php@8.5".to_owned()], "install").unwrap(),
            "php@8.5"
        );
        let err = single_target(&["php@8.5".to_owned(), "nginx@1.29".to_owned()], "install")
            .unwrap_err()
            .to_string();
        assert!(err.contains("只接受一个产品"), "{err}");
    }

    #[test]
    fn component_version_only_applies_to_versioned_components() {
        let pins = pins_from_cli(&catalog(), &[raw("swoole", "6.0")], &[], &metas(), "php")
            .unwrap()
            .0;
        assert_eq!(
            pins.components["swoole"].choice,
            bind::SlotChoice::bare("6.0")
        );

        let err = pins_from_cli(&catalog(), &[raw("openssl", "4.0")], &[], &metas(), "php")
            .unwrap_err()
            .to_string();
        assert!(err.contains("内置组件"), "{err}");
        assert!(err.contains("--dep openssl"), "{err}");

        let err = pins_from_cli(&catalog(), &[raw("curl", "8.0")], &[], &metas(), "php")
            .unwrap_err()
            .to_string();
        assert!(err.contains("内置组件"), "{err}");
    }

    #[test]
    fn dep_pin_only_accepts_dependency_recipes() {
        let pins = pins_from_cli(
            &catalog(),
            &[],
            &["openssl=4.0".to_owned()],
            &metas(),
            "php",
        )
        .unwrap()
        .0;
        assert_eq!(pins.deps["openssl"].choice, bind::SlotChoice::bare("4.0"));

        let err = pins_from_cli(&catalog(), &[], &["swoole=6.0".to_owned()], &metas(), "php")
            .unwrap_err()
            .to_string();
        assert!(err.contains("不是依赖库"), "{err}");
    }
    #[test]
    fn product_patch_stays_on_installed_version_until_update() {
        // 用固定夹具，不跟随 recipes/catalog.toml 的日常补丁更新。
        let catalog = Catalog {
            components: BTreeMap::from([(
                "php".to_owned(),
                BTreeMap::from([(
                    "8.4".to_owned(),
                    vec![
                        crate::catalog::Artifact {
                            version: "8.4.14".into(),
                            url: "https://example.com/8.4.14.tar.gz".into(),
                            sha256: String::new(),
                        },
                        crate::catalog::Artifact {
                            version: "8.4.13".into(),
                            url: "https://example.com/8.4.13.tar.gz".into(),
                            sha256: String::new(),
                        },
                        crate::catalog::Artifact {
                            version: "8.4.12".into(),
                            url: "https://example.com/8.4.12.tar.gz".into(),
                            sha256: String::new(),
                        },
                    ],
                )]),
            )]),
        };
        // 默认：已有 installed_version 就沿用它，不跟 catalog 当前补丁。
        assert_eq!(
            select_product_patch(&[], &catalog, "php", "8.4", "8.4", false, "8.4.13", false)
                .unwrap(),
            "8.4.13"
        );
        // 显式补丁和 update 才前进；没有安装记录时取 catalog 当前。
        assert_eq!(
            select_product_patch(&[], &catalog, "php", "8.4", "8.4.14", true, "8.4.13", false)
                .unwrap(),
            "8.4.14"
        );
        assert_eq!(
            select_product_patch(&[], &catalog, "php", "8.4", "8.4", false, "8.4.13", true)
                .unwrap(),
            "8.4.14"
        );
        assert_eq!(
            select_product_patch(&[], &catalog, "php", "8.4", "8.4", false, "", false).unwrap(),
            "8.4.14"
        );
        let err = select_product_patch(&[], &catalog, "php", "8.4", "8.4", false, "8.4.9", false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("state 里的 php 8.4.9"), "{err}");
    }

    #[test]
    fn scheme_command_renders_reusable_install_line() {
        let state = ProjectState {
            product: "php".into(),
            series: "8.5".into(),
            components: BTreeMap::from([
                (
                    "curl".to_owned(),
                    state::ComponentState {
                        mode: "static".into(),
                        deps: BTreeMap::from([("libcurl".into(), vec!["ssl".into()])]),
                        ..Default::default()
                    },
                ),
                (
                    "gd".to_owned(),
                    state::ComponentState {
                        mode: "static".into(),
                        features: vec!["jpeg".into()],
                        ..Default::default()
                    },
                ),
                (
                    "swoole".to_owned(),
                    state::ComponentState {
                        mode: "shared".into(),
                        ..Default::default()
                    },
                ),
                (
                    "zip".to_owned(),
                    state::ComponentState {
                        mode: "shared".into(),
                        deps: BTreeMap::from([("libzip".into(), vec!["encryption".into()])]),
                        ..Default::default()
                    },
                ),
            ]),
            bindings: BTreeMap::from([
                ("swoole".to_owned(), bind::SlotChoice::bare("6.2")),
                ("openssl".to_owned(), bind::SlotChoice::bare("3.5")),
            ]),
            ..ProjectState::default()
        };

        let line = marker::scheme_command(
            &state.product,
            &state.series,
            &state.as_selection(),
            &state.bindings,
            &BTreeMap::new(),
            "",
            &[],
            &BTreeMap::new(),
            &|name| name == "openssl",
            &[],
        );
        assert_eq!(
            line,
            "phprt install php@8.5 'curl=mode:static,dep:libcurl[ssl];gd=mode:static,feature:[jpeg];swoole=mode:shared,version:6.2;zip=mode:shared,dep:libzip[encryption]' --dep openssl=3.5"
        );
    }

    #[test]
    fn install_target_separates_product_from_scheme_list() {
        let (one, list) =
            install_target(&["php@8.5".to_owned(), "curl=mode:static,swoole".to_owned()]).unwrap();
        assert_eq!(one, "php@8.5");
        assert_eq!(list.as_deref(), Some("curl=mode:static,swoole"));

        let err = install_target(&["php@8.5".to_owned(), "nginx@1.29".to_owned()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("只接受一个产品"), "{err}");
    }

    #[test]
    fn install_skips_online_check_when_nothing_would_build() {
        let mut project = ProjectState {
            installed_version: "8.5.12".to_owned(),
            ..ProjectState::default()
        };
        project.components.insert(
            "curl".to_owned(),
            crate::state::ComponentState {
                line: String::new(),
                version: String::new(),
                mode: "static".to_owned(),
                installed: true,
                ..crate::state::ComponentState::default()
            },
        );
        project.deps.insert(
            "openssl".to_owned(),
            crate::state::DepState {
                package: "openssl".to_owned(),
                line: "3.5".to_owned(),
                version: "3.5.9".to_owned(),
                features: Vec::new(),
                variants: Vec::new(),
                ..crate::state::DepState::default()
            },
        );

        let product = Target {
            kind: crate::recipe::Kind::Product,
            name: "php".to_owned(),
            version: "8.5.12".to_owned(),
            ..Target::default()
        };
        let curl = Target {
            kind: crate::recipe::Kind::Component,
            name: "curl".to_owned(),
            ..Target::default()
        };
        let openssl = Target {
            kind: crate::recipe::Kind::Dep,
            name: "openssl".to_owned(),
            version: "3.5.9".to_owned(),
            ..Target::default()
        };

        let order = vec![&openssl, &curl, &product];
        let args = ComponentArgs::default();
        let domain_args = DomainArgs::default();
        assert!(!install_would_build(
            &project,
            "php",
            "8.5.12",
            &order,
            &Selection::default(),
            &args,
            &domain_args,
            &None,
            false,
            false,
        ));

        let mut newer = openssl.clone();
        newer.version = "3.5.10".to_owned();
        let newer_order = vec![&newer, &curl, &product];
        assert!(install_would_build(
            &project,
            "php",
            "8.5.12",
            &newer_order,
            &Selection::default(),
            &args,
            &domain_args,
            &None,
            false,
            false,
        ));

        assert!(install_would_build(
            &project,
            "php",
            "8.5.12",
            &order,
            &Selection::default(),
            &args,
            &domain_args,
            &Some("php@8.5".to_owned()),
            false,
            false,
        ));
        assert!(install_would_build(
            &project,
            "php",
            "8.5.12",
            &order,
            &Selection::default(),
            &args,
            &domain_args,
            &None,
            true,
            false,
        ));
    }

    #[test]
    fn refresh_flags_conflict_with_each_other_and_offline() {
        assert!(
            Cli::try_parse_from(["phprt", "install", "php@8.5", "--refresh", "--no-refresh"])
                .is_err()
        );
        assert!(
            Cli::try_parse_from(["phprt", "install", "php@8.5", "--refresh", "--offline"]).is_err()
        );
    }

    #[test]
    fn patch_items_put_the_product_first_and_dedupe() {
        let catalog = Catalog {
            components: BTreeMap::from([
                (
                    "php".to_owned(),
                    BTreeMap::from([(
                        "8.5".to_owned(),
                        vec![crate::catalog::Artifact {
                            version: "8.5.12".into(),
                            url: "https://example.com/php-8.5.12.tar.xz".into(),
                            sha256: "aa".into(),
                        }],
                    )]),
                ),
                (
                    "openssl".to_owned(),
                    BTreeMap::from([(
                        "3.5".to_owned(),
                        vec![crate::catalog::Artifact {
                            version: "3.5.9".into(),
                            url: "https://example.com/openssl-3.5.9.tar.gz".into(),
                            sha256: "bb".into(),
                        }],
                    )]),
                ),
            ]),
        };
        let product = Target {
            kind: crate::recipe::Kind::Product,
            name: "php".to_owned(),
            version: "8.5.12".to_owned(),
            ..Target::default()
        };
        let dep = Target {
            kind: crate::recipe::Kind::Dep,
            name: "openssl".to_owned(),
            version: "3.5.9".to_owned(),
            line: "3.5".to_owned(),
            ..Target::default()
        };
        // 同名 bundled 组件和依赖库只取一次。
        let bundled = Target {
            kind: crate::recipe::Kind::Component,
            name: "openssl".to_owned(),
            ..Target::default()
        };
        let order = vec![&dep, &bundled, &product];
        let items = patch_items(
            &order,
            &catalog,
            &ProjectState::default(),
            "php",
            "8.5",
            &Bundle::default(),
        );
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["php", "openssl"]);
        assert_eq!(items[0].line, "8.5");
        assert_eq!(items[1].line, "3.5");
    }

    #[test]
    fn patch_items_skip_bundle_pinned_dependencies() {
        let catalog = Catalog {
            components: BTreeMap::from([
                (
                    "php".to_owned(),
                    BTreeMap::from([(
                        "8.5".to_owned(),
                        vec![crate::catalog::Artifact {
                            version: "8.5.12".into(),
                            url: "https://example.com/php-8.5.12.tar.xz".into(),
                            sha256: "aa".into(),
                        }],
                    )]),
                ),
                (
                    "openssl".to_owned(),
                    BTreeMap::from([
                        (
                            "3.5".to_owned(),
                            vec![crate::catalog::Artifact {
                                version: "3.5.9".into(),
                                url: "https://example.com/openssl-3.5.9.tar.gz".into(),
                                sha256: "bb".into(),
                            }],
                        ),
                        (
                            "4.0".to_owned(),
                            vec![crate::catalog::Artifact {
                                version: "4.0.0".into(),
                                url: "https://example.com/openssl-4.0.0.tar.gz".into(),
                                sha256: "cc".into(),
                            }],
                        ),
                    ]),
                ),
            ]),
        };
        let product = Target {
            kind: crate::recipe::Kind::Product,
            name: "php".to_owned(),
            version: "8.5.12".to_owned(),
            ..Target::default()
        };
        let dep = Target {
            kind: crate::recipe::Kind::Dep,
            name: "openssl".to_owned(),
            version: "3.5.9".to_owned(),
            line: "3.5".to_owned(),
            ..Target::default()
        };
        let order = vec![&dep, &product];
        let bundle = Bundle {
            dep_lines: BTreeMap::from([("openssl".to_owned(), "3.5".to_owned())]),
            dep_pins: BTreeMap::from([("openssl".to_owned(), "3.5.9".to_owned())]),
            ..Bundle::default()
        };
        let items = patch_items(
            &order,
            &catalog,
            &ProjectState::default(),
            "php",
            "8.5",
            &bundle,
        );
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["php"]);

        // pin 不适用于被 CLI 换到其他线的绑定：该线仍要参与补丁检查。
        let mut other = dep.clone();
        other.line = "4.0".to_owned();
        other.version = "4.0.0".to_owned();
        let order = vec![&other, &product];
        let items = patch_items(
            &order,
            &catalog,
            &ProjectState::default(),
            "php",
            "8.5",
            &bundle,
        );
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["php", "openssl"]);
        assert_eq!(items[1].line, "4.0");
    }

    #[test]
    fn patch_items_check_the_provider_catalog_section() {
        // 主线补丁检查是 catalog 级操作：提示、检查和写回都用段名，不写包名或槽名。
        let catalog = catalog();
        let product = Target {
            kind: crate::recipe::Kind::Product,
            name: "php".to_owned(),
            version: "8.5.13".to_owned(),
            ..Target::default()
        };
        let dep = Target {
            kind: crate::recipe::Kind::Dep,
            name: "zlib".to_owned(),
            package: "zlib-ng-compat".to_owned(),
            catalog: "zlib-ng".to_owned(),
            version: "2.3.3".to_owned(),
            line: "2.3".to_owned(),
            ..Target::default()
        };
        let component = Target {
            kind: crate::recipe::Kind::Component,
            name: "zlib".to_owned(),
            version: "8.5.13".to_owned(),
            line: "1.3".to_owned(),
            ..Target::default()
        };
        let order = vec![&component, &dep, &product];
        let mut project = ProjectState::default();
        project.deps.insert(
            "zlib".to_owned(),
            crate::state::DepState {
                package: "zlib-ng-compat".to_owned(),
                line: "2.3".to_owned(),
                version: "2.3.2".to_owned(),
                features: Vec::new(),
                variants: Vec::new(),
                ..crate::state::DepState::default()
            },
        );
        project.components.insert(
            "zlib".to_owned(),
            crate::state::ComponentState {
                version: "8.5.13".to_owned(),
                installed: true,
                ..crate::state::ComponentState::default()
            },
        );
        let items = patch_items(&order, &catalog, &project, "php", "8.5", &Bundle::default());
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["php", "zlib-ng"]);
        assert_eq!(items[1].package, "zlib-ng-compat");
        assert_eq!(items[1].line, "2.3");
        assert_eq!(items[1].local, "2.3.3");
        // 已装版本取依赖记录，不拿同名 bundled 组件的产品补丁。
        assert_eq!(items[1].installed, "2.3.2");
    }

    #[test]
    fn cli_feature_args_compose_and_clear() {
        let (expr, clear) = parse_cli_features(&["rocksdb,-router".to_owned()]).unwrap();
        assert_eq!(expr.to_tokens(), ["rocksdb", "-router"]);
        assert!(!clear);
        let (expr, clear) = parse_cli_features(&["".to_owned()]).unwrap();
        assert!(expr.is_unset());
        assert!(clear);
        assert!(parse_cli_features(&["a,,b".to_owned()]).is_err());
        assert!(parse_cli_features(&["-".to_owned()]).is_err());

        // 多个参数按顺序合成：后一个在前一个的结果上加减。
        let (expr, _) = parse_cli_features(&["rocksdb".to_owned(), "-router".to_owned()]).unwrap();
        assert_eq!(expr.to_tokens(), ["rocksdb", "-router"]);
        let (expr, _) =
            parse_cli_features(&["rocksdb".to_owned(), "-*,router".to_owned()]).unwrap();
        assert_eq!(expr.to_tokens(), ["-*", "router"]);
        let err = parse_cli_features(&["...,a".to_owned()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("不再用 ..."), "{err}");
        // 空值之后的参数从空重新累积。
        let (expr, clear) =
            parse_cli_features(&["rocksdb".to_owned(), "".to_owned(), "router".to_owned()])
                .unwrap();
        assert!(clear);
        assert_eq!(expr.to_tokens(), ["router"]);
    }

    #[test]
    fn feature_expr_evaluates_against_bundle_defaults() {
        let bundle = vec!["xcrypt".to_owned()];
        let eval = |tokens: &[&str]| {
            crate::spec::FeatureExpr::parse(
                &tokens
                    .iter()
                    .map(|item| (*item).to_owned())
                    .collect::<Vec<_>>(),
            )
            .unwrap()
            .eval(&bundle)
        };
        assert_eq!(eval(&[]), ["xcrypt"]);
        assert!(eval(&["-xcrypt"]).is_empty());
        assert_eq!(eval(&["xcrypt"]), ["xcrypt"]);
        assert_eq!(eval(&["router"]), ["xcrypt", "router"]);
        assert_eq!(eval(&["-*", "router"]), ["router"]);
        assert!(eval(&["-*"]).is_empty());
    }
}
