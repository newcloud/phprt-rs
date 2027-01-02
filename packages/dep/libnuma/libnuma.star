# libnuma：PostgreSQL 的 --with-libnuma 需要 libnuma 头文件、共享库和 numa.pc。
#
# numactl 的构建同时包含命令行工具；这里只安装库、头文件和 pkg-config 文件，
# 不把 numactl / numastat 等工具带进产品依赖前缀。
def target(ctx):
    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--libdir={prefix}/lib",
            ],
            make = [
                "make",
                "make install-libLTLIBRARIES install-includeHEADERS install-pkgconfigDATA",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libnuma.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libnuma.a"],
            },
        ),
        desc = "libnuma（numactl）库，供 PostgreSQL 的 NUMA 支持链接",
    )


TARGET = target
