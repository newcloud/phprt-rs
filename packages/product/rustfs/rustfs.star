# RustFS 1.1 S3 兼容对象存储服务端，直接安装官方 gnu 预编译二进制包。
#
# 不编译源码，不需要 Rust/Cargo 工具链；只复制 zip 里的 rustfs 二进制，
# 不安装约 99 MB 的 cpu-symbol-catalog。

RUSTFS_INSTALL = """set -eu
prefix="$1"
mkdir -p "$prefix/bin"
install -m 0755 rustfs "$prefix/bin/rustfs"
"""


def target(ctx):
    return product(
        build = script(
            configure = ["sh", "-c", RUSTFS_INSTALL, "rustfs-install", "{prefix}"],
        ),
        artifacts = ["bin/rustfs"],
        profile = PROFILE,
        desc = "RustFS " + ctx["product_series"] + " S3 兼容对象存储（官方 gnu 二进制包）",
    )


TARGET = target
