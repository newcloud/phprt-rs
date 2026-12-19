def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ffi"],
        modes = ["static", "shared"],
        needs = ["libffi"],
        # shared 走 phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        # ext/ffi/config.m4 用 PKG_CHECK_MODULES 查 libffi >= 3.0.11，
        # --with-ffi 不接受目录参数；路径由构建环境的 PKG_CONFIG_PATH 注入。
        configure = ["--with-ffi"],
        source_path = "ext/ffi",
        ini = "20-ffi.ini",
        desc = "PHP FFI 扩展，依赖 libffi",
    )


TARGET = target
