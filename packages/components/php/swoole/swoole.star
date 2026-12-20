def target(ctx):
    self = ctx["self"]
    line = self["line"]

    needs = ["libcurl", "openssl"]
    if line in ("5.1", "6.0", "6.2", "6.3"):
        # 5.1 起支持外部 nghttp2；static fold 必须用树内 nghttp2，避免和 PHP
        # 已静态链接的 libcurl nghttp2 重复定义。
        needs = needs + ["nghttp2"]
    prepare = []
    # 4.8 / 5.1 默认 --enable-brotli=yes，configure 找到 libbrotli 就会链接
    # libbrotlienc/libbrotlidec；但库的加载依托 PHP 进程（brotli 扩展或静态链接），
    # swoole 本身不加载，recipe 也不声明 libbrotli。只在这两条版本线跳过运行时
    # 审计的未声明告警；6.x 的 auto 分支已在 prepare 里关闭。
    runtime_ignore = {}
    if line in ("4.8", "5.1"):
        reason = "swoole 默认探测并链接 brotli，由 PHP 进程加载 libbrotli（brotli 扩展或静态链接）"
        runtime_ignore = {
            "libbrotlienc.so.1": reason,
            "libbrotlidec.so.1": reason,
        }
    if line in ("6.0", "6.2", "6.3"):
        # 6.0 起用 --with-openssl-dir 启用 SSL；6.2 删掉了旧的 --enable-openssl。
        # 不传 --disable-brotli：它与 PHP ext/brotli 的 --enable-brotli 同名，static
        # 合并 configure 时会把 brotli 扩展一起关掉；改把 swoole 的 auto 分支关掉，
        # 这样只有同时选中 PHP brotli 扩展（--enable-brotli）时才让 swoole 也带 brotli。
        configure = [
            "--enable-swoole",
            "--with-openssl-dir={dep:openssl}",
            "--with-nghttp2-dir={dep:nghttp2}",
        ]
        prepare = [
            "grep -q 'elif false; then' config.m4 || sed -i 's/elif test \"\\$PHP_BROTLI\" = \"auto\"; then/elif false; then/' config.m4",
        ]
    elif line == "5.1":
        configure = ["--enable-openssl", "--with-nghttp2-dir={dep:nghttp2}"]
    else:
        configure = ["--enable-openssl"]
        if line == "4.8":
            # 4.8 无条件编译 bundled nghttp2；recipe 不打开 --enable-http2，
            # 把 bundled 源码也放进 http2 条件里，避免和 PHP 静态链入的 nghttp2 重复。
            prepare = [
                "grep -q 'phprt: bundle nghttp2 only with http2' config.m4 || perl -0pi -e 's!(    swoole_source_file=\"\\$swoole_source_file \\\\\\n(?:        thirdparty/nghttp2/nghttp2_[^\\n]+ \\\\\\n)*        thirdparty/nghttp2/nghttp2_hd_huffman_data\\.c\")!    # phprt: bundle nghttp2 only with http2\\n    if test \"\\$PHP_HTTP2\" = \"yes\"; then\\n$1\\n    fi!' config.m4",
            ]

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
        ignored["--enable-swoole-pgsql"] = "少用：需要 pgsql"
        ignored["--enable-swoole-sqlite"] = "少用：需要 sqlite3"
        ignored["--enable-swoole-coro-time"] = "少用：上游统计开关"
        ignored["--with-swoole-odbc"] = "少用：需要 ODBC"
        ignored["--with-swoole-oracle"] = "少用：需要 Oracle 客户端"
    if line in ("6.0", "6.2", "6.3"):
        ignored["--enable-iouring"] = "少用：依赖内核版本和 liburing"
        ignored["--enable-zstd"] = "缺依赖（未排期）：zstd"
        ignored["--enable-brotli"] = "少用：swoole 不单独引入 brotli；与 PHP brotli 扩展共用同名开关，默认 auto 已在 prepare 里关闭"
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
        modules = ["swoole"],
        modes = ["static", "shared"],
        needs = needs,
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        runtime_ignore = runtime_ignore,
        dep_configure = {"libcurl": ["--enable-swoole-curl"]},
        # 生产环境常用的异步 DNS；只在选中时引入 c-ares。
        features = {
            "cares": feature(
                needs = ["c-ares"],
                configure = ["--enable-cares"],
            ),
        },
        ignored = ignored,
        configure = configure,
        ini = "27-swoole.ini",
        desc = "Swoole 扩展",
    )


TARGET = target
