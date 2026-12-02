# podman 容器里验证构建（FrankenPHP + Go 策略）

一次性记录，不作实施依据；现行行为见 [USER.md](../../manual/USER.md)、
[PHP.md](../../manual/PHP.md)、[TOOLS.md](../../design/TOOLS.md)、
[FRANKENPHP.md](../../manual/FRANKENPHP.md)。

记录 2026-12-02 用 podman + Debian 13 从零验证 `goruntime` / `gocache` 的过程、
踩到的坑，以及容器里跑构建的最快做法。脚本留在：
[`tests/frankenphp-podman.sh`](../../../tests/frankenphp-podman.sh)。

## 1. 为什么进容器

宿主有 Go、有各种构建工具，`goruntime = "system"` 的「构建环境里没有 Go」这条
分支在宿主上根本测不出来；而且宿主 glibc 2.42、`phprt` release 二进制最高只要
GLIBC_2.39，容器才是真实的干净构建环境。容器还顺手把 `/usr/local`、apt 源、
`PATH` 都隔离掉，测完宿主不变。

## 2. 脚本做什么

`tests/frankenphp-podman.sh` 在宿主编 `phprt`（容器里不装 Rust），然后起一个
`debian:13` 容器，清空 `BUILD_DIR` 内容，依次跑：

| 阶段 | 配置 | 断言 |
| --- | --- | --- |
| 1 | `goruntime = "system"`，容器里没有 go | install 必须失败，错误文本含 `goruntime = "system"` 和 `找不到 go` |
| 2 | `goruntime = "auto"`（默认）+ `gocache = "local"` | plan 解析到 `go (store)`；install 编完 6 个节点；`frankenphp version` 能跑；三个缓存目录在 `<build>/goruntime/`，build 顶层没有 `gocache` / `gomodcache` / `gopath` |
| 3 | 解压 Go 到 `/usr/local` 后 `goruntime = "system"` | plan 解析到 `go (host)`；install 打印「构建参数有变化：按签名增量重编」；重编后的 `frankenphp version` 能跑 |

PHP 用现成的树（默认 `$REPO/.phprt/php-8.6.0`，ZTS + embed），不重编 PHP。
下载缓存复用 `downloads/`，第 3 阶段的 Go 包就是 phprt 自己下的那份
`downloads/go/go1.27.4.linux-amd64.tar.gz`。

实测：换源后整轮 **1 分 46 秒**（2026-12-02 20:12:42 → 20:14:28，含 apt 装
构建工具、两次 FrankenPHP 编译）。换源前那一轮在 `apt-get install` 上卡了
8 分钟没动。

## 3. 踩到的坑

### 3.1 SELinux 会挡住 bind mount 的可执行文件

宿主 SELinux Enforcing，直接挂载 `phprt` 进容器执行，得到 `Permission denied`
（126）或者干脆 `exit 139`/段错误。必须加：

```bash
podman run --security-opt label=disable ...
```

### 3.2 路径必须内外完全一致

`--root`、`--recipes`、`local_build_dir`、`download_dir`、临时 `$WORK` 都按宿主
绝对路径挂进容器，容器里也用同一个路径。否则 plan 输出、state.json、日志里记的
路径全是宿主路径，容器里访问不到，排查时对不上号。用 `-v "$P:$P"` 这种同名挂载
最省事。

### 3.3 安装树在 `<root>/.phprt/<产品>-<版本>`

不是 `<root>/<产品>-<版本>`。第一版脚本断言 `$WORK/frankenphp-1.14.0/bin/frankenphp`
拿到的是「文件不存在」，跑完整个编译才失败。

### 3.4 单引号 heredoc 里没有宿主变量

内层脚本用 `<<'INNER'` 写（要的就是不展开），于是容器里只认 `-e` 传进去的变量。
第一次跑漏了 `-e GO_TARBALL`，前两阶段全过，第 3 阶段 `tar -xzf` 才报「文件不存在」。
加环境变量时同时改三处：`podman run -e`、内层脚本读取、外层默认值。

