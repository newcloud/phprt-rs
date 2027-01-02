def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        # krb5 的 tarball 只有 src/configure；从解压根目录直接跑 src/configure
        # 就是上游支持的 out-of-tree 构建，make 也留在同一个目录。
        build = autoconf(
            script = "src/configure",
            configure = [
                "--prefix={prefix}",
                # 关掉所有会自动探测宿主 OpenSSL / keyutils / lmdb / libedit 的
                # 可选项。curl 的 GSSAPI 只要 libgssapi_krb5，不需要 PKINIT、
                # TLS 模块或 SPAKE 的 OpenSSL 后端。
                "--disable-pkinit",
                "--with-tls-impl=no",
                "--without-spake-openssl",
                "--without-keyutils",
                "--without-lmdb",
                "--without-libedit",
                "--disable-nls",
                "--disable-rpath",
                # 上游默认先用 pkg-config 找宿主 libverto，找到就链系统的；显式关掉走
                # 源码自带的 util/verto，krb5 不再依赖宿主 /lib64/libverto.so.1。
                "--without-system-verto",
            ],
            # 上游 kadmin/dbutil/kdb5_util.c 和 lib/kadm5/srv/server_kdb.c 都有全局
            # master_keyblock（tests 也有同名 master_princ 等全局变量），GCC 10+ 默认
            # -fno-common 时静态链接报 multiple definition；-fcommon 恢复旧 C 的 tentative
            # definition 合并行为，静态/共享都加（上游在 GCC 10 前就是这样编的）。
            make = [
                "make CFLAGS=\"$CFLAGS -fcommon\"",
                "make install CFLAGS=\"$CFLAGS -fcommon\"",
            ],
            # krb5 默认 shared=yes、static=no；切静态必须两个开关一起给。
            shared = {
                "on": [],
                "off": ["--enable-static", "--disable-shared"],
                "artifacts": ["lib/libgssapi_krb5.so"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libgssapi_krb5.a"],
            },
        ),
        desc = "MIT Kerberos 库，libcurl 的 GSSAPI 后端",
    )


TARGET = target
