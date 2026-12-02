# FrankenPHP

把 FrankenPHP 做成 phprt 的产品：用户自己先装好带 embed 的 ZTS PHP，之后用
`--php-path` 指向这棵 PHP 树，phprt 按 xcaddy 的方式编译 FrankenPHP。

```bash
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13
```

phprt 不编译 PHP；xcaddy 和 Go 由 phprt 准备，`xcaddy build` 自己生成 Caddy 的 main
包并取 Go 模块。

## 1. 边界

做：

- `frankenphp@1.14` 作为产品；一条版本线，对应
  `github.com/dunglas/frankenphp/caddy@v1.14.0`（它再依赖 frankenphp 本体）。
- 构建期工具 `go`、`xcaddy` 有最低版本要求：宿主满足就用宿主，否则 `go` 下载官方
  预编译包、`xcaddy` 用 `go install` 装到 `<build-dir>/tools/`。
- Go 固定 `GOTOOLCHAIN=local`，版本由工具解析决定，不让 go 自己再拉工具链。
- 构建统一走 xcaddy，不用源码里的 `caddy/frankenphp` 直接 `go build`。
- 每个 `--with` 都写死版本；FrankenPHP 本身和三个 Caddy 模块的版本写在产品
  recipe 里，不经过 catalog。
- phprt 额外处理的只有依赖：准备 `watcher-c` 和 `brotli` 的 include / lib /
  pkg-config，让 xcaddy 的 cgo 编译能链接到它们，保留文件监听和 Brotli 压缩。
- `--php-path` 只指向已经装好的 PHP；PHP 的编译、升级、重装都由用户自己执行。

不做：

- 不因为装 FrankenPHP 自动编译、下载或升级 PHP。
- 不从 `php@8.5` 的 state 推断路径，不猜 `.phprt/php-*` 里哪一棵树。
- 不生成 Caddyfile，不启服务，不做运行镜像（见
  [plan/RUNTIME-IMAGE.md](plan/RUNTIME-IMAGE.md)）。
- 不从 catalog 下载 FrankenPHP 源码；源码仍由 xcaddy 从 Go module proxy 取，
  见 [plan/FRANKENPHP-DEFERRED.md](plan/FRANKENPHP-DEFERRED.md)。

## 2. 用法

PHP 和 FrankenPHP 分两步：先编译带 embed 的 ZTS PHP，再把 PHP 树的路径交给
FrankenPHP。

### 2.1 先编译 PHP

```bash
phprt install php@8.5 \
  --configure=--disable-zend-signals \
  --configure=--disable-filter \
  --thread-safety 'zts' \
  --sapi 'cli,embed' \
  --force
```

装好后的树是 `.phprt/php-8.5.13/`（具体补丁按 `php@8.5` 解析）。

- `--sapi 'cli,embed'`：FrankenPHP 需要 `lib/libphp.so`。
- `--thread-safety 'zts'`：FrankenPHP 需要 ZTS。
- `--configure=--disable-zend-signals`：FrankenPHP 文档推荐。
- `--configure=--disable-filter`：本次 PHP 组合带的开关；filter 不是 FrankenPHP
  必需项。
- `--force`：PHP 已经装过、或要改 sapi / 线程模型时用它重建。

> PHP 8.6.0 上 `--disable-zend-signals` 和 `--enable-zend-max-execution-timers`
> 同时打开编不过，见 [PHP-CONFIGURE.md](PHP-CONFIGURE.md) §7；本流程只用前者。

### 2.2 Go 与 xcaddy

`go` 和 `xcaddy` 都由 phprt 准备，不需要宿主安装：

- `go` 要求 `>= 1.27`。宿主满足就用宿主；否则按 catalog 的 `[go]` 下载官方预编译包，
  解压到 `<build-dir>/tools/go-1.27.4/`，不再复制一份。
- `xcaddy` 要求 `>= 0.4.7`。宿主满足就用宿主；否则用解析到的 Go 执行
  `go install github.com/caddyserver/xcaddy/cmd/xcaddy@v0.4.7`，装到
  `<build-dir>/tools/xcaddy-0.4.7/`。

