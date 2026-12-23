def ssl_dir(ctx):
    # 默认 CA 目录跟发行版走；认不出发行版时退回安装前缀，不写死宿主路径。
    host = ctx.get("host") or {}
    family = host.get("family", "")
    if family == "rpm":
        return "/etc/pki/tls"
    if family == "deb":
        return "/etc/ssl"
    return "{prefix}/ssl"


def target(ctx):
    self = ctx["self"]
    line = self["line"]
    openssldir = "--openssldir=" + ssl_dir(ctx)

    if line == "1.1.1":
        script = "./config"
        configure = [
            "--prefix={prefix}",
            openssldir,
            "--libdir=lib",
            "no-tests",
        ]
        shared_artifacts = ["lib/libssl.so.1.1", "lib/libcrypto.so.1.1"]
        static_artifacts = ["lib/libssl.a", "lib/libcrypto.a"]
    else:
        major = line.split(".")[0]
        script = "./Configure"
        configure = [
            "--prefix={prefix}",
            openssldir,
            "--libdir=lib",
            "no-tests",
        ]
        shared_artifacts = ["lib/libssl.so." + major, "lib/libcrypto.so." + major]
        static_artifacts = ["lib/libssl.a", "lib/libcrypto.a"]

    # 1.1.1 / 3.0 的 Configure 不认 no-apps，无法关闭命令行程序；3.5 / 4.0 起
    # 才有这个开关。只在支持的线上暴露 apps feature，默认关。
    features = {}
    if line in ["3.5", "4.0"]:
        features["apps"] = feature(
            desc = "构建并安装 openssl 命令行程序",
            # Configure 用 enable-<feature> 重新打开默认功能；裸写 apps 会被当成
            # 构建目标（target）。
            configure = ["enable-apps"],
            disable = ["no-apps"],
        )

    return dep(
        needs = [],
        features = features,
        # openssl 的 Configure 是 Perl 脚本，开头就用 FindBin。Debian/Ubuntu 的
        # perl-base、Fedora 的 perl-interpreter 都只带命令不带这个模块，所以这里
        # 声明一个具名检查 findbin：检查怎么写、失败后装什么包，都定义在
        # recipes/tools/perl.star 里。check 不过时按"缺命令"提示装完整 perl。
        tools = [tool("perl", min = "5.20", feature_checks = ["findbin"])],
        build = autoconf(
            script = script,
            configure = configure,
            make = ["make", "make install_sw"],
            # 选 static 时用 shared.off 追加 no-shared；static+shared 分两遍构建。
            shared = {
                "on": ["shared"],
                "off": ["no-shared"],
                "artifacts": shared_artifacts,
            },
            static = {"on": [], "artifacts": static_artifacts},
        ),
        desc = "OpenSSL 库，供 PHP openssl 扩展链接",
    )


TARGET = target
