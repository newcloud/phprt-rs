# Swoole 6.2 版本线：configure / prepare / ignored 只针对 6.2。


def target(ctx):
    return component(
        modules = ["swoole"],
        modes = ["static", "shared"],
        needs = ["libcurl", "openssl", "nghttp2", component("curl")],
        tools = [tool("autoconf", min = "2.68")],
        # 6.2 删掉了旧的 --enable-openssl。不传 --disable-brotli：它与 PHP
        # ext/brotli 的 --enable-brotli 同名，static 合并 configure 时会把 brotli
        # 扩展一起关掉；改把 swoole 的 auto 分支关掉，这样只有同时选中 PHP brotli
        # 扩展（--enable-brotli）时才让 swoole 也带 brotli。
        prepare = [
            "grep -q 'elif false; then' config.m4 || sed -i 's/elif test \"\\$PHP_BROTLI\" = \"auto\"; then/elif false; then/' config.m4",
        ],
        dep_configure = {"libcurl": ["--enable-swoole-curl"]},
        # 生产环境常用的异步 DNS；只在选中时引入 c-ares。
        features = {
            "cares": feature(
                needs = ["c-ares"],
                configure = ["--enable-cares"],
            ),
        },
        ignored = {
            "--enable-asan": "调试用途：只用于测试",
            "--enable-debug": "调试用途：不用于发布构建",
            "--enable-debug-log": "调试用途：日志开销大",
            "--enable-mysqlnd": "少用：需要 PHP mysqlnd 扩展，当前不构建",
            "--enable-sockets": "少用：需要 PHP sockets 扩展",
            "--enable-swoole-coverage": "调试用途：代码覆盖率",
            "--enable-swoole-dev": "调试用途：开发者模式，不用于发布",
            "--enable-thread-context": "调试用途：配合线程模式",
            "--enable-trace-log": "调试用途：日志开销大",
            "--with-brotli-dir": "缺依赖（未排期）：brotli",
            "--enable-iouring": "少用：依赖内核版本和 liburing",
            "--enable-zstd": "缺依赖（未排期）：zstd",
            "--enable-brotli": "少用：swoole 不单独引入 brotli；与 PHP brotli 扩展共用同名开关，默认 auto 已在 prepare 里关闭",
            "--enable-swoole-pgsql": "少用：需要 pgsql",
            "--enable-swoole-sqlite": "少用：需要 sqlite3",
            "--enable-swoole-coro-time": "少用：上游统计开关",
            "--enable-swoole-thread": "少用：线程模式，暂未验证",
            "--with-swoole-odbc": "少用：需要 ODBC",
            "--with-swoole-oracle": "少用：需要 Oracle 客户端",
            "--with-liburing-dir": "少用：随 iouring 一起不暴露",
            "--enable-uring-socket": "少用：随 iouring 一起不暴露",
            "--enable-swoole-ftp": "少用：需要 FTP 客户端支持",
            "--with-swoole-firebird": "少用：需要 firebird",
            "--with-swoole-ssh2": "少用：需要 libssh2",
            "--enable-swoole-stdext": "调试用途：上游内部开关",
        },
        configure = [
            "--enable-swoole",
            "--with-openssl-dir={dep:openssl}",
            "--with-nghttp2-dir={dep:nghttp2}",
        ],
        ini = "27-swoole.ini",
        desc = "Swoole 扩展",
    )


TARGET = target
