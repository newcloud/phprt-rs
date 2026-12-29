def target(ctx):
    self = ctx["self"]

    return dep(
        tools = ["cmake"],
        needs = ["zlib"],
        # 压缩后端默认只留 zlib；bzip2 / lzma / zstd 各自独立成 feature，
        # 用各自包的 *_ROOT 变量定位，避免多条 CMAKE_PREFIX_PATH 后写覆盖前写。
        # 加密后端默认关，打开时用 PHP 自己编的 openssl。
        features = {
            "bzip2": feature(
                needs = ["bzip2"],
                configure = [
                    "-DENABLE_BZIP2=ON",
                    "-DBZip2_ROOT={dep:bzip2}",
                ],
                disable = ["-DENABLE_BZIP2=OFF"],
            ),
            "lzma": feature(
                needs = ["xz"],
                configure = [
                    "-DENABLE_LZMA=ON",
                    "-DLibLZMA_ROOT={dep:xz}",
                ],
                disable = ["-DENABLE_LZMA=OFF"],
            ),
            "zstd": feature(
                needs = ["zstd"],
                configure = [
                    "-DENABLE_ZSTD=ON",
                    "-Dzstd_ROOT={dep:zstd}",
                ],
                disable = ["-DENABLE_ZSTD=OFF"],
            ),
            "encryption": feature(
                needs = ["openssl"],
                configure = [
                    "-DENABLE_OPENSSL=ON",
                    "-DOPENSSL_ROOT_DIR={dep:openssl}",
                ],
                disable = ["-DENABLE_OPENSSL=OFF"],
            ),
        },
        constraints = [
            conflicts(
                id = "libzip-static-needs-static-zstd",
                when = {"variant": "static", "feature": "zstd"},
                fact = {"unit": "self", "dep": "zstd", "variant": "shared"},
                reason = "libzip 1.12.1 CMakeLists.txt 第 265～269 行：libzip 是 static 时固定链 zstd::libzstd_static，zstd 只有 shared 时 configure 失败",
            ),
        ],
        build = cmake(
            # shared / static 各用一个构建目录；CMake 的 BUILD_SHARED_LIBS 是单开关，
            # 同一目录切换会复用缓存，两遍构建必须分开。
            build_dir = "{build}/libzip-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DENABLE_GNUTLS=OFF",
                "-DENABLE_COMMONCRYPTO=OFF",
                "-DENABLE_WINDOWS_CRYPTO=OFF",
                "-DBUILD_TOOLS=OFF",
                "-DBUILD_REGRESS=OFF",
                "-DBUILD_EXAMPLES=OFF",
                "-DBUILD_DOC=OFF",
                # ossfuzz 默认 ON（libzip 1.12.1 CMakeLists.txt 第 33 行），只是测试程序。
                "-DBUILD_OSSFUZZ=OFF",
                "-DCMAKE_PREFIX_PATH={dep:zlib}",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libzip.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libzip.a"],
            },
        ),
        desc = "libzip 库，供 PHP zip 扩展链接",
    )


TARGET = target
