def target(ctx):
    self = ctx["self"]

    return dep(
        needs = ["openssl"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--with-defaults",
                # PHP 只链接客户端库；agent / 命令行工具 / 文档 / MIB / 脚本都不需要。
                "--disable-agent",
                "--disable-applications",
                "--disable-manuals",
                "--disable-scripts",
                "--disable-mibs",
                "--disable-embedded-perl",
                "--disable-perl-cc-checks",
                "--without-perl-modules",
                "--without-python-modules",
                "--without-rpm",
                # SNMPv3 的认证 / 加密走树内 OpenSSL；net-snmp-config 会把它写进
                # external libs，静态折叠时由依赖图提供对应静态库。
                "--with-openssl={dep:openssl}",
            ],
            # 上游顶层 install 会把 installsubdirs / installlibs 并行展开；net-snmp
            # 在 install 阶段还会 relink agent 库，并行时 libnetsnmpmibs 会抢在
            # libnetsnmpagent.so 生成前链接而失败。安装阶段串行执行。
            make = ["make", "make -j1 install"],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libnetsnmp.so"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libnetsnmp.a"],
            },
        ),
        desc = "Net-SNMP 客户端库，供 PHP snmp 扩展链接",
    )


TARGET = target
