def target(ctx):
    self = ctx["self"]

    return dep(
        name = "bzip2",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        # 上游没有 configure，只有两个 Makefile：
        # - Makefile 出 libbz2.a（make install 只装 .a 和头文件）
        # - Makefile-libbz2_so 出 libbz2.so.1.0.8（自带软链，但不安装）
        # 两个目标共用同一批 .o，先跑 shared 让对象带 -fPIC，再归档静态库；
        # 反过来会让静态构建的 .o 被 Makefile-libbz2_so 当成最新、链接失败。
        build = script(
            make = [
                "make -f Makefile-libbz2_so",
                "make libbz2.a",
                "install -d {prefix}/lib {prefix}/include",
                "install -m0644 bzlib.h {prefix}/include/bzlib.h",
                "install -m0644 libbz2.a {prefix}/lib/libbz2.a",
                "install -m0755 libbz2.so.1.0.8 {prefix}/lib/libbz2.so.1.0.8",
                "ln -sf libbz2.so.1.0.8 {prefix}/lib/libbz2.so.1.0",
                "ln -sf libbz2.so.1.0.8 {prefix}/lib/libbz2.so",
            ],
            clean = [
                "make clean",
                "rm -f libbz2.so.1.0.8 libbz2.so.1.0 bzip2-shared",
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
