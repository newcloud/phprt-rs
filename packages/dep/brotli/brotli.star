def target(ctx):
    return dep(
        tools = ["cmake"],
        needs = [],
        # 测试和工具用不到，关掉减少构建时间；库全部声明，nginx 的 ngx_brotli
        # 链接 enc / common，FrankenPHP 的 caddy-cbrotli 还会链接 dec。
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBROTLI_DISABLE_TESTS=ON",
                "-DBROTLI_BUILD_TOOLS=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libbrotlienc.so", "lib/libbrotlidec.so", "lib/libbrotlicommon.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libbrotlienc.a", "lib/libbrotlidec.a", "lib/libbrotlicommon.a"],
            },
        ),
        desc = "Brotli 压缩库，供 nginx 的 ngx_brotli、PHP brotli 扩展等链接",
    )


TARGET = target
