# Swoole 5.1 版本线：needs / configure / ignored 只针对 5.1。


def target(ctx):
    reason = "swoole 默认探测并链接 brotli，由 PHP 进程加载 libbrotli（brotli 扩展或静态链接）"

    return component(
        modules = ["swoole"],
        modes = ["static", "shared"],
        # 5.1 起支持外部 nghttp2；static fold 必须用树内 nghttp2，避免和 PHP
        # 已静态链接的 libcurl nghttp2 重复定义。
        needs = ["libcurl", "openssl", "nghttp2", component("curl")],
        tools = [tool("autoconf", min = "2.68")],
        # 5.1 默认 --enable-brotli=yes，configure 找到 libbrotli 就会链接；
        # 只跳过运行时审计的未声明告警。
        runtime_ignore = {
            "libbrotlienc.so.1": reason,
            "libbrotlidec.so.1": reason,
        },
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
            "--enable-brotli": "缺依赖（未排期）：brotli；上游默认尝试，找不到库时自动跳过",
            "--enable-swoole": "默认启用：上游 enable_swoole 默认 yes",
            "--with-jemalloc-dir": "少用：jemalloc 内存分配器，未排期",
            "--with-openssl-dir": "少用：这一线用 --enable-openssl 打开 SSL，不单独指定目录",
            "--enable-swoole-pgsql": "少用：需要 pgsql",
            "--enable-swoole-sqlite": "少用：需要 sqlite3",
            "--enable-swoole-coro-time": "少用：上游统计开关",
            "--with-swoole-odbc": "少用：需要 ODBC",
            "--with-swoole-oracle": "少用：需要 Oracle 客户端",
        },
        # 5.1 用 --enable-openssl 打开 SSL，并启用外部 nghttp2。
        configure = ["--enable-openssl", "--with-nghttp2-dir={dep:nghttp2}"],
        ini = "27-swoole.ini",
        desc = "Swoole 扩展",
    )


TARGET = target
