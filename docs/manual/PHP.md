# PHP 使用手册

## 适用范围

本文面向用 phprt 构建 PHP 产品的用户，说明：

- PHP 的安装方式，以及 `--sapi` / `--thread-safety` 之外的 configure 附加参数（`--configure`）；
- 用一棵已经装好的 PHP 树构建 FrankenPHP 的完整流程；
- PHP 8.6 的扩展支持状态，包括 intl、opcache 和外部扩展。

通用命令、项目配置、state、输出、锁和安装前置条件见 [USER.md](USER.md)；
PHP 8.6 扩展矩阵的设计理由见 [../design/PHP-8.6-EXTENSIONS.md](../design/PHP-8.6-EXTENSIONS.md)。
手册入口见同级的 [README.md](README.md)。

## 目录

- [1. 安装 PHP](#1-安装-php)
- [2. configure 附加参数](#2-configure-附加参数)
  - [2.1 归属与命令行](#21-归属与命令行)
  - [2.2 生效与持久化](#22-生效与持久化)
  - [2.3 构建顺序](#23-构建顺序)
  - [2.4 state、scheme 与导入](#24-statescheme-与导入)
  - [2.5 重编判定](#25-重编判定)
  - [2.6 已知上游问题](#26-已知上游问题)
  - [2.7 验收](#27-验收)
- [3. FrankenPHP](#3-frankenphp)
  - [3.1 边界](#31-边界)
  - [3.2 用法](#32-用法)
  - [3.3 --php-path 输入与校验](#33---php-path-输入与校验)
  - [3.4 源码与版本](#34-源码与版本)
  - [3.5 构建行为](#35-构建行为)
  - [3.6 依赖](#36-依赖)
  - [3.7 运行时](#37-运行时)
  - [3.8 state 与 scheme](#38-state-与-scheme)
  - [3.9 Go module 缓存与离线](#39-go-module-缓存与离线)
  - [3.10 验收](#310-验收)
- [4. 扩展](#4-扩展)
  - [4.0 添加、移除和编译方式](#40-添加移除和编译方式)
  - [4.1 PHP 8.6 扩展矩阵](#41-php-86-扩展矩阵)
  - [4.2 内置扩展 intl（ICU）](#42-内置扩展-intlicu)
  - [4.3 内置扩展 opcache](#43-内置扩展-opcache)

## 1. 安装 PHP

目标写成 `安装目标@系列`，例如：

```bash
phprt install php@8.5
phprt install php-zts-embed@8.6   # 非默认 Product Bundle，独立安装实例
phprt install php-full-ext@8.6    # 非默认 Product Bundle：ZTS + 8.6 支持的全部扩展
```

- sapi 用 `--sapi` 选择，线程模型用 `--thread-safety` 选择。
- 其余 configure 选项用 `--configure` 透传，见 [§2](#2-configure-附加参数)。
- 安装树是 `.phprt/php-8.5.13/`（具体补丁按 `php@8.5` 解析），选中 cli 时生成入口
  `myphp-8.5`。可用方案和对应的 Tag 用 `phprt available --product php` 查看；
  `php-zts-embed@8.6` 使用自己的 State、构建根和安装树
  （`.phprt/php-zts-embed-8.6/`、`.phprt/php-zts-embed-8.6.1/`）和入口 `myphp-zts-8.6`
  （来自该 Product Bundle 的 `[sapi] entry`），不会覆盖 `php@8.6` 的安装树和 `myphp-8.6`。
  `php-full-ext@8.6` 同样独立：State / 安装树目录为 `.phprt/php-full-ext-8.6/`、
  `.phprt/php-full-ext-8.6.1/`，入口 `myphp-full-ext-8.6`。
- PHP 已经装过、或要改 sapi / 线程模型时，用 `--reinstall` 重建。
- Product LTO 默认关闭（PHP 的 Product Bundle 不配置 `[product_build.lto]`）；
  需要时显式加 `--lto`（如 `phprt install php@8.6 --lto`），`--no-lto` 关闭。
  PHP 8.6 由 `Zend.m4` 自动按架构补 `-ffixed-*` 链接参数；PHP 7.4–8.5 由 recipe 的
  动态 profile 在 LTO 开启时补同类固定寄存器参数，并修补旧 libtool 的
  `build/ltmain.sh` 让共享组件链接透传 `-flto` / `-ffixed-*`（shared opcache 和
  phpize 扩展都能正常 LTO）；全局寄存器保持开启。依赖的
  Build Environment LTO 单独用 `--lto-build-environment` / `--no-lto-build-environment`。
- `ext/pcre` 用 phprt 编的 pcre2（依赖槽 `pcre2`，configure `--with-external-pcre`），不用
  PHP 内置的 `ext/pcre/pcre2lib`：GLib 等依赖也要 `libpcre2-8`，两份同时进进程会冲突。
  `dep:pcre2` 编译时带 `--enable-jit`，`pcre.jit` 和内置版一样可用。
- `install` / `update` / `plan` / `add` / `remove` 的通用语义见 [USER.md](USER.md)。

PHP 的 sapi、线程模型这类常用配置有专用参数；其余 configure 选项不需要为每个选项
增加 recipe 字段或 CLI 参数。

## 2. configure 附加参数

### 2.1 归属与命令行

PHP configure 里有些选项不属于 sapi，也没有必要单独抽象。例如：

```bash
./configure \
    --enable-embed \
    --enable-zts \
    --disable-zend-signals \
    --enable-zend-max-execution-timers
```

- `--enable-embed` 属于 sapi，用 `--sapi cli,embed` 表达，产物是 `lib/libphp.so`。
- `--enable-embed=static` 也用 sapi 表达：`--sapi cli,embed-static`，产物是
  `lib/libphp.a`（7.4 为 `lib/libphp7.a`）。一次 configure 只能产一种 embed，
  两个条目不能同时选。
- `--static` 是依赖库和组件的构建意向，不改变 sapi：它不会追加 `--enable-embed`，
  也不产出 `lib/libphp.a`。要静态 embed 库用上面的 `embed-static`。
- `--enable-zts` 属于线程模型，用 `--thread-safety zts` 表达。
- `--disable-zend-signals`、`--enable-zend-max-execution-timers` 没有专用参数，
  用 `--configure` 传给 configure。这两项在当前 PHP 8.6.0 源码上不能同时开启，
  见 [§2.6](#26-已知上游问题)；这里只说明各自的归属。

已经由 `--sapi` / `--thread-safety` 管理的选项继续用专用参数；`--configure` 是补充
入口，不替代它们。

命令行形式：

```text
--configure=ARG
```

```bash
phprt install php@8.6 --configure=--disable-zend-signals
```

- 每次一个参数，可重复。
- 值通常以 `-` 开头，必须写成 `--configure=ARG`；写成
  `--configure --disable-zend-signals` 会被 clap 当成未知选项。
- 只对 PHP 生效。其他产品使用时报错：

  ```text
  error: product:nginx@1.29.8 没有声明 configure 段，不能使用 --configure
  ```

- 在 `install` / `update` / `plan` 上接收；`add` / `remove` 沿用 state 里的参数。

### 2.2 生效与持久化

```text
CLI --configure > state.configure > 空
```

- 本次给了就整体替换 state 里记录的列表，不在旧列表上追加。
- 没给就沿用 state，所以后续 `install`、`update`、`add`、`remove` 都会继续使用。
- 只传 `--configure=`（空值）表示清空之前记录。
- 参数按给定顺序去重，保留第一次出现的位置；空值丢弃。

state 按安装目标和系列保存：

```json
{
  "thread_safety": "nts",
  "configure": ["--disable-zend-signals"]
}
```

没有参数时不写这个字段。

### 2.3 构建顺序

用户的参数按顺序追加在以下内容之后：

1. 产品 recipe 的 `configure`；
2. `configure_options`；
3. `--sapi` 生成的正向 / 禁用参数；
4. `--thread-safety` 生成的参数。

规则：

- 原样作为独立 argv 元素传给 configure，不展开 `{tree}` 等模板，也不经过 shell。
- 结果会去重，保留首次出现的参数。
- 用户参数在最后，所以可以用反向开关覆盖前面的默认值，例如传
  `--configure=--disable-filter` 覆盖 recipe 里的 `--enable-filter`。

`plan` 里可以直接看到追加结果：

```text
configure  --enable-cli
configure  --disable-cgi
configure  --disable-zend-signals
```

### 2.4 state、scheme 与导入

`scheme` / `scheme --lock` 都原样导出：

```bash
phprt install php@8.6 'curl=mode:static' --sapi 'cli' --thread-safety nts --configure=--disable-zend-signals
```

- 值含空格或引号时给值加 shell 引号：`--configure='--with-foo=a b'`。
- `scheme --lock` 只额外锁版本，不锁 configure 参数。
- 导出的命令可以原样粘贴执行；state 里已有同样的参数时，再执行会命中
  “方案与本次一致，没有改动”。

### 2.5 重编判定

附加参数属于构建输入，不算方案指纹：

```text
inputs  = recipe 构建参数 + 选中项 + 附加 configure 参数
scheme  = 组件选择 + 版本绑定 + 段选择
```

所以改 `--configure` 不会要求 `--reinstall`，也不会备份整棵安装树，而是走增量重编：

```text
已装版本不变，构建参数有变化：按签名增量重编，不备份原安装树
```

产品节点的构建签名本来就包含 configure 命令，参数变化会让这个节点重编。

### 2.6 已知上游问题

以下组合在 PHP 8.6 上不能构建（当前 catalog 的 8.6.0）：

```bash
phprt install php@8.6 \
  --configure=--disable-zend-signals \
  --configure=--enable-zend-max-execution-timers
```

失败点在 PHP 8.6.0 上游源码：

```text
Zend/zend_globals.h:332:26: error: field 'oldact' has incomplete type
  332 |         struct sigaction oldact;
```

原因：

- `--disable-zend-signals` 关闭 `ZEND_SIGNALS` 后，`Zend/zend_signal.h` 不再包含
  `<signal.h>`；
- `--enable-zend-max-execution-timers` 打开 `ZEND_MAX_EXECUTION_TIMERS` 后，
  `Zend/zend_globals.h` 仍然声明 `struct sigaction oldact`。

phprt 已经把两个参数按顺序传进 configure；问题在 PHP 8.6 的源码组合，不是参数传递
失败。需要这两个能力时，使用带修复的 PHP 8.6 源码或上游补丁。

本次在 PHP 8.6 上完整构建验证的是单参数组合：

```bash
phprt install php@8.6 --configure=--disable-zend-signals
```

另一个参数没有单独做完整构建验证。

### 2.7 验收

```bash
# 参数进入 php 的 configure，且排在段参数之后
phprt plan php@8.6 --json --configure=--disable-zend-signals

# 可重复
phprt plan php@8.6 --configure=--disable-zend-signals \
                   --configure=--disable-filter

# 非 PHP 产品必须失败
phprt plan nginx@1.29 --configure=--with-debug

# 真实安装后检查 configure 命令和 state
phprt install php@8.6 --configure=--disable-zend-signals
./.phprt/php-8.6.0/bin/php -i | grep -i "signal"
grep -A 2 '"configure"' .phprt/php-8.6/state.json

# scheme 导出，scheme --lock 同样带 --configure
phprt scheme php@8.6
phprt scheme php@8.6 --lock

# 不重复传参数，state 里的参数仍会生效
phprt install php@8.6
```

## 3. FrankenPHP

FrankenPHP 是 phprt 的产品：用户自己先装好带 embed 的 ZTS PHP，之后用
`--php-path` 指向这棵 PHP 树，phprt 按 xcaddy 的方式编译 FrankenPHP。

```bash
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13
```

phprt 不编译 PHP；xcaddy 和 Go 由 phprt 准备，`xcaddy build` 自己生成 Caddy 的 main
包并取 Go 模块。

### 3.1 边界

做：

- `frankenphp@1.14` 作为产品；一条版本线，对应
  `github.com/dunglas/frankenphp/caddy@v1.14.0`（它再依赖 frankenphp 本体）。
- 构建期工具 `go`、`xcaddy` 有最低版本要求：宿主满足就用宿主，否则 `go` 下载官方
  预编译包、`xcaddy` 用 `go install` 装到 `<build-dir>/tools/`。
- Go 固定 `GOTOOLCHAIN=local`，版本由工具解析决定，不让 go 自己再拉工具链。
- 构建统一走 xcaddy，不用源码里的 `caddy/frankenphp` 直接 `go build`。
- 每个 `--with` 都写死版本；FrankenPHP 本身和三个 Caddy 模块的版本写在产品
  `packages/product/frankenphp/frankenphp.star` 与 `package.toml` 里，不经过 catalog。
- phprt 额外处理的只有依赖：准备 `watcher-c` 和 `brotli` 的 include / lib /
  pkg-config，让 xcaddy 的 cgo 编译能链接到它们，保留文件监听和 Brotli 压缩。
- `--php-path` 只指向已经装好的 PHP；PHP 的编译、升级、重装都由用户自己执行。

不做：

- 不因为装 FrankenPHP 自动编译、下载或升级 PHP。
- 不从 `php@8.5` 的 state 推断路径，不猜 `.phprt/php-*` 里哪一棵树。
- 不生成 Caddyfile，不启服务，不做运行镜像（见
  [../plan/RUNTIME-IMAGE.md](../plan/RUNTIME-IMAGE.md)）。
- 不从 catalog 下载 FrankenPHP 源码；源码仍由 xcaddy 从 Go module proxy 取，
  见 [../plan/FRANKENPHP-DEFERRED.md](../plan/FRANKENPHP-DEFERRED.md)。

### 3.2 用法

PHP 和 FrankenPHP 分两步：先编译带 embed 的 ZTS PHP，再把 PHP 树的路径交给
FrankenPHP。

#### 3.2.1 先编译 PHP

按 [§1](#1-安装-php) 安装，并加上 FrankenPHP 需要的 sapi 和线程模型：

```bash
phprt install php@8.5 \
  --configure=--disable-zend-signals \
  --configure=--disable-filter \
  --thread-safety 'zts' \
  --sapi 'cli,embed' \
  --reinstall
```

装好后的树是 `.phprt/php-8.5.13/`（具体补丁按 `php@8.5` 解析）。

- `--sapi 'cli,embed'`：shared embed，FrankenPHP 链接 `lib/libphp.so`。
- 或者 `--sapi 'cli,embed-static'`：static embed，FrankenPHP 链接 `lib/libphp.a`；
  phprt 按 PHP 树里实际存在的库自动选择，两个 SAPI 不能同时选。
- `--thread-safety 'zts'`：FrankenPHP 需要 ZTS。
- `--configure=--disable-zend-signals`：FrankenPHP 文档推荐。
- `--configure=--disable-filter`：本次 PHP 组合带的开关；filter 不是 FrankenPHP
  必需项。
- `--reinstall`：PHP 已经装过、或要改 sapi / 线程模型时用它重建。

> PHP 8.6.0 上 `--disable-zend-signals` 和 `--enable-zend-max-execution-timers`
> 同时打开编不过，见 [§2.6](#26-已知上游问题)；本流程只用前者。

#### 3.2.2 Go 与 xcaddy

`go` 和 `xcaddy` 都由 phprt 准备，不需要宿主安装：

- `go` 要求 `>= 1.27`。宿主满足就用宿主；否则按 `packages/tools/go/source.toml`
  下载官方预编译包，解压到 `<build-dir>/tools/go-1.27.5-<签名前 8 位>/`，不再复制一份。
- `xcaddy` 要求 `>= 0.4.7`。宿主满足就用宿主；否则用解析到的 Go 执行
  `go install github.com/caddyserver/xcaddy/cmd/xcaddy@v0.4.7`，装到
  `<build-dir>/tools/xcaddy-0.4.7-<签名前 8 位>/`；无源码工具版本来自
  `packages/tools/xcaddy/package.toml` 的 `version`。

两者都在工具解析阶段完成，`plan` 能看到实际版本：

```bash
phprt plan frankenphp@1.14 --php-path=./.phprt/php-8.5.13
# tools  go 1.27.5 (store) -> .../tools/go-1.27.5-<build_id>
#        xcaddy 0.4.7 (store) -> .../tools/xcaddy-0.4.7-<build_id>
```

Go 的私有环境：

- `goruntime` 决定用哪个 go：`auto`（默认）构建环境里有满足版本的就用，`local`
  只用本地安装 / 下载的，`system` 只用构建环境里的、不满足直接报错。
- `GOROOT` 只在用 phprt 装的 Go 时指向安装前缀；宿主 Go 时这一项跳过，保留宿主值。
- `gocache` 决定三个缓存目录（`GOCACHE` / `GOMODCACHE` / `GOPATH`）：`local`（默认）
  放 `<build-dir>/goruntime/`，`system` 用构建环境自己的，`auto` 跟随实际用的 Go。
- `GOTOOLCHAIN=local` 固定用解析到的那一版工具链，不让 go 自己再下载。
- `GOPROXY` 默认沿用宿主 go 的配置；要在构建时覆盖，在 `phprt.toml` 写（只在
  本机生效可以写进 `phprt.local.toml`，见 [USER.md](USER.md) 的「项目配置」）：

```toml
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
```

`disable`（默认）时完全沿用宿主配置；`enable` 且 `goproxy` 为空时加载配置报错。
注入只发生在构建子进程，不改 `go env -w`，不进签名。

#### 3.2.3 再装 FrankenPHP

```bash
phprt plan    frankenphp@1.14 --php-path=./.phprt/php-8.5.13
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13
```

目标要写成 `安装目标@系列`，即 `frankenphp@1.14`；只写 `frankenphp` 会报
「目标要写成 产品@系列」。

结果：

```text
.phprt/frankenphp-1.14.0/bin/frankenphp
```

```bash
./.phprt/frankenphp-1.14.0/bin/frankenphp version
./.phprt/frankenphp-1.14.0/bin/frankenphp list-modules \
  | grep -E 'frankenphp|http.handlers.mercure|http.handlers.vulcain|http.encoders.br'
```

`--php-path` 在 `install`、`update`、`plan` 上接收；`add` / `remove` 只改组件，
沿用 state 里的值。首次安装（state 里还没有值）必须显式给；之后省略就沿用 state。
相对路径按 `--root` 解析，写进 state 时存绝对路径。路径含空格时直接报错；
`~` 不展开。

### 3.3 --php-path 输入与校验

`--php-path` 是 FrankenPHP 自己的 domain 声明，不是依赖，也不是通用产品输入：

```python
# packages/product/frankenphp/frankenphp.star
DOMAIN = {
    "php_path": {
        "flag": "php-path",
        "required": True,
        "kind": "dir",
        "bin": True,
        "desc": "已经装好的 PHP 树，需要 bin/php、bin/php-config 和 lib/libphp.so 或 lib/libphp.a",
        "hint": [
            "先安装带 embed 的 ZTS PHP，例如：",
            "phprt install php@8.5 --sapi cli,embed --thread-safety zts",
            "静态 embed：phprt install php@8.6 --sapi cli,embed-static --thread-safety zts",
        ],
    },
}
TARGET = product(..., domain = DOMAIN)
```

- 输入由产品 recipe 的 domain 段声明并校验；bundle 不写 `[php_path]`。
- 必填缺失时直接报错：

  ```text
  error: product:frankenphp@1.14.0 需要 --php-path
          已经装好的 PHP 树，需要 bin/php、bin/php-config 和 lib/libphp.so 或 lib/libphp.a
          先安装带 embed 的 ZTS PHP，例如：
          phprt install php@8.5 --sapi cli,embed --thread-safety zts
          静态 embed：phprt install php@8.6 --sapi cli,embed-static --thread-safety zts
  ```

- 只接受声明过的输入：其他产品传 `--php-path` 报「没有声明 php_path 输入」。
- `--php-path=` 空值视为缺失，不能用来清空必填输入。

校验全部只读，不修改 PHP 树：

| 检查 | 失败信息（要点） |
| --- | --- |
| `{php_path}/bin/php-config` 存在且可执行 | `php-path 下没有可执行的 .../bin/php-config` |
| `{php_path}/bin/php` 存在且可执行 | `php-path 下没有可执行的 .../bin/php` |
| `lib/libphp.so` 或 `lib/libphp.a` 至少一个存在 | `PHP 没有 embed：缺 .../lib/libphp.so 或 .../lib/libphp.a；...` |
| `php-config --version` >= 8.2 | `FrankenPHP 需要 PHP >= 8.2，当前是 8.1.x` |
| `php -i` 里 `Thread Safety => enabled` | `FrankenPHP 需要 ZTS PHP；用 --thread-safety zts 重装` |

`bin = True` 表示构建环境把这个输入下的 `bin` 前置到 `PATH`，排在安装树
`{tree}/bin` 和工具 `bin` 之前；宿主 `PATH` 仍在最后兜底。FrankenPHP 里的
`php-config` 因此只可能来自 `--php-path` 指定的树。

### 3.4 源码与版本

当前不往 catalog 加 `[frankenphp]` 条目：源码由 xcaddy 从 Go module proxy 拉取，
版本写在产品包 `packages/product/frankenphp/package.toml` 里：

```toml
series = "1.14"
version = "1.14.0"
```

固定这些模块：

| 模块 | 版本 |
| --- | --- |
| `github.com/dunglas/frankenphp/caddy` | `v1.14.0` |
| `github.com/dunglas/mercure/caddy` | `v1.1.6` |
| `github.com/dunglas/vulcain/caddy` | `v1.4.6` |
| `github.com/dunglas/caddy-cbrotli` | `v1.0.1` |

- `--with` 不带版本时会取最新，和 `1.14` 的组合可能漂移；每个模块都写死版本。
- Caddy 本身由 xcaddy 的 `build` 选择（`frankenphp/caddy` 的 `go.mod` 要求
  `github.com/caddyserver/caddy/v2`）；phprt 不写 Caddy 版本，也不下载 Caddy。
- 升级补丁时改 `package.toml` 的 `version` 和四个 `--with` 版本，并跑一次完整构建。
- 依赖和工具也按 Package 布局：`packages/dep/watcher/`（`source.toml` 带 `0.14` 线）、
  `packages/tools/go/`（`source.toml` 带预编译包）和 `packages/tools/xcaddy/`
  （`package.toml` 的 `version = "0.4.7"`）；FrankenPHP 的版本不经过 `source.toml`，
  也不经过 catalog。
- 第一次构建需要联网拉 Go 模块，缓存在 [§3.9](#39-go-module-缓存与离线) 的 module cache 里。

### 3.5 构建行为

产品 recipe 没有 `./configure`，也没有源码包；`make` 直接调用 `xcaddy build`，
产物是 `bin/frankenphp`。

- `CGO_CFLAGS` / `CGO_LDFLAGS` 从 `php-config --includes` / `--ldflags` / `--libs`
  和 `{input:php_path}` 取；watcher、brotli 的 `-I`、`-L` 由依赖补上。
- 构建标签是 `nobadger,nomysql,nopgx,deprecated_topic,deprecated_claim`，不额外加
  `nowatcher` / `nobrotli`。
- 链接时写绝对 rpath：xcaddy 编完会立刻执行 `frankenphp version` 验证，这时
  `deploy_libs` 还没把依赖收进 `lib/phprt`；安装完成后再由 `runtime.rpath` 改成
  `$ORIGIN` 相对路径。
- Brotli 走 `#cgo pkg-config: libbrotlicommon libbrotlidec libbrotlienc`；
  `PKG_CONFIG_PATH` 由依赖自动注入。
- `toolchain` 只声明 `gcc`：需要 C++ 的是依赖 watcher 和自建的 patchelf，它们在自己的
  recipe 里声明 `gxx`（见 [TOOLS.md](../design/TOOLS.md) §1.1）。
- profile 的 `tools` 是宿主命令；patchelf 是 phprt 安装期工具，写在 `packages/install-tools.toml`：

  ```python
  tools = [
      "go",
      "xcaddy",
      tool("pkg-config", min = "0.29"),
      "sh",
  ]
  ```

### 3.6 依赖

FrankenPHP 1.14 依赖 `github.com/e-dant/watcher` 的 C 库。
`packages/dep/watcher/source.toml` 有 `0.14` 线（0.14.5，源码按 C 库目录声明的
`release/0.14.5` 归档）；`packages/dep/watcher/watcher.star` 不走上游 cmake，
直接编 C 接口，产物是 `lib/libwatcher-c.so` 和 `include/wtr/watcher-c.h`。

brotli 复用 nginx 的 `brotli` 依赖；Caddy 的 `caddy-cbrotli` 通过 pkg-config
找它。bundle 默认依赖：

```toml
# bundles/product/frankenphp/frankenphp@1.14.toml
[product]
product = "frankenphp"
series = "1.14"
package_name = "frankenphp"
tag = "default"

[deps]
watcher = "0.14"
brotli = "1.2"
```

### 3.7 运行时

FrankenPHP 链接**外部** PHP 树里的 embed 库，不把 PHP 复制进自己的安装树。
PHP 树里有 `lib/libphp.so` 时按 shared 链接，只有 `lib/libphp.a` 时按 static 链接；
两者都有时优先 shared：

```python
runtime = runtime(
    lib_dir = "lib/phprt",
    rpath = {
        "bin/*": "{input:php_path}/lib:{input:php_path}/lib/phprt",
    },
)
```

- watcher / brotli 从各自 dep 收进 `lib/phprt`；`bin/frankenphp` 指向 `lib/phprt`
  的 `$ORIGIN` rpath 由布局自动生成，不写在 recipe 里。
- `{input:php_path}/lib` 用来找 `libphp.so`；static embed 时用同一目录下的
  `libphp.a`，依赖库路径由 `php-config --ldflags` 带出。PHP 产品构建时会把完整
  依赖 `-L` 路径（含 libcurl / libzip 传递依赖的 bzip2、xz、zstd）写进
  `php-config --ldflags`。
- `{input:php_path}/lib/phprt` 用来找 shared embed 时 `php-config --libs` 带出的依赖。
- PHP 用 `--static --sapi cli,embed-static --thread-safety zts` 构建、FrankenPHP
  再带 `--static` 安装时，PHP 依赖和 watcher / brotli 都静态链入 `bin/frankenphp`；
  `ldd` 只剩系统运行库（实测 `libm` / `libstdc++` / `libresolv` / `libgcc_s` / `libc`）。
- PHP 树被删、搬家或重编到新版本后，FrankenPHP 需要重新链接；
  重新执行 `install frankenphp@1.14 --php-path=<新路径> --reinstall`。
- 同一个路径下把 PHP 从 shared embed 换成 static embed（或反过来）也要
  `--reinstall`；构建签名只记录 PHP 路径，不扫描树内容。

`deploy_libs` 的 rpath 模板支持 `{input:NAME}`，和 [§3.3](#33---php-path-输入与校验)
的输入是同一份值。

### 3.8 state 与 scheme

state 示例：

```json
{
  "product": "frankenphp",
  "series": "1.14",
  "installed_version": "1.14.0",
  "inputs": {
    "php_path": "/home/z/testphp/phprtv3/.phprt/php-8.5.13"
  }
}
```

- `add` / `remove` 不改 `inputs`。
- `install` / `update` 显式给 `--php-path` 时覆盖；不给时沿用 state。
- state 里出现产品没声明的输入时，加载报错，不静默忽略。

`scheme` 和 `scheme --lock` 都导出输入：

```bash
phprt scheme frankenphp@1.14
# phprt install frankenphp@1.14 --php-path=/home/z/testphp/phprtv3/.phprt/php-8.5.13
```

- 路径含空格时加 shell 引号；含空格的值在解析阶段就会被拒绝。
- `--lock` 只额外锁版本，不改变输入。
- 导出的命令可以原样执行；state 里已有同样的路径时命中
  「方案与本次一致，没有改动」。

`php_path` 是构建输入，不是方案指纹：

```text
inputs  = recipe 构建参数 + 选中项 + 产品输入 + 附加 configure 参数
scheme  = 组件选择 + 版本绑定 + 段选择
```

所以改 `--php-path` 不会要求 `--reinstall`，走增量重编；`marker` 记录的 inputs
变化时按新签名重编。PHP 树的内容（换 PHP 补丁、重编扩展）不在签名里；用户重装
PHP 后要显式 `--reinstall`。

通用 state 字段见 [USER.md](USER.md)。

### 3.9 Go module 缓存与离线

- Go 工具链由 phprt 管：`goruntime` 决定用构建环境里的 Go（`auto` / `system`）还是
  本地安装 / 下载的（`local`）；本地没有时下载官方预编译包到
  `<build-dir>/tools/go-<版本>/`，`GOROOT` 指向那里。
- `gocache = "local"`（默认）时，`GOCACHE` / `GOMODCACHE` / `GOPATH` 在
  `<build-dir>/goruntime/{gocache,gomodcache,gopath}`，跨产品和 Go 版本共享，
  不写进产品树；`system` 时三项都不注入，用构建环境自己的；`auto` 跟随实际用的 Go。
  xcaddy 自己编译时也用同一份。
- `GOPROXY` 由配置文件的 `goproxy_enable` / `goproxy` 决定（`phprt.toml` 或本机覆盖的
  `phprt.local.toml`）；`disable` 时沿用宿主 go 的配置。注入只发生在构建子进程，
  不改 `go env -w`，不进签名。
- 第一次构建（`go install` 装 xcaddy，xcaddy 再拉 Caddy / FrankenPHP / mercure /
  vulcain / cbrotli）需要联网；之后用同一份 module cache，`--offline` 在缓存齐全
  时可以重编。`--offline` 只约束 phprt 自己的下载器，不阻止 `go` / `xcaddy`
  访问网络。
- `--downloads` 只下载 watcher、brotli 和 Go 预编译包；xcaddy 与 Go 模块在第一次
  `install` 时拉取。缓存为空时 `--offline` 报错，提示先联网装一次。

### 3.10 验收

工具由 phprt 准备；宿主有满足版本时优先用宿主：

```bash
phprt plan frankenphp@1.14 --php-path=./.phprt/php-8.5.13
# tools  go 1.27.5 (store) -> .../tools/go-1.27.5-<build_id>
#        xcaddy 0.4.7 (store) -> .../tools/xcaddy-0.4.7-<build_id>
```

`plan` 只预览，不会因为缺 go / xcaddy 失败；缺的命令显示为待构建。

强制走私有 Go 并自动装 xcaddy（`go`、`xcaddy` 都不在 PATH）：

```bash
env PATH=/home/z/.local/bin:/usr/bin:/bin \
  phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13
# [tool] go 1.27.5 下载中 / 解压 / 完成
# [tool] xcaddy 0.4.7 命令（go install ...@v0.4.7）
```

解析与安装：

```bash
# 1. 先编译带 embed 的 ZTS PHP（同 §3.2.1）
phprt install php@8.5 \
  --configure=--disable-zend-signals \
  --configure=--disable-filter \
  --thread-safety 'zts' \
  --sapi 'cli,embed' \
  --reinstall

# 2. 再装 FrankenPHP，--php-path 指向上一步的 PHP 树
phprt plan    frankenphp@1.14 --php-path=./.phprt/php-8.5.13
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13

./.phprt/frankenphp-1.14.0/bin/frankenphp version
./.phprt/frankenphp-1.14.0/bin/frankenphp list-modules \
  | grep -E 'frankenphp|http.handlers.mercure|http.handlers.vulcain|http.encoders.br'
```

运行：

```bash
mkdir -p /tmp/fp-test
printf '<?php echo "ok ", PHP_VERSION, " ZTS=", (int)ZEND_THREAD_SAFE;' > /tmp/fp-test/index.php
./.phprt/frankenphp-1.14.0/bin/frankenphp php-server --listen 127.0.0.1:18080 --root /tmp/fp-test
curl -s http://127.0.0.1:18080/
```

必须失败的情况：

```bash
phprt --root /tmp/fp-empty install frankenphp@1.14              # 空 state 缺 --php-path
phprt install frankenphp@1.14 --php-path /nonexistent          # 路径不存在
phprt install frankenphp@1.14 --php-path ./.phprt/php-8.5.13   # NTS PHP 应报错
phprt install php@8.5 --php-path ./.phprt/php-8.5.13           # 产品没声明输入
```

状态与复现：

```bash
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13   # 应提示没有改动
phprt install frankenphp@1.14                                  # 沿用 state 的 php_path
phprt scheme frankenphp@1.14
phprt scheme frankenphp@1.14 --lock
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13 --offline
```

同时确认安装 FrankenPHP 时没有编译 PHP：构建日志里不出现 `product:php@...`，
只出现 `dep:watcher` / `dep:brotli` / `product:frankenphp`；
go 和 xcaddy 都是宿主工具，只出现在 tools 报告里，不产生构建节点。

再确认没有走 catalog 下载 FrankenPHP 源码：

```bash
grep -rn 'frankenphp' packages --include=source.toml   # 应无输出
```

版本来自 `packages/product/frankenphp/package.toml` 的 `version`，`show` 和 `scheme` 里应显示 `1.14.0`。

## 4. 扩展

### 4.0 添加、移除和编译方式

持久加入当前项目用 `add`，它写进方案并立即增量构建；安装或升级时一并选择组件用
`install --component`，成功后的最终方案写进 `state.components`；只预览用
`plan --component`，不写状态：

```bash
phprt add php@8.5 swoole
phprt add php@8.5 xdebug
phprt install php@8.5
phprt remove php@8.5 xdebug            # 只删 ini，.so 和 build/ 保留
```

内置扩展要写明 `static` 或 `shared`。`static` 编进 PHP 本体，加删都要重编；`shared`
只多编一个 `.so` 和 ini：

```bash
phprt add php@8.5 'gd=mode:shared'
phprt install php@8.5 --component 'curl=mode:shared,dep:libcurl[ssl,nghttp2]'
```

feature 和依赖转授写在组件选择里：

```bash
phprt install php@8.5 --component gd
phprt install php@8.5 --component 'gd=dep:jpeg[simd]'
# x86_64 的 bundle 默认开 SIMD；`-simd` 显式关掉，得到非 simd 的 libjpeg-turbo 条目
phprt install php@8.6 --component 'gd=mode:shared,dep:jpeg[-simd]'
phprt install php@8.5 --component 'gd=feature:[jpeg,webp,freetype,avif]'

# 8.6 的 gd 新后端
phprt install php@8.6 --component 'gd=feature:[jpeg,webp,freetype,tiff,heif,imagequant,uhdr]'
```

组件版本线用 `version:`，选的是线，不是补丁号：

```bash
phprt install php@7.4 --component swoole              # swoole 4.8 + openssl 1.1.1
phprt install php@8.2 --component swoole=version:6.0
phprt install php@8.5 --component swoole --dep openssl=4.0
phprt install php@8.5 --component swoole=version:4.8  # 失败：4.8 不支持 8.5
```

`version:` 只用于有独立版本线的扩展；bundled 扩展没有自己的版本线，依赖库的线用
`--dep`。显式传入的 `version:` / `--dep` 会写进 `state.bindings`，后续不带参数时仍沿用；
只预览、不改项目方案时用 `plan --component`。

`parallel` 只支持 ZTS PHP，recipe 通过组件约束禁止 NTS：

```bash
phprt plan php@8.6 --component parallel
# error[parallel-zts]: 组件 parallel 只支持 thread-safety=zts，当前 php@8.6 是 nts ...

phprt plan php@8.6 --thread-safety zts --component parallel
phprt install php-zts-embed@8.6 --component parallel
```

`plan` 的 `constraints` 段显示 `thread_safety:nts  only zts  ← parallel(shared)  [parallel-zts]`；
NTS 在下载/构建前失败，`remove` 仍允许清理不兼容组件。

### 4.1 PHP 8.6 扩展矩阵

实测方法：用 `php-8.6.0` 正式版源码构建最小 CLI，安装头文件和 `phpize`，逐个执行
`phpize`、`configure`、`make`。外部依赖扩展只做到编译阶段。「可编译」只表示
`phpize` + `make` 通过，不代表运行时功能全部验收。

| 扩展 | 最新版本 | 结果 | 处理 |
| --- | --- | --- | --- |
| opcache | 随 PHP 8.6.0 | 上游强制静态编入、总是加载；`phpize` 不产出 `opcache.so` | 已作为默认组件登记；不能 `remove` 扩展本身 |
| ssh2 | 1.6.1 | 编译通过，模块可加载 | 已加入 `1.6` 线，并写入 8.6 bundle |
| ast | 1.1.4 | 编译通过，模块可加载；`ast\parse_code()` 可用 | 已加入 `1.1` 线，并写入 7.4～8.6 bundle |
| amqp | 2.3.0 | 编译通过，模块可加载；`AMQPConnection` 可用 | 已加入 `2.3` 线，并写入 7.4～8.6 bundle |
| mongodb | 2.6.0 | 编译通过，模块可加载；`MongoDB\Driver\Manager` 可用 | 已加入 `2.6` 线，并写入 8.2～8.6 bundle；使用源码包自带 libbson / libmongoc |
| opentelemetry | 1.5.0 | 编译通过，模块可加载；`opentelemetry` 扩展可用 | 已加入 `1.5` 线，并写入 8.0～8.6 bundle |
| mailparse | 3.2.2 | 编译通过，模块可加载；`mailparse_msg_parse()` 可用 | 已加入 `3.2` 线，并写入 7.4～8.6 bundle |
| zstd | 0.19.1 | 7.4～8.6 编译、安装、压缩往返通过 | 已加入 `0.19` 线，并写入 7.4～8.6 bundle；使用树内 `zstd` 依赖 1.6，组件身份与源码段为 `php-zstd` |
| brotli | 0.21.1 | 7.4～8.6 编译、安装、压缩往返通过 | 已加入 `0.21` 线，并写入 7.4～8.6 bundle；使用树内 `brotli` 依赖 1.2，组件身份与源码段为 `php-brotli` |
| lz4 | 0.8.2 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`lz4_compress` / `lz4_uncompress`（block / raw / frame）往返通过 | 已加入 `0.8` 线，并写入 7.4～8.6 及各 full-ext bundle；使用树内 `lz4` 依赖 1.10，组件内部键与源码段按 `(php, lz4)` 自动生成为 `php-lz4`，与 dep `lz4` 分属组件 / 依赖作用域；不编源码包自带 lz4 拷贝；进入 `php-full-ext@8.6` 默认组件 |
| uuid | 1.3.0 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`uuid_create()` / `uuid_is_valid()` / `uuid_compare()` / `uuid_type()` / `uuid_variant()` / `uuid_parse()` / `uuid_unparse()` / `uuid_time()` 通过 | 已加入 `1.3` 线并写入 7.4～8.6 及各 full-ext bundle；新增树内 `libuuid` 依赖 1.0 （static-php fork 1.0.3 固定提交，CMake 构建 shared/static），`--with-uuid={dep:libuuid}`；`prepare` 保留显式目录并在 PHP 7.4 绕过 GCC 15 下 `PHP_CHECK_FUNC_LIB` 隐式 int 探测失败；fork 不含可选的 `uuid_generate_md5` / `uuid_generate_sha1` / v6/v7 支持，对应 PECL 测试跳过；进入 `php-full-ext@8.6` 默认组件 |
| decimal | 2.0.1 | 8.2～8.6 编译安装、最小安装 shared / `--static` 通过；`Decimal\Decimal` 运算、`Decimal\Rational`、`Decimal::valueOf()` 烟测通过 | 已加入 `2.0` 线并写入 8.2～8.6 及各 full-ext bundle；新增树内 `libmpdec` 依赖 4.0（4.0.1 autoconf 构建 shared/static），`--enable-decimal --with-libmpdec-path={dep:libmpdec}`；`prepare` 统一 module entry 符号名供 static fold，PHP 8.6 替换已删除的 `ZEND_PARSE_PARAMS_THROW` / `INI_INT`；进入 `php-full-ext@8.6` 默认组件 |
| xlswriter | 3.0.0 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`Vtiful\Kernel\Excel` 多 sheet 写入、公式缓存和 reader 读回通过 | 已加入 `3.0` 线并写入 7.4～8.6 及各 full-ext bundle；随包 libxlsx / reader / expat / minizip，复用 `zlib` 1.3 依赖槽，`prepare` 用 `pkg-config --variable=libdir zlib` 链接树内 zlib，PHP 8.6 包装 `php_idate()` 新签名；可选 `openssl` feature 默认关闭；进入 `php-full-ext@8.6` 默认组件 |
| simdjson | 4.0.0 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`simdjson_is_valid()` / `simdjson_decode()` / `key_value` / `key_exists` / `key_count` 与异常类型烟测通过 | 已加入 `4.0` 线并写入 7.4～8.6 及各 full-ext bundle；无外部库，随包 C++17 simdjson；`prepare` 兼容 static fold 的 PHP 版本探测、显式声明 `ZEND_MOD_REQUIRED("spl")` 保证 `SimdJsonException` 父类，PHP 8.6 展开已移除的 `EMPTY_SWITCH_DEFAULT_CASE()`；进入 `php-full-ext@8.6` 默认组件 |
| maxminddb | 1.15.0 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；官方 IPv4/IPv6 MaxMind DB 测试库 metadata/get/getWithPrefixLen/异常烟测与上游 3 个 PHPT 通过 | 已加入 `1.15` 线并写入 7.4～8.6 及各 full-ext bundle；新增树内 `libmaxminddb` 1.14（1.14.1 CMake shared/static）并在各 Bundle `[deps]` 声明，`--with-maxminddb`；`prepare` 展平 PECL 1.15 的 `ext/` 源码布局；PECL 不含 bundled 子模块，`--with-maxminddb-bundled` / `--enable-maxminddb-debug` 记 ignored；进入 `php-full-ext@8.6` 默认组件 |
| snappy | 0.2.3 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；固定压缩向量与压缩/解压往返、非法输入警告烟测及上游 6 个有效 PHPT 通过 | 已加入 `0.2` 线并写入 7.4～8.6 及各 full-ext bundle；新增树内 `snappy` 1.3（1.3.1 CMake shared/static）并在各 Bundle `[deps]` 声明，`--enable-snappy --with-snappy-includedir={dep:snappy}`；组件 `env = {"LIBS": "-lstdc++"}` 供静态链接 C++ 库；进入 `php-full-ext@8.6` 默认组件 |
| uv | 0.3.1 | 8.0～8.6 编译安装、最小安装 shared / `--static` 通过；uv_async / uv_timer、Socket 经 uv_tcp_open 读写与 stream 资源 uv_poll 烟测通过，上游 PHPT 54 PASS / 2 SKIP（tty 用例另在 pty 通过） | 已加入 `0.3` 线并写入 8.0～8.6 及各 full-ext bundle；新增树内 `libuv` 1.53（1.53.0 CMake shared/static）并在各 Bundle `[deps]` 声明，`needs = ["libuv", component("sockets")]`，`--with-uv={dep:libuv}`；组件 `env = {"LIBS": "-lpthread -ldl -lrt -lm"}` 供静态链接 libuv.a；无需 prepare 补丁；进入 `php-full-ext@8.6` 默认组件 |
| yac | 3.0.3 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；set/get/add/delete、多键/前缀、数组/对象/二进制往返、压缩与 flush 烟测通过，上游 PHPT 61 PASS / 9 SKIP | 已加入 `3.0` 线并写入 7.4～8.6 及各 full-ext bundle；无外部依赖，3.0 起随包 LZ4（无 fastlz dep / igbinary feature），`--enable-yac`，`--enable-debug` / `--with-system-lz4` 记 ignored；`prepare` 在 7 个底层文件补 `php_config.h` 包含供 static fold 使用；进入 `php-full-ext@8.6` 默认组件 |
| xz | 1.2.2 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`xzencode` / `xzdecode` 与 `xzopen` / `xzwrite` / `xzpassthru` 流式烟测通过 | 已加入 `1.2` 线并写入 7.4～8.6 及各 full-ext bundle；`--with-xz` 通过树内 `xz` 依赖的 pkg-config 链接 liblzma，依赖槽仍叫 `xz`，组件内部键/源码段自动为 `php-xz` |
| fastchart | 1.9.0 | 8.1～8.6 编译安装、最小安装 shared / `--static` 通过；默认 PNG/JPEG/WebP 全关，SVG 烟测通过；`feature:[png,jpeg,webp]` 在 shared 8.1～8.6 与 `--static` 8.5 / 8.6 通过 PNG/JPEG/WebP 烟测 | 已加入 `1.9` 线并写入 8.1～8.6 及各 full-ext bundle；`needs = ["freetype"]`，PNG / JPEG / WebP 输出为默认关闭的 feature（`--with-fastchart-libpng` / `libjpeg` / `libwebp`），上游默认由 pkg-config 自动探测，recipe `prepare` 加显式开关并补齐 PHP 8.1+ 版本检测；不默认开启可选图像库 |
| mysqlnd_ed25519 | 1.0.2 | 8.2～8.6 编译安装、shared 及随 PHP `--static` 组合加载通过（插件仍为 shared `.so`）；`mysqli` / `mysqlnd` 加载与 `--ri` 通过；真实 MariaDB 认证待补 | 已加入 `1.0` 线并写入 8.2～8.6 及各 full-ext bundle；复用 PHP `mysqlnd`（通过 `component("mysqli")` 隐式启用，不登记 mysqlnd 组件）、`libsodium`、`openssl`；PHP 8.6 `mysqlnd` auth callback 去掉 `session_options` 参数，由 `prepare` 按 `PHP_VERSION_ID` 兼容；静态折叠不支持，仅 shared |
| mysqlnd_parsec | 1.0.2 | 8.2～8.6 编译安装、shared 及随 PHP `--static` 组合加载通过（插件仍为 shared `.so`）；`mysqli` / `mysqlnd` 加载与 `--ri` 通过；真实 MariaDB 认证待补 | 已加入 `1.0` 线并写入 8.2～8.6 及各 full-ext bundle；复用 PHP `mysqlnd`（通过 `component("mysqli")` 隐式启用）、`libsodium`、`openssl`；与 ed25519 共用 PHP 8.6 auth callback 兼容处理；仅 shared |
| inotify | 3.0.1 | 7.4～8.6 编译安装、`inotify_init()` 通过 | 已加入 `3.0` 线，并写入 7.4～8.6 bundle；仅 Linux（recipe 用 `PLATFORM` 限制） |
| dio | 0.3.0（8.0+）/ 0.2.2（7.4） | 7.4～8.6 编译安装、`dio_open()` / `dio_write()` 通过 | 已加入 `0.3` 线（8.0～8.6）与 `0.2` 线（7.4），并写入各系列 bundle |
| ev | 1.3.1（8.0+）/ 1.1.5（7.4） | 7.4～8.6 编译安装、`EvLoop` 可用 | 已加入 `1.3` 线（8.0～8.6）与 `1.1` 线（7.4），并写入各系列 bundle；复用默认 bundle 的 `sockets` |
| excimer | 1.2.8 | 7.4～8.6 编译安装、`ExcimerTimer` 可用 | 已加入 `1.2` 线，并写入 7.4～8.6 bundle |
| deepclone | 0.8.14 | 8.2～8.6 编译安装、`deepclone_to_array()` / `deepclone_from_array()` 通过 | 已加入 `0.8` 线，并写入 8.2～8.6 bundle；上游最低 PHP 8.2，7.4～8.1 不声明 |
| spx | 0.4.22 | 7.4～8.5 编译安装、`spx_profiler_start()` 通过；上游明确 `< 8.6`，不支持 8.6 | 已加入 `0.4` 线，并写入 7.4～8.5 bundle；依赖既有 `zlib` 依赖槽（`--with-zlib-dir={dep:zlib}`），不进 8.6 full-ext |
| xhprof | 2.3.10 | 7.4～8.6 编译安装、`xhprof_enable()` / `xhprof_disable()` 通过 | 已加入 `2.3` 线，并写入 7.4～8.6 bundle；PECL 包源码在 `extension/`，recipe `prepare` 复制到根目录 |
| xattr | 1.4.2 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`xattr_set()` / `xattr_get()` / `xattr_list()` / `xattr_remove()` / `xattr_supported()` 与 CREATE/REPLACE、二进制值烟测通过 | 已加入 `1.4` 线，并写入 7.4～8.6 及各 full-ext bundle；无外部依赖（glibc `sys/xattr.h`），仅 Linux；进入 `php-full-ext@8.6` 默认组件 |
| lzf | 1.7.1 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`lzf_compress()` / `lzf_decompress()` / `lzf_optimized_for()` 与 `lzf.compress` 流过滤器分块、损坏数据 warning 烟测通过 | 已加入 `1.7` 线，并写入 7.4～8.6 及各 full-ext bundle；无外部依赖（随包 liblzf），`--enable-lzf`，`--enable-lzf-better-compression` / `--with-liblzf` 记 ignored；进入 `php-full-ext@8.6` 默认组件 |
| timezonedb | 2026.6 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`timezone_version_get()` 为 `2026.6`，`DateTimeZone` / `date` 行为烟测通过 | 已加入 `2026` 线，并写入 7.4～8.6 及各 full-ext bundle；无外部依赖（随包 tzdata 数据，生成头文件约 6.5MB），`--enable-timezonedb`；进入 `php-full-ext@8.6` 默认组件 |
| apfd | 1.0.3 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`php -S` 内置服务器验证 PUT/PATCH URL-encoded 与 multipart 上传、POST 保持原生行为烟测通过 | 已加入 `1.0` 线，并写入 7.4～8.6 及各 full-ext bundle；无外部依赖、无 INI，`--enable-apfd`；进入 `php-full-ext@8.6` 默认组件 |
| json_post | 1.1.0 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`php -S` 内置服务器验证 POST `application/json` / `text/json`、flags、畸形 JSON 错误配置，以及加载 `apfd` 时 PUT/PATCH JSON 联合解析烟测通过 | 已加入 `1.1` 线，并写入 7.4～8.6 及各 full-ext bundle；无外部库，依赖内置 `json`，`--enable-json-post`；PHP 8.6 `prepare` 适配 `error_details.code` 与 `zval_ptr_dtor_nogc`；进入 `php-full-ext@8.6` 默认组件 |
| raphf | 2.0.2 | 7.4～8.6 编译安装、最小安装 shared / `--static` 通过；`extension_loaded('raphf')` 通过 | 已加入 `2.0` 线，并写入 7.4～8.6 bundle；PHP 8.6 用 recipe `prepare` 补 `ZEND_RESULT_CODE` / `zval_dtor` 兼容宏 |
| http | 4.3.1 | 8.0～8.6 编译安装、最小安装 shared / `--static` 通过；`http\Client` / `http\Url` 可用；7.4 由上游 4.x 不支持且 3.x 依赖 `propro` | 已加入 `4.3` 线，并写入 8.0～8.6 bundle；`needs` 用 `component("raphf")` 自动带入 `raphf`，依赖 `libcurl` / `zlib` / `brotli`，ini 为 `20-raphf.ini` / `21-http.ini`；进入 `php-full-ext@8.6` 默认组件 |
| parallel | 1.2.16 | 在 PHP 8.6 ZTS（`php-zts-embed@8.6`）上编译通过，模块可加载；`Parallel\Runtime` / `Future` 可用；NTS 在求解阶段报 `error[parallel-zts]` | 已加入 `1.2` 线，写入 8.0～8.6 与 `php-zts-embed@8.6` bundle；recipe 用 `constraints` 声明只支持 ZTS |
| pcov | 1.0.12 | 7.4～8.5 编译通过；8.6 因 `INI_STR` 类型变化失败 | 已加入 `1.0` 线，写入 7.4～8.5 bundle |
| ds | 2.0.0 | 8.2～8.5 编译通过；8.6 因 `XtOffsetOf` 删除失败 | 已加入 `2.0` 线，写入 8.2～8.5 bundle |
| redis | 6.4.0RC1 | 6.3.0 编不过；6.4.0RC1 编译通过，但仍是 beta | 等 6.4.0 稳定版 |
| xdebug | 3.5.3 | 3.5.3 的 `config.m4` 拒绝 `>= 8.6`；3.6.0alpha1 编译通过，但只是预发布 | 等 3.6.0 稳定版 |
| swoole | 6.3.0 | 仍 `#error "require PHP version 8.5 or earlier"`；SUPPORTED.md 写 v6.3.x 支持 PHP 8.2–8.5 | 6.3 线已加入，支持 8.2–8.5；不支持 8.6 |
| apcu | 5.1.28 | 编译失败：`XtOffsetOf`、`php_verror` 签名 | 等新版本 |
| msgpack | 3.0.1 | 编译失败：`zend_string` 比较不兼容 | 等新版本 |
| igbinary | 3.2.17RC1 | 编译失败：`zval_dtor` | 等新版本 |
| protobuf | 5.37.0RC3 | 编译失败：`zval_dtor` | 等新版本 |
| imagick | 3.8.1 | 源码仍用 `zval_dtor` | 不支持 |
| memcached | 3.4.0 | 源码仍用 `zval_dtor` | 不支持 |
| yaml | 2.3.0 | 源码仍用 `zval_dtor` | 不支持 |
| rdkafka | 6.0.5 / 7.0.0alpha1 | 源码仍用 `XtOffsetOf` / `zval_dtor` | 不支持 |

8.6 bundle 的顶层扩展默认线目前有 `ssh2`、`ast`、`mailparse`、`zstd`、`brotli`、
`lz4`、`xz`、`fastchart`、`mysqlnd_ed25519`、`mysqlnd_parsec`、`uuid`、`decimal`、`xlswriter`、`simdjson`、`maxminddb`、`snappy`、`uv`、`yac`、`parallel`、`amqp`、`mongodb`、`opentelemetry`、`inotify`、`dio`、`ev`、`excimer`、
`deepclone`、`xhprof`、`xattr`、`lzf`、`timezonedb`、`apfd`、`json_post`、`raphf`、`http`；其余扩展没有写入 `LINES`，显式选择会停在
选线阶段，不会产出必失败的计划。`parallel` 只支持 PHP >= 8.0 且要求 ZTS：在默认
NTS 的 `php@8.6` 上选择它会在求解阶段报错，需改用 `--thread-safety zts` 或
`php-zts-embed@8.6`。

`opentelemetry` 1.5.0 的 `package.xml` 最低写 PHP 8.1，但源码没有 8.1 专属门禁；
PHP 8.0 实测编译、加载和 `--ri` 正常，因此保留 compat 8.0～8.6；PHP 7.4 没有
Zend Observer / attributes，不支持。

外部扩展组件共 49 个：`mysqlnd_ed25519` / `mysqlnd_parsec` 是上游 PIE 的 mysqlnd
认证插件，只支持 `modes = ["shared"]`（上游 `config.m4` 用 `$ext_shared` /
`PHP_REQUIRE_CXX` / `PHP_ADD_EXTENSION_DEP`，静态折叠不支持）；其余组件在 upstream
`config.m4` 使用 `$ext_shared`，声明 `modes = ["static", "shared"]`（实际系列范围以各
组件 compat 为准，如 `deepclone` 从 8.2、`spx` 到 8.5、`parallel` 只限 ZTS）。`--static` 会选择 static fold：
phprt 把组件源码复制进 PHP 源码树 `ext/<name>`、解析其声明的 `autoconf` 工具并执行
`./buildconf --force` 重新生成 configure；shared 仍走 standalone phpize。
`opentelemetry` 8.0、xdebug 3.1/3.5、pcov、spx、xhprof、imagick、rdkafka 的 static
构建补丁和依赖线复核见 `tests/ci/history/20261220-1648-ext-g0/analysis.md`。

`bcmath`、`calendar`、`ctype`、`exif`、`fileinfo`、`iconv`、`phar`、`posix`、
`tokenizer`、`pdo`、`session` 也注册为内置 Recipe 组件，并进入默认
`[default_components]`，默认仍静态编译进 PHP；用 `--disable-default-component` 可关闭，
或用 `--component <名>=mode:shared` 改为共享模块。只想保留少数几个时用
`--disable-default-component all --component "curl,mysqli,pdo_mysql"` 先清空再按需加。
不用数据库时需同时关闭 `pdo` 及其驱动（`pdo_sqlite` / `pdo_mysql` / `mysqli` 等）；
`mysqlnd` 不单独登记，随 `mysqli` / `pdo_mysql` 隐式构建；两者在 7.4～8.6 都依赖 `zlib`。

内置扩展 `simplexml`、`xml`、`xmlreader`、`xmlwriter`、`gmp`、`tidy`、`pgsql`、
`pdo_pgsql`、`readline`、`bz2`、`ldap`、`ftp`、`soap`、`snmp`、`xsl`（以及 `xsl` 的
前置 `dom`）在 PHP 7.4～8.6 都注册为组件，`php@8.6` 等默认 bundle 不默认启用它们，
用 `--component` / `add` 显式选择；`php-full-ext@8.6` 默认全部启用。未选中时
PHP 默认不编它们。依赖库在 catalog 里的版本线：

| 组件 | 依赖槽 | 默认线 | configure |
| --- | --- | --- | --- |
| `gmp` | `gmp` | 6.3（GNU MP 6.3.0） | `--with-gmp={dep:gmp}` |
| `tidy` | `tidy` | 5.8（tidy-html5 5.8.0） | `--with-tidy={dep:tidy}` |
| `pgsql` | `libpq` | 18（默认，18.7）/ 19（19.0） | `--with-pgsql={dep:libpq}` |
| `pdo_pgsql` | `libpq` | 18（默认，18.7）/ 19（19.0） | `--with-pdo-pgsql={dep:libpq}`（自动带入组件 `pdo`） |
| `readline` | `editline` | `libedit@3.1` + `ncurses 6.5` | `--with-libedit`（libedit 提供 readline 接口） |
| `bz2` | `bzip2` | 1.0（bzip2 1.0.8） | `--with-bz2={dep:bzip2}` |
| `ldap` | `openldap` | 2.6（OpenLDAP 2.6.16，未启用 SASL） | `--with-ldap={dep:openldap}` |
| `ftp` | 无 | — | `--enable-ftp`（产品启用 openssl 时 FTP-SSL 隐式打开） |
| `soap` | `libxml2` | 2.11 / 2.15（跟随 PHP 系列） | `--enable-soap`（自动带入依赖组件 `libxml`） |
| `snmp` | `net-snmp` | 5.9（Net-SNMP 5.9.5.2） | `--with-snmp={dep:net-snmp}` |
| `xsl` | `libxslt` | 1.1（libxslt 1.1.43） | `--with-xsl`（自动带入依赖组件 `dom`、`libxml`） |
| `dom` | `libxml2` | 2.11 / 2.15（跟随 PHP 系列） | `--enable-dom`（`xsl` 的前置组件；8.5/8.6 仅支持 static） |
| `simplexml` | `libxml2` | 2.11 / 2.15（跟随 PHP 系列） | `--enable-simplexml`（自动带入依赖组件 `libxml`） |
| `xml` | `libxml2` | 2.11 / 2.15（跟随 PHP 系列） | `--enable-xml`（`--with-expat` 记 ignored；自动带入依赖组件 `libxml`） |
| `xmlreader` | `libxml2` | 2.11 / 2.15（跟随 PHP 系列） | `--enable-xmlreader`（自动带入依赖组件 `libxml`） |
| `xmlwriter` | `libxml2` | 2.11 / 2.15（跟随 PHP 系列） | `--enable-xmlwriter`（自动带入依赖组件 `libxml`） |
| `dba` | `berkeley-db` / `qdbm` / `lmdb`（按 feature） | 5.3（5.3.28）/ 1.8（1.8.78）/ 1.0（1.0.2，另有 0.9 线 0.9.36） | `--enable-dba`；handler 见下文 |
| `odbc` | `unixodbc` | 2.3（2.3.14） | `--with-unixODBC`（pkg-config 模块 `odbc`） |
| `pdo_odbc` | `unixodbc` | 2.3（2.3.14） | `--with-pdo-odbc=unixODBC`（自动带入组件 `pdo`） |

`dba` 的六个 handler 都是 feature：`cdb`、`inifile`、`flatfile` 随 PHP 源码附带，不需要
外部库；`db4`（Berkeley DB 5.3）、`qdbm`、`lmdb` 各引入对应依赖。7.4～8.6 的 `php@` bundle
用 `[component_options.dba]` 默认打开 `cdb`、`inifile`、`flatfile`；未选中的附带 handler
显式关闭。`lmdb` 的 0.9 / 1.0 两条线在 7.4～8.6 都实测通过，bundle 默认 1.0，可用
`--dep lmdb=0.9` 改选。gdbm（GPL，且不能与 qdbm 同时开）、ndbm、dbm、db1～db3、tcadb
记为 ignored。`dba` 不进 `[default_components]`，也未加入 `php-full-ext` bundle。

`odbc` 和 `pdo_odbc` 在 7.4～8.6 都注册为组件，默认不启用，也未加入
`[default_components]` / `php-full-ext`；两者依赖 unixODBC 2.3（pkg-config 模块 `odbc`），
`pdo_odbc` 还需要内置组件 `pdo`。PHP 扩展只链接驱动管理器，不附带数据库驱动；
运行时需按需安装并配置具体 ODBC 驱动（`odbcinst.ini` / `odbc.ini`）。
7.4～8.4 的其它 flavour（IBM DB2、iODBC、Adabas D、SAP DB、Solid、Empress、
custom ODBC、Easysoft OOB、DBMaker、旧 ODBC 版本开关）和 8.5/8.6 剩余的
IBM DB2 / custom ODBC / iODBC 都记为 ignored；8.5 起上游删除了旧的 flavour。`odbc`
的 shared 独立构建由 `prepare` 给非 unixODBC 选项补 `[no],[no]`，避免 phpize 把它们
强设开启，并显式传 `--without-*`。

```bash
phprt add php@8.5 gmp
phprt add php@8.5 tidy
phprt add php@8.5 pgsql
phprt add php@8.5 pdo_pgsql            # pgsql / pdo_pgsql 共用 libpq
phprt add php@8.5 readline
phprt add php@8.5 bz2
phprt add php@8.5 ldap
phprt add php@8.5 ftp
phprt add php@8.5 soap
phprt add php@8.5 snmp
phprt add php@8.5 dom
phprt add php@8.5 xsl                  # 自动带入依赖组件 dom / libxml
phprt add php@8.5 simplexml
phprt add php@8.5 xml
phprt add php@8.5 xmlreader
phprt add php@8.5 xmlwriter
phprt add php@8.5 dba                  # 默认 cdb / inifile / flatfile
phprt add php@8.5 "dba=feature:[cdb,inifile,flatfile,db4,qdbm,lmdb]"
phprt add php@8.5 odbc
phprt add php@8.5 pdo_odbc             # 自动带入组件 pdo
phprt add php@8.5 zstd                 # 外部扩展，shared；使用树内 zstd
phprt add php@8.5 brotli               # 外部扩展，shared；使用树内 brotli
phprt add php@8.5 lz4                  # 外部扩展，shared；使用树内 lz4
phprt add php@8.5 inotify
phprt add php@8.5 dio
phprt add php@8.5 ev
phprt add php@8.5 excimer
phprt add php@8.5 deepclone
phprt add php@8.5 spx
phprt add php@8.5 xhprof
phprt add php@8.5 xattr
phprt add php@8.5 lzf
phprt add php@8.5 timezonedb
phprt add php@8.5 apfd
phprt add php@8.5 json_post
phprt add php@8.5 raphf
phprt add php@8.5 http                  # 自动带入组件 raphf
phprt install php@8.5 --disable-default-component all --component 'http'
```

`libpq` 只编客户端库和 `pg_config`，把 `libpgcommon_shlib.a` / `libpgport_shlib.a`
合并进 `libpq.a`，所以 PHP 7.4～8.3 的 `pg_config` 查找和 8.4+ 的 pkg-config 路径、
以及静态折叠都能用；`readline` 的 `readline` 扩展走 `--with-libedit`，不引入 GNU readline。
`readline` 只对 CLI/CGI SAPI 有效。`libxslt` 1.1 线固定在 1.1.43，因为 1.1.45 要求
libxml2 >= 2.15.1，而 PHP 7.4 / 8.0 的 libxml2 固定在 2.11；`openldap` 未启用 Cyrus SASL；
`xsl` 需要 DOM 扩展，选择 `xsl` 时要同时选择 `dom` 组件；`dom` 在 8.5/8.6
因源码树内 lexbor 头文件未安装，只支持 static（7.4～8.4 支持 static/shared）。

`simplexml` / `xml` / `xmlreader` / `xmlwriter` 复用 libxml2，未选中时由
`BUILTIN_DISABLE` 的 `--disable-*` 关闭；`zstd` / `brotli` / `lz4` / `xz` / `fastchart` / `uuid` / `decimal` / `xlswriter` / `simdjson` / `maxminddb` / `snappy` / `uv` / `yac` 是外部扩展，显式使用
`--with-libzstd` / `--with-libbrotli` / `--with-lz4-includedir={dep:lz4}` /
`--with-xz` / `--enable-fastchart` / `--with-uuid={dep:libuuid}` / `--enable-decimal --with-libmpdec-path={dep:libmpdec}` / `--with-xlswriter` / `--enable-simdjson` / `--with-maxminddb` / `--enable-snappy --with-snappy-includedir={dep:snappy}` / `--with-uv={dep:libuv}` 链接树内依赖（`fastchart` 默认只用 SVG + FreeType，
PNG / JPEG / WebP 需显式开启对应 feature；`xlswriter` 随包 libxlsx / reader / expat / minizip，`prepare` 用 pkg-config 定位树内 zlib；可选 `openssl` feature 默认关闭；`simdjson` 无外部依赖，随包 C++17 simdjson，`prepare` 兼容 static fold 的 PHP 版本探测并显式声明 `spl` 模块依赖，PHP 8.6 展开 `EMPTY_SWITCH_DEFAULT_CASE()`；`maxminddb` 依赖新增树内 `libmaxminddb` 1.14，`prepare` 展平 PECL 1.15 的 `ext/` 源码布局，PECL 归档不含 bundled 子模块；`snappy` 依赖新增树内 C++ `snappy` 1.3，`--with-snappy-includedir` 走外部库分支，组件 `LIBS=-lstdc++` 补静态链接；`uv` 依赖新增树内 `libuv` 1.53 并硬依赖内置 `sockets`，`--with-uv` 走显式目录分支，组件 `LIBS=-lpthread -ldl -lrt -lm` 补静态链接，`uv_poll_init` 在 PHP 8 只接受 stream 资源，Socket 对象可传给 `uv_tcp_open` / `uv_udp_open`）；`yac` 无外部依赖，显式使用 `--enable-yac`，3.0 起随包 LZ4，`--enable-debug` / `--with-system-lz4` 记 ignored，`prepare` 为 static fold 补充 `php_config.h` 包含。`mysqlnd_ed25519` / `mysqlnd_parsec` 是
shared-only 的 mysqlnd 认证插件，自动带入内置 `mysqli` 以启用 PHP mysqlnd。`inotify` 仅 Linux；`xattr` 无外部依赖（glibc `sys/xattr.h`），仅 Linux，使用 `--with-xattr`，7.4～8.6 可用；`lzf` 无外部依赖，使用随包 liblzf 与 `--enable-lzf`，7.4～8.6 可用；`timezonedb` 无外部依赖，使用 `--enable-timezonedb` 替换 `date` 扩展的时区数据库，7.4～8.6 可用；`apfd` 无外部依赖，使用 `--enable-apfd` 在非 POST 请求上触发已注册的 SAPI 表单处理器，7.4～8.6 可用；`json_post` 无外部库，依赖内置 `json`，使用 `--enable-json-post` 把 JSON POST 请求体解析进 `$_POST`，PHP 8.6 由 `prepare` 适配 `error_details.code` 与 `zval_ptr_dtor_nogc`，7.4～8.6 可用，与 `apfd` 同时加载时支持 PUT/PATCH JSON；`dio` 在 PHP 7.4 选 `0.2` 线、8.0～8.6 选 `0.3` 线，
`ev` 在 PHP 7.4 选 `1.1` 线、8.0～8.6 选 `1.3` 线；`deepclone` 上游最低要求 PHP 8.2，
只在 8.2～8.6 可用；`spx` 0.4.22 上游明确只支持到 PHP 8.5，7.4～8.5 可用、8.6 选择
时报未知组件，不进入 `php-full-ext@8.6`；`xhprof` PECL 包源码位于 `extension/`，
recipe 用幂等 `prepare` 复制到根目录，并把 `ZEND_TSRMLS_CACHE_DEFINE()` 限定在
`defined(ZTS) && defined(COMPILE_DL_XHPROF)`（shared）才定义，避免 static fold 时
与 Zend 的 `_tsrm_ls_cache` 重复定义。
`raphf` 2.0.2 支持 PHP 7.4～8.6；`http` 4.3.1 的 `package.xml` 要求 PHP >= 8.0，只写入
8.0～8.6，7.4 选择时在求解阶段报未知组件（7.x 的 `http` 3.x 另需 `propro`，未接入）。
`http` 的 `needs = ["libcurl", "zlib", "brotli", component("raphf")]` 自动带入
`raphf` 并保证先构建、先加载；`http` 的 configure 用 `curl-config` 探测 libcurl，
`libcurl` recipe 默认安装 `curl-config` 脚本；可选 libevent / idn2 / icu / idn 等固定传
`--without-http-*-dir`。`raphf` 在 `prepare` 中发布 `php_raphf_api.h`、去掉
`Makefile.frag` 的 clean 钩子并展平 `config0.m4`，对 PHP 8.6 补
`ZEND_RESULT_CODE` / `zval_dtor` / `XtOffsetOf` 宏；`http` 的 `prepare` 展平
`config9.m4`、发布头文件，并给 PHP 8.6 补 internal function `arg_info`、stream filter
ops/alloc、stream read/write 名称的兼容处理。
最小安装矩阵见 `tests/ci/history/20261223-1509-ext-http-raphf/`。

### 4.1.1 全扩展 Bundle `php-full-ext@8.6`

`php-full-ext@8.6` 是新装实例，默认启用当前 PHP 8.6 支持的全部 84 个扩展：

- 49 个内置组件：默认 bundle 的 31 个（含新增的 11 个常用内置扩展），加上 `gd`（打开 `jpeg`、`webp`、
  `freetype`、`avif`、`tiff`、`heif`、`imagequant`、`uhdr` 全部 8 个 feature）、
  `intl`、`simplexml`、`xml`、`xmlreader`、`xmlwriter`、`bz2`、`dom`、`ftp`、
  `gmp`、`ldap`、`pdo_pgsql`、`pgsql`、`readline`、`snmp`、`soap`、`tidy`、`xsl`；
- 35 个已适配 8.6 的外部扩展：`ssh2` 1.6、`amqp` 2.3、`ast` 1.1、`mailparse` 3.2、
  `zstd` 0.19、`brotli` 0.21、`lz4` 0.8、`xz` 1.2、`fastchart` 1.9、`mysqlnd_ed25519` 1.0、
  `mysqlnd_parsec` 1.0、`uuid` 1.3、`decimal` 2.0、`xlswriter` 3.0、`simdjson` 4.0、`maxminddb` 1.15、`snappy` 0.2、`uv` 0.3、`yac` 3.0、`parallel` 1.2、`opentelemetry` 1.5、`mongodb` 2.6、
  `inotify` 3.0、`dio` 0.3、`ev` 1.3、`excimer` 1.2、`deepclone` 0.8、`xhprof` 2.3、
  `xattr` 1.4、`lzf` 1.7、`timezonedb` 2026.6、`apfd` 1.0、`json_post` 1.1、`raphf` 2.0、`http` 4.3。`spx` 0.4.22 上游只支持到 PHP 8.5，不在 8.6 支持范围。

```bash
phprt plan php-full-ext@8.6
phprt install php-full-ext@8.6
```

- 默认 `sapi` 是 `cli,fpm,embed`，默认线程模型是 `zts`（为了启用只支持 ZTS 的
  `parallel`）；可用 `--sapi` / `--thread-safety` 覆盖。改成 `nts` 时需要同时
  `--disable-default-component parallel`，否则求解阶段报 `error[parallel-zts]`。
- 入口是 `myphp-full-ext-8.6`；State、安装树、构建根与 `php@8.6`、`php-zts-embed@8.6`
  互相独立。
- 默认启用集合只在新方案首次初始化时生效；已经有 state 的目标不自动追加。

完整矩阵、catalog 选择规则和设计理由见
[../design/PHP-8.6-EXTENSIONS.md](../design/PHP-8.6-EXTENSIONS.md)。

### 4.2 内置扩展 intl（ICU）

`intl` 是 PHP 内置扩展，外部依赖 ICU。8.6 已加入组件和依赖：

- PHP 7.4～8.6 已迁到 Package 布局：内置 Recipe 位于各产品包的
  `packages/product/php-<系列>/ext/intl.star`，依赖 `packages/dep/icu/`；
  旧迁移前文件不参与加载；
- bundle 的 `[deps]` 默认 ICU `79.1`，catalog 同时保留 `78.3` 替代线；
- 8.6 的 `BUILTIN_DISABLE` 增加 `--disable-intl`，未选中或 shared 时关闭，
  static 选中时改用组件的 `--enable-intl`；
- 默认 `static`：`add php@8.6 'intl=mode:static'` 编进 `bin/php`；shared 生成
  `intl.so` 和 `etc/conf.d/20-intl.ini`；
- 实测 static / shared、remove → add、ICU `79.1` / `78.3` 都通过，脚本见
  `tests/ci/history/20261129-1830-intl/`。
- 7.4 ~ 8.5 的 ICU 线（7.4 / 8.0 用 73.2，8.1 ~ 8.5 用 77.1）的约束见
  `packages/dep/icu/source.toml` 与各 PHP 系列 Bundle 的 `[deps]`；多版本矩阵脚本在
  `tests/ci/history/20261129-1830-intl/`。

### 4.3 内置扩展 opcache

PHP 8.5 按 RFC「Make OPcache a non-optional part of PHP」把 opcache 改成始终编入
PHP 二进制、始终加载；8.6 延续这一行为：

- `ext/opcache/config.m4` 没有 `--enable-opcache/--disable-opcache`，
  `PHP_NEW_EXTENSION(..., [no])` 强制 static，`phpize` 不产出 `opcache.so`；
- `opcache.enable` / `opcache.enable_cli` 仍然生效，但不能把扩展从二进制里移除；
- phprt 的 `opcache` 组件在 8.6 只做默认登记和 `php -m` 校验，不写 ini；
  `remove opcache` / `--disable-default-component opcache` 不会让 `php -m`
  不再显示 `Zend OPcache`；
- 运行时调优（`enable_cli`、JIT、内存参数）目前仍需直接改 ini；静态组件不写 ini。

参考：PHP 8.5 `UPGRADING` 的 Opcache 段和
https://wiki.php.net/rfc/make_opcache_required 。
