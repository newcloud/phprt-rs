# FrankenPHP 各系列共用的产品 profile。
#
# 这个产品没有源码包：xcaddy 直接从 Go module proxy 取 FrankenPHP 和 Caddy，
# phprt 只准备依赖（watcher-c、brotli）和构建环境。

PROFILE = product_profile(
    tools = [
        # go / xcaddy 宿主不满足版本时由 phprt 准备；宿主满足就优先用宿主。
        tool("go", min = "1.27", probe = ["version"]),
        tool("xcaddy", min = "0.4.7", probe = ["version"]),
        tool("pkg-config", min = "0.29"),
        tool("patchelf", min = "0.13"),
        "sh",
    ],
    runtime = runtime(
        lib_dir = "lib/phprt",
        rpath = {
            "bin/*": "$ORIGIN/../lib/phprt:{input:php_path}/lib:{input:php_path}/lib/phprt",
        },
    ),
    verify = ["{tree}/bin/frankenphp", "version"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
        # Go 的模块和编译缓存放在构建目录，跨 FrankenPHP 系列复用，不进安装树。
        "GOMODCACHE": "{build_root}/gomodcache",
        "GOCACHE": "{build_root}/gocache",
        "GOPATH": "{build_root}/gopath",
        # 版本由 phprt 的工具解析决定，不让 go 自己再下载工具链。
        "GOTOOLCHAIN": "local",
        # built Go 时指向私有安装前缀；宿主 Go 时这一项跳过，沿用宿主 GOROOT。
        "GOROOT": "{tool:go}",
    },
    audit = "none",
)
