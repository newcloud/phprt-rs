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
    # go_env() 带 GOROOT 和三个缓存目录：缓存按 gocache 策略落在
    # <build>/goruntime/，或者整项跳过用构建环境的。
    env = go_env({"CC": "gcc", "CXX": "g++"}),
    audit = "none",
)
