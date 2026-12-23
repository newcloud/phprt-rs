# Swoole 6.3 版本线：configure / prepare / ignored 只针对 6.3。


def target(ctx):
    return component(
        modules = ["swoole"],
        modes = ["static", "shared"],
        needs = ["libcurl", "openssl", component("curl")],
        tools = [tool("autoconf", min = "2.68")],
        # 6.2 起删掉了旧的 --enable-openssl。不传 --disable-brotli：它与 PHP
        # ext/brotli 的 --enable-brotli 同名，static 合并 configure 时会把 brotli
        # 扩展一起关掉；改把 swoole 的 auto 分支关掉，这样只有同时选中 PHP brotli
        # 扩展（--enable-brotli）时才让 swoole 也带 brotli。
        prepare = [
            "grep -q 'elif false; then' config.m4 || sed -i 's/elif test \"\\$PHP_BROTLI\" = \"auto\"; then/elif false; then/' config.m4",
            # phpize 生成的 php-config --version 输出数字 PHP_VERSION_ID（如 80513），
            # 而 config.m4 按点分版本计算 SW_PHP_VERSION_ID；同时兼容两种输入，
            # 让 shared 模式的 pgsql 也找到 thirdparty/php85/pdo_pgsql。
            "grep -q 'phprt: phpize version id' config.m4 || perl -0pi -e 's~(^    SW_PHP_VERSION_ID=.*\\n)~$1    # phprt: phpize version id\\n    case \"\\$SW_PHP_VERSION\" in *.*) ;; *) SW_PHP_VERSION_ID=\\$(( (SW_PHP_VERSION / 10000) * 10 + (SW_PHP_VERSION / 100 % 100) ));; esac\\n~m' config.m4",
            # static fold 时 PHP 自带的 pdo_sqlite 和 swoole 捆绑副本都会进同一个
            # 可执行文件，这两个全局符号同名会重复定义；给 swoole 副本改名。
            "grep -q '_swoole_pdo_sqlite_error' thirdparty/pdo_sqlite/php_pdo_sqlite_int.h || sed -i 's/_pdo_sqlite_error/_swoole_pdo_sqlite_error/g; s/pdo_sqlite_scanner/swoole_pdo_sqlite_scanner/g' thirdparty/pdo_sqlite/php_pdo_sqlite_int.h thirdparty/pdo_sqlite/sqlite_driver.c thirdparty/pdo_sqlite/sqlite_statement.c thirdparty/pdo_sqlite/sqlite_sql_parser.c",
        ],
        dep_configure = {"libcurl": ["--enable-swoole-curl"]},
        # 生产环境常用的异步 DNS；只在选中时引入 c-ares。
        features = {
            "cares": feature(
                needs = ["c-ares"],
                configure = ["--enable-cares"],
                desc = "异步 DNS 解析（c-ares）",
            ),
            "nghttp2": feature(
                needs = ["nghttp2"],
                configure = ["--with-nghttp2-dir={dep:nghttp2}"],
                desc = "HTTP/2 支持（使用外部 nghttp2；未选中时用随包源码）",
            ),
            "sockets": feature(
                needs = [component("sockets")],
                configure = ["--enable-sockets"],
                desc = "集成 PHP sockets 扩展的协程 hook",
            ),
            "mysqlnd": feature(
                configure = ["--enable-mysqlnd"],
                desc = "声明 mysqlnd 模块依赖（PHP 需加载 mysqlnd）",
            ),
            "sqlite": feature(
                needs = ["sqlite", component("pdo")],
                configure = ["--enable-swoole-sqlite"],
                desc = "协程 PDO SQLite",
            ),
            "pgsql": feature(
                needs = ["libpq", component("pdo")],
                configure = ["--enable-swoole-pgsql={dep:libpq}"],
                desc = "协程 PDO PostgreSQL",
            ),
            "ssh2": feature(
                needs = ["libssh2"],
                configure = ["--with-swoole-ssh2={dep:libssh2}"],
                desc = "协程 SSH2（与 PHP ssh2 扩展冲突，不能同时加载）",
            ),
            "ftp": feature(
                configure = ["--enable-swoole-ftp"],
                desc = "协程 FTP（与 PHP ftp 扩展冲突，不能同时加载）",
            ),
            "brotli": feature(
                needs = ["libbrotli"],
                configure = ["--enable-brotli"],
                desc = "HTTP 压缩（brotli）",
            ),
            "zstd": feature(
                needs = ["libzstd"],
                configure = ["--enable-zstd"],
                desc = "HTTP 压缩（zstd）",
            ),
            "iouring": feature(
                needs = ["liburing"],
                configure = ["--enable-iouring"],
                requires = {"platform": 'cfg(target_os = "linux")'},
                desc = "Linux io_uring 事件循环",
            ),
            "uring-socket": feature(
                needs = ["liburing"],
                configure = ["--enable-iouring", "--enable-uring-socket"],
                requires = {"platform": 'cfg(target_os = "linux")'},
                desc = "Linux io_uring socket（自动启用 iouring）",
            ),
            "thread": feature(
                configure = ["--enable-swoole-thread"],
                requires = {"thread_safety": "zts"},
                desc = "线程模式（需要 ZTS PHP）",
            ),
            "coro-time": feature(
                configure = ["--enable-swoole-coro-time"],
                desc = "统计协程执行耗时（有额外开销）",
            ),
        },
        ignored = {
            "--enable-asan": "调试用途：只用于测试",
            "--enable-debug": "调试用途：不用于发布构建",
            "--enable-debug-log": "调试用途：日志开销大",
            "--enable-swoole-coverage": "调试用途：代码覆盖率",
            "--enable-swoole-dev": "调试用途：开发者模式，不用于发布",
            "--enable-thread-context": "调试用途：替代汇编协程上下文，配合线程模式使用",
            "--enable-trace-log": "调试用途：日志开销大",
            "--with-brotli-dir": "少用：--enable-brotli 走 libbrotli 的 pkg-config 就够，不单独指定目录",
            "--with-liburing-dir": "少用：--enable-iouring 走 liburing 的 pkg-config 就够，不单独指定目录",
            "--with-swoole-odbc": "缺依赖（未排期）：unixODBC",
            "--with-swoole-oracle": "少用：需要 Oracle 客户端",
            "--with-swoole-firebird": "缺依赖（未排期）：Firebird 客户端",
        },
        configure = [
            "--enable-swoole",
            "--with-openssl-dir={dep:openssl}",
        ],
        ini = "27-swoole.ini",
        desc = "Swoole 扩展",
    )


TARGET = target
