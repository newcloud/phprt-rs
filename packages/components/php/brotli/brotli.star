def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["brotli"],
        modes = ["static", "shared"],
        needs = ["libbrotli"],
        tools = [tool("autoconf", min = "2.68")],
        # brotli 扩展默认会编译源码包里的 brotli 拷贝；显式用树内 libbrotli，
        # 依赖版本和运行库由 phprt 的 pkg-config 包装脚本定位。
        configure = ["--enable-brotli", "--with-libbrotli"],
        ignored = {
            "--enable-apcu": "少用：接入 APCu 序列化器；APCu 不是必需依赖，不探测",
        },
        ini = "20-brotli.ini",
        desc = "Brotli 压缩扩展，依赖树内 brotli 库",
    )


TARGET = target
