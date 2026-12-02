# goruntime / gocache 在「有系统 Go」时的行为

2026-12-02 20:54。podman + Debian 13，验证构建环境里已经装了 Go 时，
`goruntime` 选哪一版、会不会动系统 Go 的配置、缓存写到哪里。

脚本：本目录 `test.sh`（用完即弃，硬编码 `/home/z/testphp` 的路径）。

## 方法

- 容器 `debian:13`，apt 换清华 http 源，装 `build-essential cmake pkg-config xz-utils`
- 系统 Go 用 `downloads/go/go1.27.4.linux-amd64.tar.gz` 解到 `/usr/local`，
  把真实二进制改名 `go.real`，前面套一个记录调用的 shim（写 `/tmp/go-calls.log`），
  这样能证明 phprt 到底调没调系统 go
- 构建目录用独立的 `/tmp/opencode/go-policy-build`，不碰宿主 `/home/z/testphp/build`
- PHP 用现成的 `.phprt/php-8.6.0`（ZTS + embed），不重编

## 结果

三种策略的解析（`gocache = "local"`，系统 Go 满足 >= 1.27）：

| `goruntime` | plan |
| --- | --- |
| `auto` | `go 1.27.4 (host)` |
| `local` | `go 1.27.4 (store) -> <build>/tools/go-1.27.4` |
| `system` | `go 1.27.4 (host)` |

A. `goruntime = "local"` + `gocache = "local"`（系统 Go 装着但不用）

- shim 记录的系统 go 调用次数 **0**，编译成功，产物能跑
- `/root/.cache` 空、`/root/go` 不存在、`/root/.config/go/env` 没生成
- `go env` 的 GOCACHE / GOMODCACHE / GOPATH 保持 Go 默认值，没被改

B. `goruntime = "system"` + `gocache = "local"`

- 系统 go 被调用 11 次（编译确实走了 `/usr/local/go`），打印「构建参数有变化」后重编
- 但缓存仍然落在 `<build>/goruntime/{gocache,gomodcache,gopath}`：
  `/root/.cache` 仍然空、`/root/go` 仍然不存在
- 结论：`goruntime` 只决定用哪个 go 二进制，不影响缓存位置

C. `goruntime = "system"` + `gocache = "system"`

- `<build>/goruntime/gocache` 的 mtime 不变（没被写）
- `/root/.cache/go-build` 和 `/root/go/pkg` 出现，用的是构建环境自己的缓存
- 结论：`gocache` 才是三个缓存目录的开关，和 `goruntime` 独立

三轮跑完 `/root/.config/go/env` 始终不存在，`go env GOROOT` 仍是 `/usr/local/go`：
phprt 没有写 `go env -w`，也没改系统 Go 的配置。

## 没测

- 系统 Go 版本低于要求（< 1.27）时 `auto` 会不会退回本地、`system` 的报错文本
- `gocache = "auto"`（只测了 local / system）
- arm64

## 可能的问题

- shim 只记录调用，不能证明每次调用都执行成功；失败由构建本身兜住
