# phprt

**Declarative source builder for PHP, nginx and FrankenPHP.**

phprt 是一个开源（MIT 许可证）的声明式源码构建与包管理工具，面向 PHP、Nginx 和 FrankenPHP。它通过 recipes 统一管理软件产品、组件、依赖和构建工具链，自动解析兼容的版本与构建计划。支持原生环境和 OCI 容器构建、依赖隔离，以及项目本地或全局安装，让用户无需手动处理复杂的编译流程，即可轻松构建、管理和复现 PHP 运行环境。


## 特点

- **声明式构建** — 通过 recipe 声明产品、组件、依赖、版本约束和构建工具；由求解器自动确定依赖版本、构建顺序和编译配置，无需手动编排复杂的构建流程。
- **统一的组件管理** — 将 PHP 扩展、PECL 扩展和 nginx 模块作为产品组件管理，支持添加、移除、版本选择、编译方式和 feature 配置。
- **灵活的依赖管理** — 通过依赖槽（Dependency Slot）解耦上层组件与底层依赖的具体实现，可以替换 Provider、指定版本和启用依赖特性，而不必修改依赖方的构建配置。
- **依赖隔离** — 将非系统运行库集中管理在安装树中，通过 `$ORIGIN` RPATH 定位动态库，避免依赖宿主机安装特定版本的 OpenSSL、curl、ICU 等运行库。
- **多产品构建支持** — 不只面向 PHP，也支持 nginx 和 FrankenPHP；通过复用产品、组件和依赖的构建描述，管理不同产品之间的构建关系。
- **原生与 OCI 构建** — 可以直接使用宿主机工具链构建，也可以在 OCI 镜像环境中使用独立的构建工具和依赖，减少对宿主机开发环境的要求。
- **版本锁定与方案复现** — 记录产品、组件和依赖的版本及构建状态；通过 `scheme --lock` 导出精确版本的重建方案，方便在其他机器或项目中复现。
- **项目本地与全局安装** — 默认将运行环境安装在当前项目中，也支持指定全局安装目录；不同项目可以拥有独立的产品版本和依赖环境。

## 安装 phprt

```bash
cargo build --release
cp target/release/phprt ~/.local/bin/      # 或者直接用 ./target/release/phprt
```

- 需要 Linux 和 Rust（只用来编 phprt）。gcc / g++ / make / pkg-config / perl 这些
  构建命令不用自己逐个对照：phprt 会检测本次方案需要的命令，缺的时候一次列全，并在
  能识别出 apt / dnf 发行版时给出安装命令（只提示，不执行）。autoconf、patchelf
  这类 catalog 里有源码的工具，宿主不满足时 phprt 会自己构建到 `.phprt/build/tools/`。
- 不想在宿主装编译工具，可以改用下面的 OCI 构建环境。
- 在别的项目里使用，要把 recipe 目录指过来：在 `phprt.toml` 里配 `recipes`，或显式传
  `--recipes /path/to/phprtv3/recipes`。

## 用法

### 安装 PHP / nginx / FrankenPHP

```bash
phprt install php@8.5

./myphp-8.5 -v
./myphp-8.5 -m
```

默认装到 `.phprt/php-<补丁>/`（8.5 线当前是 8.5.13），源码下载到 `.phprt/downloads/`，
解压到 `.phprt/build/`。首次运行会下载并编译，不是秒装；中途失败或中断，重跑同一条命令会
接着装。

需要 FPM 时：

```bash
phprt install php@8.5 --sapi="cli,fpm"
./.phprt/php-8.5.13/sbin/php-fpm -v
```

`--sapi` 会写进 state 的 `sections`，之后不用重复传；改目标或配置后重装需要 `--force`。见
[docs/DOMAIN.md](docs/DOMAIN.md)。

其余 PHP configure 选项用 `--configure` 追加（可重复）：

```bash
phprt install php@8.6 --configure=--disable-zend-signals
```

参数会写进 state 的 `configure`，`scheme` 会原样导出；改动后按构建参数变化增量重编。

nginx 同理：