两者都在工具解析阶段完成，`plan` 能看到实际版本：

```bash
phprt plan frankenphp@1.14 --php-path=./.phprt/php-8.5.13
# tools  go 1.27.4 (store) -> .../tools/go-1.27.4
#        xcaddy 0.4.7 (store) -> .../tools/xcaddy-0.4.7
```

Go 的私有环境：

- `GOROOT` 只在用 phprt 装的 Go 时指向安装前缀；宿主 Go 时这一项跳过，保留宿主值。
- `GOMODCACHE` / `GOCACHE` / `GOPATH` 放在 `<build-dir>/` 下，`GOTOOLCHAIN=local`
  固定用解析到的那一版工具链。
- `GOPROXY` 默认沿用宿主 go 的配置；要在构建时覆盖，在 `phprt.toml` 写（只在
  本机生效可以写进 `phprt.local.toml`，见 [CLI.md](CLI.md) 的「项目配置」）：

```toml
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
```

`disable`（默认）时完全沿用宿主配置；`enable` 且 `goproxy` 为空时加载配置报错。
注入只发生在构建子进程，不改 `go env -w`，不进签名。

### 2.3 再装 FrankenPHP

```bash
phprt plan    frankenphp@1.14 --php-path=./.phprt/php-8.5.13
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13
```

目标要写成 `产品@系列`，即 `frankenphp@1.14`；只写 `frankenphp` 会报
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

## 3. 产品输入 php_path

`--php-path` 是 FrankenPHP 自己的 domain 声明，不是依赖，也不是通用产品输入：

```python
# recipes/products/frankenphp/1.14.star
DOMAIN = {
    "php_path": {
        "flag": "php-path",
        "required": True,
        "kind": "dir",
        "bin": True,
        "desc": "已经装好的 PHP 树，需要 bin/php、bin/php-config 和 lib/libphp.so",
        "hint": [
            "先安装带 embed 的 ZTS PHP，例如：",
            "phprt install php@8.5 --sapi cli,embed --thread-safety zts",
        ],
    },
}
TARGET = product(..., domain = DOMAIN)
```

- `src/domain/frankenphp.rs` 解析这张表并校验；bundle 不写 `[php_path]`。
- 必填缺失时直接报错：

  ```text
  error: product:frankenphp@1.14.0 需要 --php-path
          已经装好的 PHP 树，需要 bin/php、bin/php-config 和 lib/libphp.so
          先安装带 embed 的 ZTS PHP，例如：
          phprt install php@8.5 --sapi cli,embed --thread-safety zts
  ```

- 只接受声明过的输入：其他产品传 `--php-path` 报「没有声明 php_path 输入」。
- `--php-path=` 空值视为缺失，不能用来清空必填输入。

校验全部只读，不修改 PHP 树：

| 检查 | 失败信息（要点） |
| --- | --- |
| `{php_path}/bin/php-config` 存在且可执行 | `php-path 下没有可执行的 .../bin/php-config` |
| `{php_path}/bin/php` 存在且可执行 | `php-path 下没有可执行的 .../bin/php` |
| `lib/libphp.so` 存在 | `PHP 没有 embed：缺 .../lib/libphp.so；用 --sapi cli,embed 重装` |
| `php-config --version` >= 8.2 | `FrankenPHP 需要 PHP >= 8.2，当前是 8.1.x` |
| `php -i` 里 `Thread Safety => enabled` | `FrankenPHP 需要 ZTS PHP；用 --thread-safety zts 重装` |

`bin = True` 表示构建环境把这个输入下的 `bin` 前置到 `PATH`，排在安装树
`{tree}/bin` 和工具 `bin` 之前；宿主 `PATH` 仍在最后兜底。FrankenPHP 里的
`php-config` 因此只可能来自 `--php-path` 指定的树。

## 4. 源码与版本

当前不往 catalog 加 `[frankenphp]` 条目：源码由 xcaddy 从 Go module proxy 拉取，
版本写死在产品系列 recipe 里：

