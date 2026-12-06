# xcaddy：用 Go 的 `go install` 安装，没有源码包，所以不写进 catalog。
#
# 版本写在这里；升级时改 VERSION。宿主机已经有满足版本的 xcaddy 时优先用宿主，
# 否则由 phprt 用解析到的 Go（>= 1.27）装到 build/tools/xcaddy-<版本>/。
# Go 的三个缓存目录由 go_env() 处理（默认落在 build/goruntime/），第一次编译需要
# 能访问 GOPROXY。

VERSION = "0.4.7"

TARGET = tool_target(
    name = "xcaddy",
    version = VERSION,
    build = script(
        make = [
            "mkdir -p {prefix}/bin",
            "GOBIN={prefix}/bin go install github.com/caddyserver/xcaddy/cmd/xcaddy@v" + VERSION,
        ],
        clean = [],
    ),
    artifacts = ["bin/xcaddy"],
    tools = [tool("go", min = "1.27", probe = ["version"])],
    env = go_env(),
    desc = "构建期工具：xcaddy 生成 Caddy 并编译",
)
