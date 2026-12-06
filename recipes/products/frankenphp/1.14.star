# FrankenPHP 1.14：xcaddy 直接安装，PHP 由用户预先用 phprt 编好。
#
# 版本写在 recipe 里：这个产品不走 catalog 下载源码，xcaddy 自己从 Go module
# proxy 取 github.com/dunglas/frankenphp/caddy@v1.14.0（它再依赖 frankenphp 本体）。

SERIES = "1.14"
VERSION = "1.14.0"

# --php-path 是 FrankenPHP 自己的输入，写在 domain 里；src/domain/frankenphp.rs 解读。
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

# xcaddy 生成 Caddy 的 main 包再编译；FrankenPHP 和三个 Caddy 模块都写死版本，
# 避免 `--with` 取最新导致漂移。
MAKE = [
    ("CGO_ENABLED=1 " +
     "CGO_CFLAGS=\"$(php-config --includes) -I{dep:watcher}/include\" " +
     "CGO_LDFLAGS=\"$(php-config --ldflags) $(php-config --libs) " +
     "-L{input:php_path}/lib -Wl,-rpath,{input:php_path}/lib " +
     "-Wl,-rpath,{input:php_path}/lib/phprt " +
     "-L{dep:watcher}/lib -lwatcher-c " +
     "-Wl,-rpath,{dep:watcher}/lib -Wl,-rpath,{dep:brotli}/lib\" " +
     "XCADDY_GO_BUILD_FLAGS=\"-ldflags='-w -s' " +
     "-tags=nobadger,nomysql,nopgx,deprecated_topic,deprecated_claim\" " +
     "xcaddy build " +
     "--output {prefix}/bin/frankenphp " +
     "--with github.com/dunglas/frankenphp/caddy@v1.14.0 " +
     "--with github.com/dunglas/mercure/caddy@v1.1.6 " +
     "--with github.com/dunglas/vulcain/caddy@v1.4.6 " +
     "--with github.com/dunglas/caddy-cbrotli@v1.0.1"),]

TOOLCHAIN = toolchain(
    gcc = [toolchain_range(min = "9")],
    # patchelf 是 C++ 写的，干净镜像里只装 gcc 会在它 configure 时失败。
    gxx = [toolchain_range(min = "9")],
)

TARGET = product(
    name = "frankenphp",
    series = SERIES,
    version = VERSION,
    needs = ["watcher", "brotli"],
    build = script(
        make = MAKE,
        clean = [],
    ),
    artifacts = ["bin/frankenphp"],
    domain = DOMAIN,
    profile = PROFILE,
    toolchain = TOOLCHAIN,
    desc = "FrankenPHP 1.14：把 libphp 嵌进 Caddy",
)
