# ClamAV 各系列共用的产品 profile。
#
# 只安装官方预编译 .deb 的运行时文件，不声明也不需要 C/C++/CMake/Rust 构建工具。

PROFILE = product_profile(
    tools = [
        "sh",
    ],
    runtime = runtime(
        rpath = {
            "bin/*": "$ORIGIN/../lib/private",
            "sbin/*": "$ORIGIN/../lib/private",
            "lib/private/*.so*": "$ORIGIN",
        },
    ),
    verify = ["{tree}/bin/clamscan", "--version"],
    entry = "",
    audit = "none",
)
