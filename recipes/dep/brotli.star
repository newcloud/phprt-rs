def target(ctx):
    self = ctx["self"]

    return dep(
        name = "brotli",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = [],
        # ngx_brotli 只链接 libbrotlienc / libbrotlicommon；测试和工具用不到，
        # 关掉减少构建时间。
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBROTLI_DISABLE_TESTS=ON",
                "-DBROTLI_BUILD_TOOLS=OFF",
            ],
            separate_builds = True,
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libbrotlienc.so", "lib/libbrotlicommon.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libbrotlienc.a", "lib/libbrotlicommon.a"],
            },
        ),
        desc = "Brotli 压缩库，供 nginx 的 ngx_brotli 模块链接",
    )


TARGET = target
