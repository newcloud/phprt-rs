def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libssh",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = ["openssl", "zlib"],
        build = cmake(
            build_dir = "{build}/libssh-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_PREFIX_PATH={dep:openssl};{dep:zlib}",
                "-DWITH_ZLIB=ON",
                "-DWITH_CRYPTO=OPENSSL",
                # 关掉所有会自动探测宿主库的可选项：GSSAPI（krb5）、PCAP、
                # libnacl（libsodium）和加密后端。curl 的 SCP/SFTP 用不到它们。
                "-DWITH_GSSAPI=OFF",
                "-DWITH_PCAP=OFF",
                "-DWITH_NACL=OFF",
                "-DWITH_GCRYPT=OFF",
                "-DWITH_MBEDTLS=OFF",
                "-DWITH_SERVER=OFF",
                "-DWITH_EXAMPLES=OFF",
                "-DWITH_BENCHMARKS=OFF",
                "-DWITH_INTERNAL_DOC=OFF",
                "-DUNIT_TESTING=OFF",
                "-DCLIENT_TESTING=OFF",
                "-DSERVER_TESTING=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libssh.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libssh.a"],
            },
        ),
        desc = "libssh 库，libcurl 的 SCP/SFTP 后端（不是 libssh2）",
    )


TARGET = target
