# ClamAV 1.5 服务端与命令行工具，安装官方 Linux x86_64 .deb 的运行时文件。
#
# 不源码构建：ClamAV 源码 CMake 无条件要求 Rust/Cargo（libclamav_rust），这里只解包
# 官方 .deb（data.tar.gz）并复制运行所需的二进制、共享库、证书和配置示例；
# 不安装 386 MB 的 libclamav_rust.a、HTML 文档、头文件、clamsubmit/clambc/clamonacc。

CLAMAV_INSTALL = """set -eu
prefix="$1"
mkdir -p "$prefix/bin" "$prefix/sbin" "$prefix/lib/private" "$prefix/etc/certs"
install -m 0755 local/bin/clamdscan local/bin/clamscan local/bin/freshclam local/bin/clamconf "$prefix/bin/"
install -m 0755 local/sbin/clamd "$prefix/sbin/"
install -m 0755 local/lib/libclamav.so.12.1.0 local/lib/libclammspack.so.0.8.0 local/lib/libfreshclam.so.4.0.0 local/lib/libclamunrar.so.12.1.0 local/lib/libclamunrar_iface.so.12.1.0 "$prefix/lib/private/"
ln -sf libclamav.so.12.1.0 "$prefix/lib/private/libclamav.so.12"
ln -sf libclamav.so.12 "$prefix/lib/private/libclamav.so"
ln -sf libclammspack.so.0.8.0 "$prefix/lib/private/libclammspack.so.0"
ln -sf libclammspack.so.0 "$prefix/lib/private/libclammspack.so"
ln -sf libfreshclam.so.4.0.0 "$prefix/lib/private/libfreshclam.so.4"
ln -sf libfreshclam.so.4 "$prefix/lib/private/libfreshclam.so"
ln -sf libclamunrar.so.12.1.0 "$prefix/lib/private/libclamunrar.so.12"
ln -sf libclamunrar.so.12 "$prefix/lib/private/libclamunrar.so"
ln -sf libclamunrar_iface.so.12.1.0 "$prefix/lib/private/libclamunrar_iface.so.12"
ln -sf libclamunrar_iface.so.12 "$prefix/lib/private/libclamunrar_iface.so"
install -m 0644 local/etc/clamd.conf.sample local/etc/freshclam.conf.sample "$prefix/etc/"
install -m 0644 local/etc/certs/clamav.crt "$prefix/etc/certs/clamav.crt"
"""


def target(ctx):
    return product(
        build = script(
            configure = ["sh", "-c", CLAMAV_INSTALL, "clamav-install", "{prefix}"],
        ),
        artifacts = [
            "bin/clamdscan",
            "bin/clamscan",
            "bin/freshclam",
            "bin/clamconf",
            "sbin/clamd",
            "lib/private/libclamav.so.12.1.0",
            "lib/private/libclammspack.so.0.8.0",
            "lib/private/libfreshclam.so.4.0.0",
            "lib/private/libclamunrar.so.12.1.0",
            "lib/private/libclamunrar_iface.so.12.1.0",
            "etc/clamd.conf.sample",
            "etc/freshclam.conf.sample",
            "etc/certs/clamav.crt",
        ],
        profile = PROFILE,
        desc = "ClamAV " + ctx["product_series"] + " 病毒扫描服务端与命令行工具（官方预编译包）",
    )


TARGET = target