```python
SERIES = "1.14"
VERSION = "1.14.0"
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
- 升级补丁时改 `VERSION` 和四个 `--with` 版本，并跑一次完整构建。
- catalog 只加依赖 `[watcher]` 和构建期工具 `[go]`（§2.2）；FrankenPHP 的版本不经过 catalog。
- 第一次构建需要联网拉 Go 模块，缓存在 §9 的 module cache 里。

## 5. 构建

产品 recipe 没有 `./configure`，也没有源码包；`make` 直接调用 xcaddy：

```python
MAKE = [
    ("CGO_ENABLED=1 "
     "CGO_CFLAGS=\"$(php-config --includes) -I{dep:watcher}/include\" "
     "CGO_LDFLAGS=\"$(php-config --ldflags) $(php-config --libs) "
     "-L{input:php_path}/lib -Wl,-rpath,{input:php_path}/lib "
     "-Wl,-rpath,{input:php_path}/lib/phprt "
     "-L{dep:watcher}/lib -lwatcher-c "
     "-Wl,-rpath,{dep:watcher}/lib -Wl,-rpath,{dep:brotli}/lib\" "
     "XCADDY_GO_BUILD_FLAGS=\"-ldflags='-w -s' "
     "-tags=nobadger,nomysql,nopgx,deprecated_topic,deprecated_claim\" "
     "xcaddy build "
     "--output {prefix}/bin/frankenphp "
     "--with github.com/dunglas/frankenphp/caddy@v1.14.0 "
     "--with github.com/dunglas/mercure/caddy@v1.1.6 "
     "--with github.com/dunglas/vulcain/caddy@v1.4.6 "
     "--with github.com/dunglas/caddy-cbrotli@v1.0.1"),
]

TARGET = product(
    name = "frankenphp",
    series = SERIES,
    version = VERSION,
    needs = ["watcher", "brotli"],
    configure = [],
    make = MAKE,
    artifacts = ["bin/frankenphp"],
    domain = DOMAIN,
    profile = PROFILE,
    toolchain = TOOLCHAIN,
    desc = "FrankenPHP 1.14：把 libphp 嵌进 Caddy",
)
```

- 没有源码包：`url` / `sha256` 为空，构建器跳过下载和解压，只建一个空的工作目录；
  `{build}` 不能当源码树用。
- `{input:php_path}`、`{build_root}`、`{dep:watcher}` 在 make 命令和 profile env
  里展开。
- `php-config` 从 `{input:php_path}/bin` 取；`php-config --libs` 带出的
  `libxml2` / `openssl` 等链接项，运行时靠 rpath 找，见 §7。
- `-lwatcher-c` 是 `watcher-go` 的 `#cgo LDFLAGS` 自己加的，这里补 `-L` 和 `-I`。
- 链接时写绝对 rpath：xcaddy 编完会立刻执行 `frankenphp version` 验证，这时
  `deploy_libs` 还没把依赖收进 `lib/phprt`；安装完成后再由 `runtime.rpath` 改成
  `$ORIGIN` 相对路径。
- Brotli 走 `#cgo pkg-config: libbrotlicommon libbrotlidec libbrotlienc`；
  `PKG_CONFIG_PATH` 由依赖自动注入。
- 构建标签沿用 FrankenPHP 文档，不额外加 `nowatcher` / `nobrotli`。
- `toolchain` 声明 `gcc` 和 `gxx` 两个档位：watcher 的 C++ 和 C++ 写的 patchelf
  都要 g++，干净镜像里只装 gcc 会在 patchelf 的 configure 阶段失败。

profile 的 `tools` 只有宿主命令和 patchelf：

```python
tools = [
    "go",
    "xcaddy",
    tool("pkg-config", min = "0.29"),
    tool("patchelf", min = "0.13"),
    "sh",
]
```

## 6. 依赖

### 6.1 watcher（文件监听）

FrankenPHP 1.14 依赖 `github.com/e-dant/watcher` 的 C 库。catalog 新增：

