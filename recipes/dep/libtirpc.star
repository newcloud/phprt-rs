# libtirpc：MySQL 的 RPC 支持（WITH_TIRPC=system）用 pkg-config 找它。
#
# 包名是 libtirpc，消费方的槽名是 tirpc；用 PROVIDES 声明能填这个槽。
# 关掉 GSSAPI，避免把 krb5 拖进来；MySQL 只需要 RPC 本身。
#
# 不用 autoconf flow：libtirpc 的 distclean 会把 Makefile.in 一起删掉
# （DISTCLEANFILES = Makefile.in），参数变化时再 configure 就找不到输入文件。
# 这里用 script flow，clean 只跑 make clean。
PROVIDES = {
    "1.3": {"tirpc": ["1.3"]},
}


def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libtirpc",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = script(
            configure = [
                "./configure",
                "--prefix={prefix}",
                "--disable-gssapi",
                # 1.3.5 的 auth_none.c 还是 K&R 风格的
                # `extern bool_t xdr_opaque_auth();`；GCC 15 默认 C23 会把 `()`
                # 当成无参数函数并报错。只在 libtirpc 自己的构建里退回 gnu17，
                # 不动产品全局的 C 标准。
                "CFLAGS=-O2 -std=gnu17",
            ],
            make = ["make", "make install"],
            # 首次 configure 失败时没有 Makefile；clean 不能因此让重跑失败。
            clean = ["make clean || true"],
            shared = {
                "on": ["--enable-shared"],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libtirpc.so"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libtirpc.a"],
            },
        ),
        desc = "libtirpc，MySQL 的 RPC 支持依赖它",
    )


TARGET = target
