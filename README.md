# phprt

**Declarative source builder for PHP, nginx, GreatSQL and FrankenPHP.**

phprt 是一个开源（MIT 许可证）的声明式源码构建与包管理工具，面向 PHP、Nginx、GreatSQL 和 FrankenPHP。它通过 Package、Recipe 和 Bundle 声明统一管理软件产品、组件、依赖和构建工具链，自动解析兼容的版本与构建计划。支持原生环境和 OCI 容器构建、依赖隔离，以及项目本地或全局安装，让用户无需手动处理复杂的编译流程，即可轻松构建、管理和复现 PHP 运行环境。


## 特点

- **声明式构建** — 通过 Package 声明产品、组件、依赖、版本约束和构建工具；由求解器自动确定依赖版本、构建顺序和编译配置，无需手动编排复杂的构建流程。
- **统一的组件管理** — 将 PHP 扩展、PECL 扩展和 nginx 模块作为产品组件管理，支持添加、移除、版本选择、编译方式和 feature 配置。
- **灵活的依赖管理** — 通过依赖槽（Dependency Slot）解耦上层组件与底层依赖的具体实现，可以替换 Provider、指定版本和启用依赖特性，而不必修改依赖方的构建配置。
- **依赖隔离** — 将非系统运行库集中管理在安装树中，通过 `$ORIGIN` RPATH 定位动态库，避免依赖宿主机安装特定版本的 OpenSSL、curl、ICU 等运行库。
- **多产品构建支持** — 不只面向 PHP，也支持 nginx、GreatSQL 和 FrankenPHP；通过复用产品、组件和依赖的构建描述，管理不同产品之间的构建关系。
- **原生与 OCI 构建** — 可以直接使用宿主机工具链构建，也可以在 OCI 镜像环境中使用独立的构建工具和依赖，减少对宿主机开发环境的要求。
- **版本锁定与方案复现** — 记录产品、组件和依赖的版本及构建状态；通过 `scheme --lock` 导出精确版本的重建方案，方便在其他机器或项目中复现。
- **项目本地与全局安装** — 默认将运行环境安装在当前项目中，也支持指定全局安装目录；不同项目可以拥有独立的产品版本和依赖环境。

## 安装 phprt

### 预编译包（Linux x86_64）

需要 glibc 2.28 及以上（AlmaLinux 8 基线；Ubuntu 20.04、Debian 10、RHEL/CentOS 8
及更新版本都满足）。

