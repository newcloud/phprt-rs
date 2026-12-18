# 6.3.0 之前不支持 Windows；6.3.0 起上游提供原生 Windows 支持。
# 平台条件按线声明，6.3 及以后的版本线不要带 windows 限制。
LINES = {
    "4.8": {"platform": 'cfg(not(windows))', "product": ["7.4", "8.0", "8.1", "8.2"], "openssl": ["1.1.1"]},
    "5.1": {"platform": 'cfg(not(windows))', "product": ["8.0", "8.1", "8.2", "8.3"], "openssl": ["1.1.1", "3.0", "3.5"]},
    "6.0": {"platform": 'cfg(not(windows))', "product": ["8.1", "8.2", "8.3", "8.4"], "openssl": ["1.1.1", "3.0", "3.5"]},
    "6.2": {"platform": 'cfg(not(windows))', "product": ["8.4", "8.5"], "openssl": ["1.1.1", "3.0", "3.5", "4.0"]},
    "6.3": {"product": ["8.2", "8.3", "8.4", "8.5"], "openssl": ["1.1.1", "3.0", "3.5", "4.0"]},
}


def target(ctx):
    self = ctx["self"]
    builtin = ctx["is_bundled"]
    line = self["line"]

    needs = ["libcurl"]
    configure = []
    if "openssl" in LINES[line]:
        needs = ["libcurl", "openssl"]
        if line in ("6.0", "6.2", "6.3"):
            # 6.0 起用 --with-openssl-dir 启用 SSL；6.2 删掉了旧的 --enable-openssl。
            configure = [
                "--enable-swoole",
                "--with-openssl-dir={dep:openssl}",
                "--disable-brotli",
            ]
        else:
            configure = ["--enable-openssl"]

    # 上游选项里看过、但暂不暴露的开关。要开放时改成 features / dep_configure。
    # 各线的选项集合不同：这里只放五条线都有的项，其余按线追加，
    # 否则另一条线的 audit 会报「ignored 但上游没有这个选项」。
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
    }

    # 4.8 / 5.1 用 --enable-openssl 打开 SSL；6.0 起改成 --with-openssl-dir。
    if line in ("4.8", "5.1"):
        ignored["--enable-brotli"] = "缺依赖（未排期）：brotli；上游默认尝试，找不到库时自动跳过"
        ignored["--enable-swoole"] = "默认启用：上游 enable_swoole 默认 yes"
        ignored["--with-jemalloc-dir"] = "少用：jemalloc 内存分配器，未排期"
        ignored["--with-openssl-dir"] = "少用：这一线用 --enable-openssl 打开 SSL，不单独指定目录"
    if line == "4.8":
        ignored["--enable-http2"] = "少用：需要 nghttp2，未排期"
        ignored["--enable-swoole-json"] = "少用：启用自带的 JSON 解码"
    if line == "5.1":
        ignored["--with-nghttp2-dir"] = "少用：nghttp2 由 libcurl 提供，swoole 不需要单独指定"
        ignored["--enable-swoole-pgsql"] = "少用：需要 pgsql"
        ignored["--enable-swoole-sqlite"] = "少用：需要 sqlite3"
        ignored["--enable-swoole-coro-time"] = "少用：上游统计开关"
        ignored["--with-swoole-odbc"] = "少用：需要 ODBC"
        ignored["--with-swoole-oracle"] = "少用：需要 Oracle 客户端"
    if line in ("6.0", "6.2", "6.3"):
        ignored["--enable-iouring"] = "少用：依赖内核版本和 liburing"
        ignored["--enable-zstd"] = "缺依赖（未排期）：zstd"
        ignored["--with-nghttp2-dir"] = "少用：nghttp2 由 libcurl 提供，swoole 不需要单独指定"
        ignored["--enable-swoole-pgsql"] = "少用：需要 pgsql"
        ignored["--enable-swoole-sqlite"] = "少用：需要 sqlite3"
        ignored["--enable-swoole-coro-time"] = "少用：上游统计开关"
        ignored["--enable-swoole-thread"] = "少用：线程模式，暂未验证"
        ignored["--with-swoole-odbc"] = "少用：需要 ODBC"
        ignored["--with-swoole-oracle"] = "少用：需要 Oracle 客户端"
    if line == "6.0":
        ignored["--enable-openssl"] = "旧开关：6.0 用 --with-openssl-dir 就够了，6.2 已删除"
    if line in ("6.2", "6.3"):
        ignored["--with-liburing-dir"] = "少用：随 iouring 一起不暴露"
        ignored["--enable-uring-socket"] = "少用：随 iouring 一起不暴露"
        ignored["--enable-swoole-ftp"] = "少用：需要 FTP 客户端支持"
        ignored["--with-swoole-firebird"] = "少用：需要 firebird"
        ignored["--with-swoole-ssh2"] = "少用：需要 libssh2"
    if line == "6.2":
        ignored["--enable-swoole-stdext"] = "调试用途：上游内部开关"

    return component(
        product = "php",
        name = "swoole",
        modules = ["swoole"],
        modes = ["shared"],
        needs = needs,
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"libcurl": ["--enable-swoole-curl"]},
        # 生产环境常用的异步 DNS；只在选中时引入 c-ares。
        features = {
            "cares": feature(
                needs = ["c-ares"],
                configure = ["--enable-cares"],
            ),
        },
        ignored = ignored,
        version = ctx["product_version"] if builtin else self["version"],
        url = "" if builtin else self["url"],
        sha256 = "" if builtin else self["sha256"],
        configure = configure,
        ini = "27-swoole.ini",
        desc = "Swoole 扩展，契约只支持动态编译",
    )


TARGET = target
