# nginx 1.29 / 1.30 / 1.31 共用产品入口：PCRE2、OpenSSL、zlib 用 phprt 编译好的依赖库，
# 组件模块折叠进 nginx 的 ./configure。
#
# --with-cc-opt / --with-ld-opt 是单值选项（同一个选项出现两次，后一个覆盖前一个），
# 所以用 configure_options 写：基础值和 feature 追加的值按顺序合并成一条参数。
# Feature `xcrypt`（bundle 默认启用）引入 libxcrypt 并追加 -L；libxcrypt 的默认
# static 变体由 bundle 的 [dep_variants] 指定，nginx 的 -lcrypt 命中 libcrypt.a，
# 产物不再依赖宿主 libcrypt.so.1，Debian 编的包也能在 Fedora 上直接跑。
# 关掉 feature 时合并结果里没有 libxcrypt 的 -L，不会因为 deps/ 里留着上次的
# libcrypt.a 又悄悄静态链进去。

TOOLCHAIN = toolchain(
    gcc = [toolchain_range(min = "8")],
    gxx = [toolchain_range(min = "8")],
)

# 可选的编译模块：默认全开，由 --modules 覆盖。nginx 没有对应的 --without-*，
# 未选中时不生成参数。
MODULES = {
    "http_ssl": {"flags": ["--with-http_ssl_module"]},
    "http_v2": {"flags": ["--with-http_v2_module"]},
    "http_stub_status": {"flags": ["--with-http_stub_status_module"]},
}


def target(ctx):
    series = ctx["product_series"]

    return product(
        toolchain = TOOLCHAIN,
        needs = ["pcre2", "openssl", "zlib"],
        features = {
            "xcrypt": feature(
                needs = ["libxcrypt"],
                configure_options = {
                    "--with-ld-opt": [
                        "-L{dep:libxcrypt}/lib",
                        "-Wl,-rpath,{dep:libxcrypt}/lib",
                    ],
                },
            ),
        },
        build = autoconf(
            configure = [
                "--prefix={tree}",
                "--sbin-path={tree}/sbin/nginx",
                "--conf-path={tree}/etc/nginx.conf",
                "--pid-path={tree}/var/nginx.pid",
                "--lock-path={tree}/var/nginx.lock",
                "--http-log-path={tree}/var/log/access.log",
                "--error-log-path={tree}/var/log/error.log",
            ],
            # nginx 的 configure 不读环境 LDFLAGS，链接命令是 Makefile 里的
            # $(LINK)（= $(CC)）。phprt 注入的 Linker（-fuse-ld=...）和 Clang LTO
            # 的链接参数都在 LDFLAGS 里，这里把它接进 LINK；不这样做时 Clang 的
            # fat LTO 对象会静默按原生代码链接，--linker 也不生效。
            make = [
                "make LINK='$(CC) '\"$LDFLAGS\"",
                "make install",
            ],
        ),
        configure_options = {
            "--with-cc-opt": [
                "-I{dep:openssl}/include",
                "-I{dep:pcre2}/include",
                "-I{dep:zlib}/include",
            ],
            "--with-ld-opt": [
                "-L{dep:openssl}/lib", "-Wl,-rpath,{dep:openssl}/lib",
                "-L{dep:pcre2}/lib", "-Wl,-rpath,{dep:pcre2}/lib",
                "-L{dep:zlib}/lib", "-Wl,-rpath,{dep:zlib}/lib",
            ],
        },
        artifacts = ["sbin/nginx"],
        domain = {"modules": MODULES},
        profile = PROFILE,
        desc = "nginx " + series + " 本体",
    )


TARGET = target
