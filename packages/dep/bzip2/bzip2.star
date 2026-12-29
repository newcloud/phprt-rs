def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        # 上游没有 configure，只有两个 Makefile：
        # - Makefile 出 libbz2.a（make install 只装 .a 和头文件）
        # - Makefile-libbz2_so 出 libbz2.so.1.0.8（自带软链，但不安装）
        # 两个目标共用同一批 .o，先跑 shared 让对象带 -fPIC，再归档静态库；
        # 反过来会让静态构建的 .o 被 Makefile-libbz2_so 当成最新、链接失败。
        build = script(
            make = [
                # Makefile-libbz2_so 第 38 行的 .so 链接命令不读 LDFLAGS，phprt 的构建期
                # rpath 进不去；补上 $(LDFLAGS)，make 从环境里取值。
                "sed -i 's/^\\t$(CC) -shared /\\t$(CC) -shared $(LDFLAGS) /' Makefile-libbz2_so",
                "make -f Makefile-libbz2_so",
                "make libbz2.a",
                "install -d {prefix}/lib {prefix}/include",
                "install -m0644 bzlib.h {prefix}/include/bzlib.h",
                "install -m0644 libbz2.a {prefix}/lib/libbz2.a",
                "install -m0755 libbz2.so.1.0.8 {prefix}/lib/libbz2.so.1.0.8",
                "ln -sf libbz2.so.1.0.8 {prefix}/lib/libbz2.so.1.0",
                "ln -sf libbz2.so.1.0.8 {prefix}/lib/libbz2.so",
            ],
            shared = {
                "on": [],
                "artifacts": ["lib/libbz2.so.1.0.8"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libbz2.a"],
            },
        ),
        desc = "bzip2 压缩库，供 libzip 的 bzip2 后端链接",
    )


TARGET = target
