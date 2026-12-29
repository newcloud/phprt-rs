# OpenSSL 3.5 / 4.0：有 no-apps，apps feature 默认关。

def ssl_dir(ctx):
    # 默认 CA 目录跟发行版走；认不出发行版时退回安装前缀，不写死宿主路径。
    host = ctx.get("host") or {}
    family = host.get("family", "")
    if family == "rpm":
        return "/etc/pki/tls"
    if family == "deb":
        return "/etc/ssl"
    return "{prefix}/ssl"


def zlib_feature():
    # zlib 压缩支持：Configure 默认关（3.5.10 Configure 第 625～626 行 "default"
    # 禁用），用 zlib 打开并链接 libz；各线都认 --with-zlib-include / --with-zlib-lib。
    return feature(
        desc = "zlib 压缩支持（链接 libz）",
        needs = ["zlib"],
        configure = [
            "zlib",
            "--with-zlib-include={dep:zlib}/include",
            "--with-zlib-lib={dep:zlib}/lib",
        ],
        disable = ["no-zlib"],
    )


def target(ctx):
    major = ctx["self"]["line"].split(".")[0]
    return dep(
        needs = [],
        features = {
            "zlib": zlib_feature(),
            # 3.5 / 4.0 起才有 no-apps，默认关。Configure 用 enable-<feature> 重新
            # 打开默认功能；裸写 apps 会被当成构建目标（target）。
            "apps": feature(
                desc = "构建并安装 openssl 命令行程序",
                configure = ["enable-apps"],
                disable = ["no-apps"],
            ),
        },
        # openssl 的 Configure 是 Perl 脚本，开头就用 FindBin。Debian/Ubuntu 的
        # perl-base、Fedora 的 perl-interpreter 都只带命令不带这个模块，所以这里
        # 声明一个具名检查 findbin：检查怎么写、失败后装什么包，都定义在
        # recipes/tools/perl.star 里。check 不过时按"缺命令"提示装完整 perl。
        tools = [tool("perl", min = "5.20", feature_checks = ["findbin"])],
        build = autoconf(
            script = "./Configure",
            configure = [
                "--prefix={prefix}",
                "--openssldir=" + ssl_dir(ctx),
                "--libdir=lib",
                "no-tests",
            ],
            make = ["make", "make install_sw"],
            # 选 static 时用 shared.off 追加 no-shared；static+shared 分两遍构建。
            shared = {
                "on": ["shared"],
                "off": ["no-shared"],
                "artifacts": ["lib/libssl.so." + major, "lib/libcrypto.so." + major],
            },
            static = {"on": [], "artifacts": ["lib/libssl.a", "lib/libcrypto.a"]},
        ),
        desc = "OpenSSL 库，供 PHP openssl 扩展链接",
    )


TARGET = target
