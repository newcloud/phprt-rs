def target(ctx):
    self = ctx["self"]

    return dep(
        # CSL 解析器由 src/libmemcached/csl/parser.yy 和 scanner.l 生成，
        # 源码包里没有预生成文件，CMake 会按 find_package 的版本要求探测。
        tools = ["cmake", tool("bison", min = "2.3"), "flex"],
        needs = [],
        # SASL、memaslap、文档和测试都用不到，关掉减少外部探测。
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBUILD_TESTING=OFF",
                "-DBUILD_DOCS=OFF",
                "-DBUILD_DOCS_MAN=OFF",
                "-DBUILD_DOCS_HTML=OFF",
                "-DENABLE_SASL=OFF",
                "-DENABLE_MEMASLAP=OFF",
                "-DENABLE_OPENSSL_CRYPTO=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                # libmemcached.so 依赖同前缀的 libhashkit；memcached 扩展还会直接
                # 链接 libmemcachedutil，所以同槽的子库都要一起声明并复制。
                "artifacts": [
                    "lib/libmemcached.so",
                    "lib/libmemcachedutil.so",
                    "lib/libhashkit.so",
                    "lib/libmemcachedprotocol.so",
                ],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libmemcached.a"],
            },
        ),
        desc = "libmemcached 库（awesomized 分支），供 PHP memcached 扩展链接",
    )


TARGET = target
