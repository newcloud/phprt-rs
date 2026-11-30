def target(ctx):
    self = ctx["self"]

    return dep(
        name = "brotli",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = [],
        # ngx_brotli 只链接 libbrotlienc / libbrotlicommon；测试、工具和静态库
        # 都用不到，关掉减少构建时间。
        configure = [
            "cmake",
            "-S", "{build}",
            "-B", "{build}",
            "-DCMAKE_INSTALL_PREFIX={prefix}",
            "-DCMAKE_INSTALL_LIBDIR=lib",
            "-DCMAKE_BUILD_TYPE=Release",
            "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
            "-DBUILD_SHARED_LIBS=ON",
            "-DBROTLI_DISABLE_TESTS=ON",
            "-DBROTLI_BUILD_TOOLS=OFF",
        ],
        make = [
            "cmake --build {build}",
            "cmake --install {build}",
        ],
        artifacts = ["lib/libbrotlienc.so"],
        desc = "Brotli 压缩库，供 nginx 的 ngx_brotli 模块链接",
    )


TARGET = target