```toml
# FrankenPHP 的文件监听用 watcher-c；Go 模块的伪版本和 C 库版本不同，
# 这里按 C 库目录声明的 release/0.14.5 归档。
[watcher]
"0.14" = [ { version = "0.14.5",
             url = "https://github.com/e-dant/watcher/archive/refs/tags/release/0.14.5.tar.gz",
             sha256 = "b8cd0169e60cded6c684f8ea34399a548b6df83efa5586f93a42125b0455d6c7" } ]
```

`recipes/dep/watcher.star` 不走上游 cmake，直接编 C 接口：

```python
make = [
    "mkdir -p {prefix}/lib",
    # dep 节点不接产品 profile 的 CC / CXX，直接写 g++；
    # 产品的 gxx 档位负责保证它存在。
    ("g++ -std=c++20 -O2 -fPIC -shared " +
     "-o {prefix}/lib/libwatcher-c.so " +
     "watcher-c/src/watcher-c.cpp -Iwatcher-c/include -Iinclude -lpthread"),
    "install -D -m0644 include/wtr/watcher.hpp {prefix}/include/wtr/watcher.hpp",
    "install -D -m0644 watcher-c/include/wtr/watcher-c.h {prefix}/include/wtr/watcher-c.h",
]
artifacts = ["lib/libwatcher-c.so", "include/wtr/watcher-c.h"]
```

### 6.2 brotli

复用 nginx 的 `[brotli]` 依赖；Caddy 的 `caddy-cbrotli` 通过 pkg-config 找它。

bundle：

```toml
# recipes/bundles/frankenphp/1.14.toml
product = "frankenphp"

[deps]
watcher = "0.14"
brotli = "1.2"
```

## 7. 运行时

FrankenPHP 链接**外部** PHP 树里的 `libphp.so`，不把 PHP 复制进自己的安装树：

```python
runtime = runtime(
    lib_dir = "lib/phprt",
    rpath = {
        "bin/*": "$ORIGIN/../lib/phprt:{input:php_path}/lib:{input:php_path}/lib/phprt",
    },
)
```

- watcher / brotli 从各自 dep 收进 `lib/phprt`，用 `$ORIGIN` 相对路径。
- `{input:php_path}/lib` 用来找 `libphp.so`；
  `{input:php_path}/lib/phprt` 用来找 `php-config --libs` 带出的依赖。
- PHP 树被删、搬家或重编到新版本后，FrankenPHP 需要重新链接；
  重新执行 `install frankenphp@1.14 --php-path=<新路径> --force`。

`deploy_libs` 的 rpath 模板支持 `{input:NAME}`，和 §3 的输入是同一份值。

## 8. CLI、state 与 scheme

### 8.1 state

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

### 8.2 scheme

`scheme` 和 `scheme --lock` 都导出输入：

```bash
phprt scheme frankenphp@1.14
# phprt install frankenphp@1.14 --php-path=/home/z/testphp/phprtv3/.phprt/php-8.5.13
```

- 路径含空格时加 shell 引号；含空格的值在解析阶段就会被拒绝。
- `--lock` 只额外锁版本，不改变输入。
- 导出的命令可以原样执行；state 里已有同样的路径时命中
  「方案与本次一致，没有改动」。

### 8.3 构建身份

`php_path` 是构建输入，不是方案指纹：

```text
inputs  = recipe 构建参数 + 选中项 + 产品输入 + 附加 configure 参数
scheme  = 组件选择 + 版本绑定 + 段选择
```

所以改 `--php-path` 不会要求 `--force`，走增量重编；`marker` 记录的 inputs
变化时按新签名重编。PHP 树的内容（换 PHP 补丁、重编扩展）不在签名里；用户重装
PHP 后要显式 `--force`。

## 9. Go module 缓存与离线

- Go 工具链由 phprt 管：宿主 Go >= 1.27 用宿主，否则下载官方预编译包到
  `<build-dir>/tools/go-<版本>/`，`GOROOT` 指向那里。
- `GOMODCACHE` / `GOCACHE` / `GOPATH` 放在 `<build-dir>/gomodcache`、`gocache`、
  `gopath`，跨 FrankenPHP 系列共享，不写进产品树；xcaddy 自己编译时也用同一份。