```bash
phprt install nginx@1.29
.phprt/nginx-1.29.8/sbin/nginx -V
```

当前可装 PHP 7.4 / 8.0 ~ 8.6、nginx 1.29 ~ 1.31 和 FrankenPHP 1.14；
PHP 8.6 用 8.6.0 构建。nginx 不生成入口，直接用安装树里的二进制。

FrankenPHP 不单独编译 PHP，它链接一棵已经装好的 PHP 树；这棵树必须带 `embed`
（`lib/libphp.so`）并且是 ZTS。默认安装是 NTS，不能直接用；按新目标重装一次
（旧树改名备份）：

```bash
# 1. PHP 8.6 换成 embed + ZTS；全新项目可以去掉 --force
phprt install php@8.6 --configure=--disable-zend-signals \
  --sapi 'cli,embed' --thread-safety 'zts' --force

# 2. 编译 FrankenPHP，并指向这棵 PHP 树；go / xcaddy 由 phprt 按需准备
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.6.0

# 3. 验证版本和内嵌 PHP 的模块
./.phprt/frankenphp-1.14.0/bin/frankenphp version
./.phprt/frankenphp-1.14.0/bin/frankenphp php-cli -m
```

`--configure=--disable-zend-signals` 是 FrankenPHP 文档推荐的 PHP 构建开关。
`--php-path` 只接受已经装好的 PHP 树；没有 embed 或不是 ZTS 会被拒绝。
见 [docs/FRANKENPHP.md](docs/FRANKENPHP.md)。

PHP 7.4 ~ 8.6 和 nginx 1.29 ~ 1.31 默认都用 zlib-ng 的兼容构建替换上游 zlib：

```bash
phprt install php@8.5 --dep zlib=1.3    # 退回上游 zlib
```

`zlib` 是依赖槽，`zlib-ng-compat@2.3` 表示用 zlib-ng 2.3 系列的兼容构建替换它；
源码版本记在 catalog 段 `[zlib-ng]`，包名写产物。产出的仍是 `zlib.h` / `libz.so`，
curl、gd 等依赖方不用改。

### 管理扩展

```bash
# 添加、移除扩展
phprt add php@8.5 swoole
phprt remove php@8.5 swoole

# 用 add 加内置扩展时必须写编译方式
phprt add php@8.5 'gd=mode:shared'

# 指定组件版本线
phprt add php@8.5 'swoole=version:6.2'
```

`add` 会改方案并立即编译；该系列还没装过时只记方案，提示先 `install`。带依赖 feature
的组件写法、磁盘一致性检查和 ini 备份规则见 [docs/FLOW.md](docs/FLOW.md)。

### 升级、查看与复现

```bash
phprt update php@8.5            # 跟随 catalog 升到 8.5 线最新补丁并重新构建
phprt list php@8.5              # 组件、来源、挂载方式、版本、状态
phprt plan php@8.5              # 只看构建计划和依赖顺序

phprt scheme php@8.5            # 导出可复制的重建命令
phprt scheme php@8.5 --lock     # 连产品补丁、组件版本和依赖补丁一起导出
```

把 `scheme` 的输出拿到另一台机器或另一个项目执行，就得到同一套组件、挂载方式和构建
目标。`scheme` 要求这个系列已经构建过；`--lock` 还会把产品补丁、组件版本和依赖补丁
写成精确版本，旧补丁必须仍在 catalog 里。有构建环境时，两者都只导出镜像 digest，
不导出实例名和已装工具。

`--lock` 在同一个项目里还会复用 state 记录中由 phprt 构建的工具版本；gcc 和宿主提供
的工具不锁，换机器会重新探测。规则见 [docs/LOCK.md](docs/LOCK.md)。

### 使用 OCI 构建环境

```bash
# 拉取并缓存镜像（一次即可，跨项目共享）
phprt buildimages add quay.io/fedora/fedora:43 --name fedora43

# 用镜像里的工具编译，并给实例起名
phprt install php@8.5 --image fedora43 --instance-name php-build
./myphp-8.5 -v
```