### 3.5 清 build 目录前要 `chmod -R u+w`

`GOMODCACHE` 里的目录是 0444/0555，直接 `rm -rf` 会失败。脚本里先
`chmod -R u+w "$BUILD_DIR"`，再 `find ... -mindepth 1 -maxdepth 1 -exec rm -rf {} +`。

### 3.6 apt 源：Debian 13 基础镜像没有 ca-certificates

官方 `deb.debian.org` 慢；换国内源时如果用 `https://`，apt 全报：

```text
SSL connection failed: error:0A000086:SSL routines::certificate verify failed
```

mirrors.tuna / aliyun 的 https 都一样。原因是镜像里没装 `ca-certificates`，而装它
又得先能连源，死循环。**用 http 源**：包本身仍由 apt keyring 验签，脚本里默认
`MIRROR=http://mirrors.tuna.tsinghua.edu.cn`。

Debian 13 是 deb822 格式，源文件是 `/etc/apt/sources.list.d/debian.sources`，
直接 sed 替换 `http://deb.debian.org` 就能同时覆盖 `debian` 和 `debian-security`：

```bash
sed -i "s|http://deb.debian.org|$MIRROR|g" /etc/apt/sources.list.d/debian.sources
```

### 3.7 要 `--network=host`

容器里要 apt、下 Go、拉 Go modules。默认桥接网络可能连不上宿主代理/镜像站，
`--network=host` 直接复用宿主网络最省事。

### 3.8 宿主编 Rust，target 目录不能写死

宿主设了 `CARGO_TARGET_DIR`（`/home/z/.cargo/target`），二进制不在 `target/release`。
脚本用 `cargo metadata` 取 `target_directory` 再拼 `/release/phprt`。

### 3.9 glibc 下限

宿主 glibc 2.42，`phprt` release 二进制最高需要 GLIBC_2.39，Debian 13（2.41）能跑；
更老的镜像（比如 Debian 12）会 `GLIBC_2.39 not found`。要更老的镜像就得在容器里
编 Rust 或用 musl target。

### 3.10 `PHPRT_IN_CONTAINER=1`

容器里的 phprt 必须带这个变量，否则它会以为自己该再起一个 youki 构建环境（递归
转发）。脚本里和 `--root` 一起传。

### 3.11 rootless podman 的文件属主

容器内是 root，写回宿主仍是 uid 1000（rootless 的 user namespace 映射），不用
`chown`，也别加 `:z`（SELinux 已经整体 `label=disable`）。

## 4. 下次照这个做（最快路径）

1. 宿主 `cargo build --release`，从 `cargo metadata` 找二进制；
2. `podman run --rm --network=host --security-opt label=disable`，把仓库、build、
   downloads、`$WORK` 全部同名挂载，`-e PHPRT_IN_CONTAINER=1`；
3. 先 `sed` 换 http 国内源，再 `apt-get install build-essential cmake pkg-config
   ca-certificates xz-utils`（约 40 秒）；
4. 要测「系统 Go」就直接解 `downloads/go/go1.27.4.linux-amd64.tar.gz` 到
   `/usr/local`，别在容器里重新下载；
5. 断言写在容器里（`if phprt install; then fail; fi` 抓错误文本），末尾用
   `ls -A` 过滤 `^(build-.*|goruntime|logs|tools)$` 检查 build 顶层没多东西。

## 5. 没测的

- `gocache = "system"` / `"auto"` 在容器里的实际落点（只测了 `local` 的目录布局）；
- `--lock` 与 `goruntime = "system"` 的冲突报错在容器里没复测（单测覆盖）；
- 只跑了 amd64 + `debian:13`，arm64 / 别的发行版没测；
- 容器里 Go 版本低于要求（< 1.27）时 `system` 的报错文本没测。