打开 [Releases](https://github.com/newcloud/phprt-rs/releases/latest) 页面，下载
`phprt-<版本>-x86_64-unknown-linux-gnu.tar.gz`，解压后把目录加进 PATH：

```bash
tar -xzf phprt-0.4.4-x86_64-unknown-linux-gnu.tar.gz
export PATH="$PWD/phprt-0.4.4-x86_64-unknown-linux-gnu:$PATH"
phprt --version
phprt show php@8.5
```

发行包脚本默认产出一个完整包。需要把程序和资源分开时，可用：

```bash
./scripts/package.sh --split-packages
```

它会额外产出 `phprt-packages-<版本>-x86_64-unknown-linux-gnu.tar.gz`：主包保留
`phprt`、文档、`packages/` 共享配置（`defs.star`、`toolchain.toml`、`images.toml`）
和 `bundles/`，资源包只包含 `packages/` 下各 Package 目录。两个压缩包使用相同的顶层
目录名，解压到同一位置后即可作为完整资源根使用。

### 从源码构建

```bash
cargo build --release
cp target/release/phprt ~/.local/bin/      # 或者直接用 ./target/release/phprt
```

- 需要 Linux 和 Rust（只用来编 phprt）。gcc / g++ / make / pkg-config / perl 这些
  构建命令不用自己逐个对照：phprt 会检测本次方案需要的命令，缺的时候一次列全，并在
  能识别出 apt / dnf 发行版时给出安装命令（只提示，不执行）。autoconf、patchelf
  这类 source.toml 里有源码的工具，宿主不满足时 phprt 会自己构建到 `.phprt/build/tools/`。
- 不想在宿主装编译工具，可以改用下面的 OCI 构建环境。
- 资源目录用 `--resources <目录>` 或 `phprt.toml` 的 `resources` 指定；不指定时按项目根
  `<root>`（需含 `packages/`）、可执行文件所在目录自动查找。从仓库根目录运行，或把
  `phprt` 与 `packages/`、`bundles/` 放在同一目录。

## 用法

### 安装 PHP / nginx / GreatSQL / FrankenPHP

```bash
phprt install php@8.5

./myphp-8.5 -v
./myphp-8.5 -m
```

默认装到 `.phprt/php-<补丁>/`（8.5 线当前是 8.5.14），源码下载到 `.phprt/downloads/`，
解压到 `.phprt/build/`。首次运行会下载并编译，不是秒装；中途失败或中断，重跑同一条命令会
接着装。

装 PHP 时可以直接指定扩展。下面一次装 PHP 8.6，并把 gd 的所有图片格式和静态 FFI
一起编进去：

```bash
phprt install php@8.6 \
  --component 'gd=feature:[jpeg,webp,freetype,tiff,heif,imagequant,uhdr]' \
  --component 'ffi=mode:static'
```

- `gd=feature:[...]` 是扩展自己的编译开关；`tiff` / `heif` / `imagequant` / `uhdr`
  只有 PHP 8.6 支持。
- FFI 在 8.5 / 8.6 默认已装（shared）；写 `ffi=mode:static` 改成静态编进 PHP。
- `--component` 只影响本次安装；要长期保留用 `phprt add`，见下方「管理扩展」。

常见组合：

```bash
phprt install php@8.5 --component swoole
phprt install php@8.5 --component 'swoole=version:6.2'
phprt install php@8.5 --component 'curl=mode:shared,dep:libcurl[ssl,nghttp2]'
phprt install php@8.5 --component 'gd=dep:jpeg[simd]'
phprt install php@8.6 --dep zlib=zlib-ng-compat@2.3   # 依赖库版本线：槽=包@线
phprt install php@8.6 --static   # 能静态构建的依赖用 .a，能 fold 的组件编进本体
```

`--static` 只改变依赖和组件的构建方式，不改变 SAPI：需要静态 embed 库
（`lib/libphp.a`）时另外选 `--sapi cli,embed-static`。

需要 FPM 时：

```bash
phprt install php@8.5 --sapi="cli,fpm"
./.phprt/php-8.5.14/sbin/php-fpm -v
```

`--sapi` 会写进 state 的 `sections`，之后不用重复传；改目标或配置后重装用 `--reinstall`，
要从 bundle 默认重新求解用 `--reset`。见 [docs/design/DOMAIN.md](docs/design/DOMAIN.md)。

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

按需选本体模块和第三方模块：

```bash
# 只编指定的 nginx 本体模块（默认全选 ssl / http2 / stub_status）
phprt install nginx@1.29 --modules="http_ssl,http_v2"

# 首次加入 Lua 动态模块：先写方案，再编译
phprt add nginx@1.29 lua-nginx-module
phprt install nginx@1.29
ls .phprt/nginx-1.29.8/modules/

# 本次临时加 Brotli，不写进 state
phprt install nginx@1.29 --component ngx-brotli
```

`--modules` 选 nginx 本体模块，`--component` 选第三方模块；只有 `add` 会长期保留。

GreatSQL 是数据库产品，不带组件；安装后直接使用安装树里的二进制：

```bash
phprt install greatsql@8.4
.phprt/greatsql-8.4.4-5/bin/mysqld --version
```

初始化数据目录和启动方式见 [docs/manual/GREATSQL.md](docs/manual/GREATSQL.md)。

当前可装 PHP 7.4 / 8.0 ~ 8.6、nginx 1.29 ~ 1.31、GreatSQL 8.4 和 FrankenPHP 1.14；
PHP 8.6 用 8.6.1 构建。nginx 和 GreatSQL 不生成入口，直接用安装树里的二进制。

FrankenPHP 不单独编译 PHP，它链接一棵已经装好的 PHP 树；这棵树必须带 `embed`
（`lib/libphp.so` 或 `lib/libphp.a`）并且是 ZTS。默认安装是 NTS，不能直接用；
按新目标重装一次（旧树改名备份）：

```bash
# 1. PHP 8.6 换成 embed + ZTS；全新项目可以去掉 --reinstall
phprt install php@8.6 --configure=--disable-zend-signals \
  --sapi 'cli,embed' --thread-safety 'zts' --reinstall

# 2. 编译 FrankenPHP，并指向这棵 PHP 树；go / xcaddy 由 phprt 按需准备
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.6.1

# 3. 验证版本和内嵌 PHP 的模块
./.phprt/frankenphp-1.14.0/bin/frankenphp version
./.phprt/frankenphp-1.14.0/bin/frankenphp php-cli -m
```

`--configure=--disable-zend-signals` 是 FrankenPHP 文档推荐的 PHP 构建开关。
`--php-path` 只接受已经装好的 PHP 树；没有 embed 或不是 ZTS 会被拒绝。
见 [docs/manual/PHP.md](docs/manual/PHP.md)。

依赖库版本线用 `--dep <槽>=<包>@<线>`。PHP 7.4 ~ 8.6 和 nginx 1.29 ~ 1.31 默认
已经把 `zlib` 槽换成树内的 zlib-ng 兼容构建；显式写或换回上游时：

```bash
phprt install php@8.6 --dep zlib=zlib-ng-compat@2.3   # 显式使用 zlib-ng 兼容构建（默认）
phprt install php@8.6 --dep zlib=1.3                  # 退回上游 zlib
phprt install nginx@1.29 --dep zlib=zlib-ng-compat@2.3
phprt install php@8.5 --dep openssl=4.0               # 换 OpenSSL 线
```

`zlib` 是依赖槽，`zlib-ng-compat@2.3` 表示用 zlib-ng 2.3 系列的兼容构建替换它；
源码版本记在 `packages/dep/zlib-ng-compat/source.toml`（源码段 `zlib-ng`），包名写产物。
产出的仍是 `zlib.h` / `libz.so`，curl、gd 等依赖方不用改。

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
的组件写法、磁盘一致性检查和 ini 备份规则见 [docs/manual/USER.md](docs/manual/USER.md)。

### 升级、查看与复现

```bash
phprt update php@8.5            # 跟随 source.toml 升到 8.5 线最新补丁并重新构建
phprt show php@8.5              # 组件、来源、挂载方式、版本、状态
phprt plan php@8.5              # 只看构建计划和依赖顺序

phprt scheme php@8.5            # 导出可复制的重建命令
phprt scheme php@8.5 --lock     # 连产品补丁、组件版本和依赖补丁一起导出
```

把 `scheme` 的输出拿到另一台机器或另一个项目执行，就得到同一套组件、挂载方式和构建
目标。`scheme` 要求这个系列已经构建过；`--lock` 还会把产品补丁、组件版本和依赖补丁
写成精确版本，旧补丁必须仍在 `packages/**/source.toml` 里。有构建环境时，两者都只导出镜像 digest，
不导出实例名和已装工具。

`--lock` 在同一个项目里还会复用 state 记录中由 phprt 构建的工具版本；gcc 和宿主提供
的工具不锁，换机器会重新探测。规则见 [docs/manual/USER.md](docs/manual/USER.md)。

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
限制见 [docs/manual/OCI.md](docs/manual/OCI.md)。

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
| `resources` | 项目根，其次可执行文件目录 | 资源目录（含 `packages/`、`bundles/`）；相对路径按项目根解析 |
| `download_dir` | 本地 `.phprt/downloads`，全局 `~/phprtdownloads` | 源码缓存 |
| `local_internal_dir` | `.phprt` | 状态、安装树、缓存、备份的根目录 |
| `local_build_dir` | `<local_internal_dir>/build`（默认 `.phprt/build`） | 源码解压目录；依赖和工具跨产品共享（`deps/src`、`tools/src`），产品和组件按 `build-<产品>@<系列>` 分目录 |
| `opt_dir` | `<local_internal_dir>/opt`（默认 `.phprt/opt`） | 依赖共享存储：`<包名>-<版本>/<build_id>/`，跨产品复用；全局默认 `~/phprtopt` |
| `goruntime` | `auto` | 用哪个 Go：`auto` 构建环境优先，`local` 只用本地，`system` 只用构建环境的 |
| `gocache` | `local` | Go 的三个缓存目录：`local` 放 `<build>/goruntime/`，`system` 用构建环境的，`auto` 跟随实际用的 Go |
| `parallel` | CPU 数 - 1（最少 1） | 整机同时运行的编译任务总数 |
| `nodes` | 按 `parallel` 自动 | 同时构建的节点数；`1` 表示逐个构建 |
| `ccwrap_audit` | 开 | 编译器 wrapper 的调用日志和泄漏审计；`false` 关闭 |

文件里每个键都有注释和默认值。并行度只从这里和 `--parallel` / `--nodes` 取；shell 里的
`MAKEFLAGS` / `CMAKE_BUILD_PARALLEL_LEVEL` 不生效。完整参数见
[docs/manual/USER.md](docs/manual/USER.md)。

### 分层并发

一次安装要编几十个节点（依赖库、PHP、扩展）。以前按构建顺序一个接一个编，单个库的
configure 是单线程的，这段时间其余的核都空着。现在节点按依赖并发：

- 依赖都已完成的节点就能开始，比如 zlib、pcre2、libsodium 互不依赖，同时编；
- 产品（PHP 本体）独占，等所有依赖库编完才开始，它在编时不跑别的节点；
- 扩展在产品之后并发；
- 所有节点共用一个 make jobserver，同时运行的编译任务不超过 `--parallel`，每个 make
  仍是完整的 `-j`；
- 几个节点同时就绪时，后面依赖链长的先编（按上次这个安装目标的实测耗时，第一次按构建顺序）。

实测（24 核，`--parallel 23`，完整重建）：

| 安装 | 逐个构建 | 分层并发 |
| --- | --- | --- |
| `php@8.5 --component gd`（23 个节点） | 389 秒 | 203 秒（快 1.9 倍） |
| `php-full-ext@8.5`（94 个节点） | 1102 秒 | 442 秒（快 2.5 倍） |

核越多快得越多；核少时 make 本身就能占满 CPU，能省的主要是 configure 那一段
（4 核 8 GB 上 `php@8.5 --component gd`：462 秒 → 408 秒，快 12%）。
档位（同时几个节点、几个在 make）按 `--parallel` 自动定，一般不用调：

```bash
phprt install php-full-ext@8.5                 # 自动
phprt install php-full-ext@8.5 --nodes 1       # 逐个构建，排查问题或想看清日志时用
phprt install php-full-ext@8.5 --parallel 8    # 整机最多 8 个编译任务（比如内存小的机器）
```

也可以写进 `phprt.toml`：`nodes = 1`、`parallel = 8`。原理和档位表见
[docs/manual/USER.md](docs/manual/USER.md) §10.3.1。

### 编译器 wrapper

依赖的 `-I` / `-L` / rpath、LTO 参数和 `-fuse-ld=` 默认由编译器 wrapper 加在每一次编译器调用上：
`CC` / `CXX` 指向 phprt 自己，phprt 加好参数再执行真实编译器。软件自己的构建脚本丢掉或覆盖
`CPPFLAGS` / `LDFLAGS` 也不影响。另一条路径是照旧通过环境变量传，两条都保留：

- Platform Bundle `[toolchain.ccwrap] enabled = false` 让依赖库走环境变量，Product Bundle
  `[product_build.ccwrap] enabled = false` 让产品和组件走环境变量；
- recipe 可以声明 `ccwrap = "required"` / `"forbidden"`，优先于 bundle 的默认；
- `plan` 显示每个节点走哪条路径。

走 wrapper 的节点每次编译器调用都记进批次日志目录的 `ccwrap.log`；参数里出现宿主目录的 `-I` / `-L`
时另记进 `ccwrap-leak.log`，方便发现误用宿主库。详见
[docs/manual/USER.md](docs/manual/USER.md) §10.3.2。

## 目录

项目模式：安装树 `.phprt/<产品>-<补丁>/`（PHP 8.5 当前是 `.phprt/php-8.5.14/`），
方案 `.phprt/php-8.5/state.json`，源码缓存 `.phprt/downloads/`，ini 备份
`.phprt/backup/`，解压目录 `.phprt/build/`（产品和组件在 `build-php@8.5/` 下，工具跨产品
共用，Go 缓存默认在 `goruntime/` 下），依赖库在共享存储 `.phprt/opt/`，入口 `myphp-8.5`
（选中 cli target 时生成）。依赖条目不可变，删产品不会连带删除；`opt` 只增不减，
需要回收空间时手工删除 `.phprt/opt`，下次构建会重编依赖。

全局模式下安装树就是 `--prefix`；源码解压、下载、备份默认在 `~/phprtbuild`、
`~/phprtdownloads`、`~/phprtbackup`，依赖共享存储在 `~/phprtopt`。各目录的配置项见
[docs/manual/USER.md](docs/manual/USER.md)，状态字段见 [docs/manual/USER.md](docs/manual/USER.md)。

## 文档

| 文档 | 内容 |
| --- | --- |
| [docs/manual/README.md](docs/manual/README.md) | 安装、命令、配置、recipes 快速入门 |
| [docs/design/README.md](docs/design/README.md) | Package、recipe、bundle、source、domain、solver、架构 |
| [docs/agents/README.md](docs/agents/README.md) | 用户项目里的 agent 改 recipes 的约束和步骤 |
| [docs/plan/](docs/plan/) | 未实现方案 |

## 许可

MIT，见 [LICENSE](LICENSE)。
