# xcaddy：用 Go 的 `go install` 安装，没有源码包，所以不写进 catalog。
#
# 版本写在这里；升级时改 VERSION。宿主机已经有满足版本的 xcaddy 时优先用宿主，
# 否则由 phprt 用解析到的 Go（>= 1.27）装到 build/tools/xcaddy-<版本>/。
# Go 的模块缓存落在 build/ 目录，第一次编译需要能访问 GOPROXY。

VERSION = "0.4.7"

TARGET = tool_target(
    name = "xcaddy",
    version = VERSION,
    make = [
        "mkdir -p {prefix}/bin",
        "GOBIN={prefix}/bin go install github.com/caddyserver/xcaddy/cmd/xcaddy@v" + VERSION,
    ],
    artifacts = ["bin/xcaddy"],
    tools = [tool("go", min = "1.27", probe = ["version"])],
    env = {
        # built Go 时指向私有安装前缀；宿主 Go 时这一项跳过。
        "GOROOT": "{tool:go}",
        "GOTOOLCHAIN": "local",
        "GOMODCACHE": "{build_root}/gomodcache",
        "GOCACHE": "{build_root}/gocache",
        "GOPATH": "{build_root}/gopath",
    },
    desc = "构建期工具：xcaddy 生成 Caddy 并编译",
)
