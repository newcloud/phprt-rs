# RustFS 各系列共用的产品 profile。
#
# 只安装官方预编译二进制，不声明或调用 Rust / Cargo。

PROFILE = product_profile(
    tools = [
        "sh",
    ],
    verify = ["{tree}/bin/rustfs", "--version"],
    entry = "",
    audit = "none",
)
