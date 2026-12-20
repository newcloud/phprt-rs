def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["zstd"],
        modes = ["static", "shared"],
        needs = ["libzstd"],
        tools = [tool("autoconf", min = "2.68")],
        # zstd 扩展默认会编译源码包里的 zstd 拷贝；显式用树内 libzstd 1.6，
        # 依赖版本和运行库由 phprt 的 pkg-config 包装脚本定位。
        configure = ["--enable-zstd", "--with-libzstd"],
        ignored = {
            "--enable-apcu": "少用：接入 APCu 序列化器；APCu 不是必需依赖，不探测",
            "--enable-coverage": "调试用途：代码覆盖率",
        },
        ini = "20-zstd.ini",
        desc = "Zstandard 压缩扩展，依赖树内 zstd 库",
    )


TARGET = target
