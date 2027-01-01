# MariaDB 11.4 / 12.3 各系列共用的产品 profile。
#
# STANDALONE 安装布局：二进制在 bin/，库在 lib/，插件在 lib/plugin/，
# mariadb-install-db 在 scripts/；managed 依赖库由 phprt 复制到 lib/phprt，
# 二进制、共享库和插件通过 $ORIGIN rpath 查找同一棵树内的库。

PROFILE = product_profile(
    tools = [
        tool("cmake", min = "3.19"),
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("pkg-config", min = "0.29"),
        tool("bison", min = "2.4"),
        tool("perl", min = "5.20"),
        "sh",
    ],
    runtime = runtime(
        lib_dir = "lib/phprt",
        rpath = {
            "bin/*": "$ORIGIN/../lib:$ORIGIN/../lib/phprt",
            "lib/*.so*": "$ORIGIN:$ORIGIN/phprt",
            "lib/plugin/*.so*": "$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt",
        },
    ),
    verify = ["{tree}/bin/mariadbd", "--version"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
