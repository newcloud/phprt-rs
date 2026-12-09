def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libpsl",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        # 默认的运行时 IDNA 转换用 libidn2（Fedora 同款）；libpsl 自己还会直接
        # 调 libunistring 的 u8_* 函数，所以两个库都要声明。
        needs = ["libidn2", "libunistring"],
        tools = ["python3"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-rpath",
                "--disable-nls",
                "--disable-man",
                # 把 PSL 数据编进库里。默认版本运行时读编译期烘死的
                # /usr/share/publicsuffix/public_suffix_list.dat，树搬走后失效。
                "--enable-builtin",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libpsl.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libpsl.a"],
            },
        ),
        desc = "libpsl 库，libcurl 的公共后缀（cookie）检查",
    )


TARGET = target
