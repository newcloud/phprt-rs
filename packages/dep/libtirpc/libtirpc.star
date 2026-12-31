# libtirpc：MySQL 的 RPC 支持（WITH_TIRPC=system）用 pkg-config 找它。
#
# 包名是 libtirpc，消费方的槽名是 tirpc；用 package.toml 的 [provides] 填这个槽。
# 关掉 GSSAPI，避免把 krb5 拖进来；MySQL 只需要 RPC 本身。
#
# 不用 autoconf flow：libtirpc 的 configure 和 make 步骤需要显式控制。
def target(ctx):
    return dep(
        needs = [],
        build = script(
            configure = [
                "./configure",
                "--prefix={prefix}",
                "--disable-gssapi",
                # 1.3.5 的 auth_none.c 还是 K&R 风格的
                # `extern bool_t xdr_opaque_auth();`；GCC 15 默认 C23 会把 `()`
                # 当成无参数函数并报错。只在 libtirpc 自己的构建里退回 gnu17，
                # 不动产品全局的 C 标准。-std=gnu17 放在 make 步骤追加（见下）。
            ],
            # 1.3.8 的 src/libtirpc.map.in 第 299～300 行无条件导出
            # authdes_getucred / rpc_gss_getcred，它们只在 GSS 打开时编译
            # （src/Makefile.am 第 53 行 if GSS）；--disable-gssapi 下未定义。
            # GNU ld 忽略，lld 默认报错；--undefined-version 两者都认。
            # CFLAGS / LDFLAGS 都在 make 上追加：configure 不经 shell，写成
            # configure 参数会覆盖环境注入的值（-flto、linker、-I / -L）。
            make = [
                "make CFLAGS=\"-O2 $CFLAGS -std=gnu17\" LDFLAGS=\"$LDFLAGS -Wl,--undefined-version\"",
                "make install",
            ],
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
