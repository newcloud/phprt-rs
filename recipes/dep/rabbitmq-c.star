def target(ctx):
    self = ctx["self"]

    return dep(
        name = "rabbitmq-c",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = ["openssl"],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBUILD_EXAMPLES=OFF",
                "-DBUILD_TESTS=OFF",
                "-DBUILD_TOOLS=OFF",
                "-DBUILD_DOCS=OFF",
                "-DENABLE_SSL_SUPPORT=ON",
                "-DOPENSSL_ROOT_DIR={dep:openssl}",
            ],
            separate_builds = True,
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/librabbitmq.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/librabbitmq.a"],
            },
        ),
        desc = "rabbitmq-c 库，供 PHP amqp 扩展链接",
    )


TARGET = target