- `GOPROXY` 由配置文件的 `goproxy_enable` / `goproxy` 决定（`phprt.toml` 或本机覆盖的
  `phprt.local.toml`）；`disable` 时沿用宿主 go 的配置。注入只发生在构建子进程，
  不改 `go env -w`，不进签名。
- 第一次构建（`go install` 装 xcaddy，xcaddy 再拉 Caddy / FrankenPHP / mercure /
  vulcain / cbrotli）需要联网；之后用同一份 module cache，`--offline` 在缓存齐全
  时可以重编。`--offline` 只约束 phprt 自己的下载器，不阻止 `go` / `xcaddy`
  访问网络。
- `--downloads` 只下载 watcher、brotli 和 Go 预编译包；xcaddy 与 Go 模块在第一次
  `install` 时拉取。缓存为空时 `--offline` 报错，提示先联网装一次。

## 10. 文件清单

| 文件 | 内容 |
| --- | --- |
| `recipes/catalog.toml` | `[go]`、`[watcher]`；`brotli` 已有；没有 `[frankenphp]` |
| `recipes/tools/go.star` | Go 官方预编译包（`prebuilt = True`） |
| `recipes/tools/xcaddy.star` | 无源码工具：版本 + `go install` 命令 |
| `recipes/upstream/go.star` | catalog 更新用的 Go 版本查询 |
| `recipes/dep/watcher.star` | watcher-c 的 dep |
| `recipes/upstream/watcher.star` | catalog 更新用的上游查询 |
| `recipes/products/frankenphp/_profile.star` | 工具、运行时、env、verify |
| `recipes/products/frankenphp/1.14.star` | 版本、domain 输入、xcaddy 命令 |
| `recipes/bundles/frankenphp/1.14.toml` | 默认依赖线 |
| `src/domain/frankenphp.rs` | `php_path` 声明解析与 PHP 树校验 |
| `src/domain/mod.rs` | 输入解析、注入、PATH 前置 |
| `src/recipe.rs` | 无 catalog 段产品/工具的版本；无源码工具的校验 |
| `src/build.rs` | `{build_root}` / `{input:NAME}`、输入 bin 前置、rpath 展开、空工作目录、工具 env |
| `src/config.rs` | `goproxy_enable` / `goproxy` |
| `src/render.rs` | 占位符展开；plan JSON 的 `inputs`；预编译工具的 unpack |
| `src/main.rs`、`src/state.rs`、`src/marker.rs` | `--php-path`、state `inputs`、scheme 导出、签名 |

后续开发时才新增，见 [plan/FRANKENPHP-DEFERRED.md](plan/FRANKENPHP-DEFERRED.md)：

- `[frankenphp]` 源码条目 + `{build}` 本地 replacement。

## 11. 验收

工具由 phprt 准备；宿主有满足版本时优先用宿主：

```bash
phprt plan frankenphp@1.14 --php-path=./.phprt/php-8.5.13
# tools  go 1.27.4 (store) -> .../tools/go-1.27.4
#        xcaddy 0.4.7 (store) -> .../tools/xcaddy-0.4.7
```

`plan` 只预览，不会因为缺 go / xcaddy 失败；缺的命令显示为待构建。

强制走私有 Go 并自动装 xcaddy（`go`、`xcaddy` 都不在 PATH）：

```bash
env PATH=/home/z/.local/bin:/usr/bin:/bin \
  phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13
# [tool] go 1.27.4 下载中 / 解压 / 完成
# [tool] xcaddy 0.4.7 命令（go install ...@v0.4.7）
```

解析与安装：

```bash
# 1. 先编译带 embed 的 ZTS PHP（同 §2.1）
phprt install php@8.5 \
  --configure=--disable-zend-signals \
  --configure=--disable-filter \
  --thread-safety 'zts' \
  --sapi 'cli,embed' \
  --force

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
grep -n '^\[frankenphp\]' recipes/catalog.toml   # 应无输出
```

版本来自 recipe 的 `VERSION`，`list` 和 `scheme` 里应显示 `1.14.0`。

完整验收仍按 `AGENTS.md` §5 跑 fmt、test、clippy、release build。