实例会保留已装工具，后续 `add` / `update` / `install` 沿用 state 里的选择。需要
Linux + systemd、cgroup v2 和可用的 user namespace；实例共享宿主网络，只隔离编译
工具，不是安全沙箱。只支持本地模式、Linux 同架构、gzip / 未压缩 tar 层；完整说明和
限制见 [docs/BUILD-IMAGES.md](docs/BUILD-IMAGES.md)。

### 全局安装

```bash
phprt --global --prefix /usr/local/php install php@8.5 --sapi="cli"
/usr/local/php/bin/php -v
```

安装树就是 prefix，不生成项目入口；`install` / `add` / `remove` / `update` /
`scheme` / `plan` 的用法相同，只是每条命令都带 `--global --prefix <目录>`。

## 配置

默认读 `<root>/phprt.toml`（`--root` 默认当前目录），再用同目录的 `phprt.local.toml`
覆盖；后者已在 `.gitignore` 里，只写本机不同的键。`-c/--config` 指定别的文件时
整体替换这两份。
最常改的键：

| 键 | 默认 | 说明 |
| --- | --- | --- |
| `recipes` | `./recipes` | recipe 目录 |
| `download_dir` | 本地 `.phprt/downloads`，全局 `~/phprtdownloads` | 源码缓存 |
| `local_internal_dir` | `.phprt` | 状态、安装树、缓存、备份的根目录 |
| `local_build_dir` | `<local_internal_dir>/build`（默认 `.phprt/build`） | 源码解压目录；产品按 `build-<产品>@<系列>` 分目录 |
| `parallel` | CPU 数 - 1（最少 1） | `make -j` / cmake 并行度 |

文件里每个键都有注释和默认值。并行度只从这里和 `--parallel` 取；shell 里的
`MAKEFLAGS` / `CMAKE_BUILD_PARALLEL_LEVEL` 不生效。完整参数见
[docs/CLI.md](docs/CLI.md)。

## 目录

项目模式：安装树 `.phprt/<产品>-<补丁>/`（PHP 8.5 当前是 `.phprt/php-8.5.13/`），
方案 `.phprt/php-8.5/state.json`，源码缓存 `.phprt/downloads/`，ini 备份
`.phprt/backup/`，解压目录 `.phprt/build/`（产品和依赖在 `build-php@8.5/` 下，工具跨产品
共用），入口 `myphp-8.5`（选中 cli target 时生成）。

全局模式下安装树就是 `--prefix`；源码解压、下载、备份默认在 `~/phprtbuild`、
`~/phprtdownloads`、`~/phprtbackup`。各目录的配置项见 [docs/CLI.md](docs/CLI.md)，
状态字段见 [docs/STATE.md](docs/STATE.md)。

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/CLI.md](docs/CLI.md) | 完整命令、参数、错误和退出码 |
| [docs/FLOW.md](docs/FLOW.md) | install / add / remove / scheme 的流程与判定 |
| [docs/DOMAIN.md](docs/DOMAIN.md) | `--sapi` / `--thread-safety` / `--configure` / `--modules`、产品段声明 |
| [docs/PHP-CONFIGURE.md](docs/PHP-CONFIGURE.md) | PHP configure 附加参数：`--configure`、state、scheme 与重编判定 |
| [docs/BUILD.md](docs/BUILD.md) | 构建顺序、环境、签名、日志、运行库整理 |
| [docs/LOCK.md](docs/LOCK.md) | `--lock`、`scheme --lock`、补丁复用 |
| [docs/PROVIDER.md](docs/PROVIDER.md) | 依赖槽与具体包、`PROVIDES`、provider 的 state / scheme |
| [docs/HOST-COMMANDS.md](docs/HOST-COMMANDS.md) | 宿主缺命令的检测、包名映射和安装提示 |
| [docs/BUILD-IMAGES.md](docs/BUILD-IMAGES.md) | 用 OCI 镜像构建：缓存、实例、删除、运行库差异 |
| [docs/DESIGN.md](docs/DESIGN.md) | 设计与全部子文档入口 |

## 许可

MIT，见 [LICENSE](LICENSE)。
