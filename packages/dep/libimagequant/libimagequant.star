def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # libimagequant 2.18 的 configure 把 "$CC" 当成单条命令执行；
                # sccache 包成 "sccache gcc" 时会被当成不存在的命令，这里显式指定编译器。
                # 按 ctx["compiler"] 选：写死 gcc 时 clang 的 LTO 参数（-flto=thin）gcc 不认。
                "CC=" + ("clang" if ctx["compiler"] == "clang" else "gcc"),
            ],
            # Makefile 的 all 固定构建 static + shared，install 两个都装；
            # 没有只产一种的 configure 开关。
            shared = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libimagequant.so"],
            },
            static = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libimagequant.a"],
            },
        ),
        desc = "libimagequant 库，供 gd 的调色板量化支持使用",
    )


TARGET = target
