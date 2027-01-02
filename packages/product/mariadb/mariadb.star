# MariaDB 11.4 / 12.3 服务端和客户端核心产品。
#
# 依赖全部由 phprt 以 managed 提供：
#   - fmt：WITH_LIBFMT=system + LIBFMT_INCLUDE_DIR（MariaDB 只以 header-only 包含
#     fmt/args.h，不链接 libfmt）；
#   - pcre2：WITH_PCRE=system，pkg-config 提供 libpcre2-8，并显式给 12.3 的
#     pcre2.h 查找路径；
#   - zlib：WITH_ZLIB=system，指向 zlib-ng-compat；同时让 libmariadb 用同一份
#     外部 zlib（WITH_EXTERNAL_ZLIB=ON）；
#   - libaio / liburing：通过 FindLIBAIO / FindURING 的缓存变量指到 managed 前缀；
#   - libxcrypt：显式给 crypt.h include 和 LIBCRYPT 链接路径；
#   - libedit / ncurses：WITH_READLINE=OFF 时 MariaDB 会先找系统 readline，再把
#     READLINE_* 指到不存在的占位路径强制失败，最后命中 managed libedit；
#   - openssl：WITH_SSL=<managed 前缀>。
#
# 核心阶段关闭重依赖插件和不需要的认证/压缩 provider，避免宿主开发包或外部
# ExternalProject 进入构建。features 留到核心产品通过后逐个添加。

TOOLCHAIN = toolchain(
    gcc = [toolchain_range(min = "11")],
    gxx = [toolchain_range(min = "11")],
)


def target(ctx):
    series = ctx["product_series"]

    needs = [
        need(
            "fmt",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DWITH_LIBFMT=system",
                    "-DLIBFMT_INCLUDE_DIR={dep:fmt}/include",
                ],
            },
        ),
        need(
            "openssl",
            sources = ["managed"],
            configure = {
                "managed": ["-DWITH_SSL={dep:openssl}"],
            },
        ),
        need(
            "pcre2",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DWITH_PCRE=system",
                    "-DPCRE2_INCLUDE_DIR={dep:pcre2}/include",
                    "-DPCRE_INCLUDE_DIRS={dep:pcre2}/include",
                ],
            },
        ),
        need(
            "zlib",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DWITH_ZLIB=system",
                    "-DZLIB_ROOT={dep:zlib}",
                    "-DZLIB_INCLUDE_DIR={dep:zlib}/include",
                    "-DZLIB_LIBRARY={dep:zlib}/lib/libz.so",
                ],
            },
        ),
        need(
            "libaio",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DLIBAIO_INCLUDE_DIRS={dep:libaio}/include",
                    "-DLIBAIO_LIBRARIES={dep:libaio}/lib/libaio.so",
                ],
            },
        ),
        need(
            "liburing",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DURING_INCLUDE_DIRS={dep:liburing}/include",
                    "-DURING_LIBRARIES={dep:liburing}/lib/liburing.so",
                ],
            },
        ),
        need(
            "libxcrypt",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DLIBCRYPT={dep:libxcrypt}/lib/libcrypt.so",
                ],
            },
        ),
        need(
            "ncurses",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DCURSES_INCLUDE_PATH={dep:ncurses}/include/ncurses",
                    "-DCURSES_CURSES_LIBRARY={dep:ncurses}/lib/libncurses.so",
                    "-DCURSES_NCURSES_LIBRARY={dep:ncurses}/lib/libncurses.so",
                    "-DCURSES_LIBRARY={dep:ncurses}/lib/libncurses.so",
                ],
            },
        ),
        need(
            "editline",
            sources = ["managed"],
            configure = {
                "managed": [
                    "-DWITH_READLINE=OFF",
                    "-DREADLINE_INCLUDE_DIR=/nonexistent/readline-disabled",
                    "-DREADLINE_LIBRARY=/nonexistent/readline-disabled",
                    "-DLIBEDIT_INCLUDE_DIR={dep:editline}/include/editline",
                    "-DLIBEDIT_LIBRARY={dep:editline}/lib/libedit.so",
                ],
            },
        ),
    ]

    # MariaDB 的 include/providers/ 用同名头文件（lz4.h、bzlib.h、lzma.h、snappy-c.h）
    # 把服务端调用转到 provider 插件；phprt 编译器 wrapper 把依赖的 -I 放在命令行
    # 最前面，会用 managed 依赖里的真实头文件覆盖它们。用 -iquote 让带引号的
    # include 优先命中 providers 目录（不影响 provider 插件用尖括号包含真实头文件）。
    includes = "-iquote{build}/include/providers -I{dep:fmt}/include -I{dep:openssl}/include -I{dep:pcre2}/include -I{dep:zlib}/include -I{dep:libaio}/include -I{dep:liburing}/include -I{dep:libxcrypt}/include -I{dep:editline}/include -I{dep:editline}/include/editline -I{dep:ncurses}/include -I{dep:ncurses}/include/ncurses"
    libs = "-L{dep:openssl}/lib -L{dep:pcre2}/lib -L{dep:zlib}/lib -L{dep:libaio}/lib -L{dep:liburing}/lib -L{dep:libxcrypt}/lib -L{dep:editline}/lib -L{dep:ncurses}/lib"
    rpaths = "-Wl,-rpath,{dep:openssl}/lib -Wl,-rpath,{dep:pcre2}/lib -Wl,-rpath,{dep:zlib}/lib -Wl,-rpath,{dep:libaio}/lib -Wl,-rpath,{dep:liburing}/lib -Wl,-rpath,{dep:libxcrypt}/lib -Wl,-rpath,{dep:editline}/lib -Wl,-rpath,{dep:ncurses}/lib"

    # 未在 mysql_release / 默认插件逻辑里显式关闭、但会引入大体积源码或宿主依赖
    # 的引擎/插件全部显式关掉。12.3 额外有的 videx 单独处理。
    plugins_off = [
        "-DPLUGIN_COLUMNSTORE=NO",
        "-DPLUGIN_OQGRAPH=NO",
        "-DPLUGIN_SPHINX=NO",
        "-DPLUGIN_DUCKDB=NO",
        "-DPLUGIN_S3=NO",
        "-DPLUGIN_AUTH_PAM=NO",
        "-DPLUGIN_AUTH_PAM_V1=NO",
        "-DPLUGIN_AUTH_GSSAPI=NO",
        "-DPLUGIN_CRACKLIB_PASSWORD_CHECK=NO",
        "-DPLUGIN_AWS_KEY_MANAGEMENT=NO",
        "-DPLUGIN_HASHICORP_KEY_MANAGEMENT=NO",
        "-DPLUGIN_PROVIDER_LZO=NO",
        "-DPLUGIN_FEDERATED=NO",
        "-DPLUGIN_EXAMPLE=NO",
        "-DPLUGIN_TEST_SQL_DISCOVERY=NO",
        "-DPLUGIN_DIALOG_EXAMPLES=NO",
        "-DPLUGIN_AUTH_TEST_PLUGIN=NO",
        "-DPLUGIN_QA_AUTH_INTERFACE=NO",
        "-DPLUGIN_QA_AUTH_SERVER=NO",
        "-DPLUGIN_QA_AUTH_CLIENT=NO",
        "-DPLUGIN_AUTH_0X0100=NO",
        "-DPLUGIN_DAEMON_EXAMPLE=NO",
        "-DPLUGIN_EXAMPLE_KEY_MANAGEMENT=NO",
        "-DPLUGIN_DEBUG_KEY_MANAGEMENT=NO",
        "-DPLUGIN_FUNC_TEST=NO",
        "-DPLUGIN_FTEXAMPLE=NO",
        "-DPLUGIN_TYPE_TEST=NO",
        "-DPLUGIN_TEST_VERSIONING=NO",
        "-DPLUGIN_TEST_SQL_SERVICE=NO",
        "-DAUTH_GSSAPI_PLUGIN_TYPE=OFF",
        "-DCLIENT_PLUGIN_AUTH_GSSAPI_CLIENT=OFF",
        "-DCLIENT_PLUGIN_CLIENT_ED25519=OFF",
    ]
    if series == "12.3":
        plugins_off.append("-DPLUGIN_VIDEX=NO")
        plugins_off.append("-DWITH_SBOM=OFF")

    return product(
        toolchain = TOOLCHAIN,
        needs = needs,
        build = cmake(
            configure = [
                "-DBUILD_CONFIG=mysql_release",
                "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
                "-DCMAKE_POLICY_VERSION_MINIMUM=3.5",
                "-DINSTALL_LAYOUT=STANDALONE",
                "-DINSTALL_MYSQLTESTDIR=",
                "-DINSTALL_SQLBENCHDIR=",
                "-DFEATURE_SET=community",
                "-DENABLE_DTRACE=OFF",
                "-DWITH_UNIT_TESTS=OFF",
                "-DWITH_WSREP=OFF",
                "-DWITH_EMBEDDED_SERVER=OFF",
                "-DWITH_NUMA=OFF",
                "-DWITH_SAFEMALLOC=OFF",
                "-DWITH_EXTERNAL_ZLIB=ON",
                # 防止未管理的库通过 find_package 被宿主满足。
                "-DCMAKE_DISABLE_FIND_PACKAGE_CURL=ON",
                "-DCMAKE_DISABLE_FIND_PACKAGE_Boost=ON",
                "-DCMAKE_DISABLE_FIND_PACKAGE_Judy=ON",
                "-DCMAKE_DISABLE_FIND_PACKAGE_GSSAPI=ON",
                "-DCMAKE_DISABLE_FIND_PACKAGE_LZO=ON",
                "-DCMAKE_C_FLAGS=" + includes,
                "-DCMAKE_CXX_FLAGS=" + includes,
                "-DCMAKE_EXE_LINKER_FLAGS=" + libs + " " + rpaths,
                "-DCMAKE_SHARED_LINKER_FLAGS=" + libs + " " + rpaths,
                "-DCMAKE_MODULE_LINKER_FLAGS=" + libs + " " + rpaths,
            ] + plugins_off,
        ),
        artifacts = ["bin/mariadbd", "bin/mariadb"],
        features = {
            "systemd": feature(
                configure = ["-DWITH_SYSTEMD=yes"],
                disable = ["-DWITH_SYSTEMD=no"],
                # MariaDB 的 cmake/systemd.cmake 要 pkg-config 模块 libsystemd
                # （不是 GreatSQL 用的 systemd.pc），同时检查 systemd/sd-daemon.h。
                tools = [tool("pkg-config", min = "0.29", feature_checks = ["libsystemd"])],
                artifacts = [
                    "bin/mariadb-service-convert",
                    "support-files/systemd/mariadb.service",
                    "support-files/systemd/mariadb@.service",
                    "support-files/systemd/mariadb@.socket",
                    "support-files/systemd/mariadb-extra@.socket",
                    "support-files/systemd/mysql.service",
                    "support-files/systemd/mysqld.service",
                ],
                desc = "systemd unit 文件与 sd_notify 支持（需要宿主 pkg-config 模块 libsystemd）",
            ),
            "jemalloc": feature(
                # MariaDB 的 WITH_JEMALLOC 是死代码（不链接 jemalloc），这里只把
                # managed jemalloc 5.4 运行时库加入安装树 lib/phprt/，由启动环境
                # LD_PRELOAD 加载；mariadbd 本身不链接 jemalloc。
                needs = ["jemalloc"],
                desc = "安装树内提供 jemalloc 5.4 运行时库（通过 LD_PRELOAD 启用，不链接进 mariadbd）",
            ),
            "mariabackup": feature(
                configure = ["-DWITH_MARIABACKUP=ON"],
                disable = ["-DWITH_MARIABACKUP=NO"],
                # 11.4/12.3 的 extra/mariabackup 不依赖 libarchive；使用系统
                # regcomp（glibc），不需要额外外部库。
                artifacts = ["bin/mariadb-backup", "bin/mbstream"],
                desc = "物理在线备份工具 mariadb-backup 和 mbstream",
            ),
            "client-zstd": feature(
                needs = ["zstd"],
                configure = [
                    "-DCLIENT_PLUGIN_ZSTD=DYNAMIC",
                    "-DZSTD_INCLUDE_DIRS={dep:zstd}/include",
                    "-DZSTD_LIBRARIES={dep:zstd}/lib/libzstd.so",
                ],
                disable = ["-DCLIENT_PLUGIN_ZSTD=OFF"],
                artifacts = ["lib/plugin/zstd.so"],
                desc = "libmariadb 客户端 zstd 压缩插件（需要 managed zstd）",
            ),
            "rocksdb": feature(
                needs = ["lz4", "bzip2", "snappy", "zstd"],
                configure = [
                    "-DPLUGIN_ROCKSDB=DYNAMIC",
                    "-DWITH_ROCKSDB_LZ4=ON",
                    "-DWITH_ROCKSDB_BZip2=ON",
                    "-DWITH_ROCKSDB_Snappy=ON",
                    "-DWITH_ROCKSDB_ZSTD=ON",
                    "-DLZ4_INCLUDE_DIRS={dep:lz4}/include",
                    "-DLZ4_LIBRARIES={dep:lz4}/lib/liblz4.so",
                    "-DBZIP2_INCLUDE_DIR={dep:bzip2}/include",
                    "-DBZIP2_LIBRARIES={dep:bzip2}/lib/libbz2.so",
                    "-DSNAPPY_INCLUDE_DIRS={dep:snappy}/include",
                    "-DSNAPPY_LIBRARIES={dep:snappy}/lib/libsnappy.so",
                    "-DZSTD_INCLUDE_DIRS={dep:zstd}/include",
                    "-DZSTD_LIBRARIES={dep:zstd}/lib/libzstd.so",
                ],
                disable = [
                    "-DPLUGIN_ROCKSDB=NO",
                    "-DWITH_ROCKSDB_LZ4=OFF",
                    "-DWITH_ROCKSDB_BZip2=OFF",
                    "-DWITH_ROCKSDB_Snappy=OFF",
                    "-DWITH_ROCKSDB_ZSTD=OFF",
                ],
                artifacts = ["lib/plugin/ha_rocksdb.so"],
                desc = "MyRocks/RocksDB 存储引擎（需要 managed lz4/bzip2/snappy/zstd）",
            ),
            "connect": feature(
                needs = ["libxml2"],
                configure = [
                    "-DPLUGIN_CONNECT=DYNAMIC",
                    "-DCMAKE_DISABLE_FIND_PACKAGE_LibXml2=OFF",
                    "-DCONNECT_WITH_LIBXML2=ON",
                    "-DCONNECT_WITH_ODBC=OFF",
                    "-DCONNECT_WITH_MONGO=OFF",
                    "-DCONNECT_WITH_JDBC=OFF",
                    "-DLIBXML2_INCLUDE_DIR={dep:libxml2}/include/libxml2",
                    "-DLIBXML2_LIBRARY={dep:libxml2}/lib/libxml2.so",
                ],
                disable = [
                    "-DPLUGIN_CONNECT=NO",
                    "-DCONNECT_WITH_LIBXML2=OFF",
                    "-DCONNECT_WITH_ODBC=OFF",
                    "-DCONNECT_WITH_MONGO=OFF",
                    "-DCONNECT_WITH_JDBC=OFF",
                ],
                artifacts = ["lib/plugin/ha_connect.so"],
                desc = "CONNECT 存储引擎（managed libxml2 XML 支持，ODBC/Mongo/JDBC 关闭）",
            ),
            "spider": feature(
                configure = ["-DPLUGIN_SPIDER=DYNAMIC"],
                disable = ["-DPLUGIN_SPIDER=NO"],
                artifacts = ["lib/plugin/ha_spider.so"],
                desc = "Spider 分片/联邦存储引擎（无额外外部依赖）",
            ),
            "mroonga": feature(
                configure = [
                    "-DPLUGIN_MROONGA=DYNAMIC",
                    "-DGRN_WITH_ZLIB=no",
                    "-DGRN_WITH_LZ4=no",
                    "-DGRN_WITH_MECAB=no",
                    "-DGRN_WITH_KYTEA=no",
                    "-DGRN_WITH_LIBSTEMMER=no",
                    "-DGRN_WITH_ZEROMQ=no",
                    "-DGRN_WITH_LIBEVENT=no",
                    "-DGRN_WITH_MESSAGE_PACK=no",
                    "-DGRN_WITH_MRUBY=OFF",
                ],
                disable = ["-DPLUGIN_MROONGA=NO"],
                artifacts = [
                    "lib/plugin/ha_mroonga.so",
                    "share/mroonga/install.sql",
                    "share/mroonga/uninstall.sql",
                ],
                desc = "Mroonga 全文检索存储引擎（内置 Groonga，关闭宿主可选库探测）",
            ),
            "provider-lz4": feature(
                needs = ["lz4"],
                configure = [
                    "-DPLUGIN_PROVIDER_LZ4=DYNAMIC",
                    "-DLZ4_INCLUDE_DIRS={dep:lz4}/include",
                    "-DLZ4_LIBRARIES={dep:lz4}/lib/liblz4.so",
                ],
                disable = [
                    "-DPLUGIN_PROVIDER_LZ4=NO",
                ],
                artifacts = ["lib/plugin/provider_lz4.so"],
                desc = "InnoDB 页压缩 LZ4 provider（需要 managed lz4）",
            ),
            "provider-bzip2": feature(
                needs = ["bzip2"],
                configure = [
                    "-DPLUGIN_PROVIDER_BZIP2=DYNAMIC",
                    "-DBZIP2_INCLUDE_DIR={dep:bzip2}/include",
                    "-DBZIP2_LIBRARIES={dep:bzip2}/lib/libbz2.so",
                ],
                disable = [
                    "-DPLUGIN_PROVIDER_BZIP2=NO",
                ],
                artifacts = ["lib/plugin/provider_bzip2.so"],
                desc = "InnoDB 页压缩 BZip2 provider（需要 managed bzip2）",
            ),
            "provider-lzma": feature(
                needs = ["xz"],
                configure = [
                    "-DCMAKE_DISABLE_FIND_PACKAGE_LibLZMA=OFF",
                    "-DPLUGIN_PROVIDER_LZMA=DYNAMIC",
                    "-DLIBLZMA_INCLUDE_DIR={dep:xz}/include",
                    "-DLIBLZMA_LIBRARY={dep:xz}/lib/liblzma.so",
                ],
                disable = [
                    "-DCMAKE_DISABLE_FIND_PACKAGE_LibLZMA=ON",
                    "-DPLUGIN_PROVIDER_LZMA=NO",
                ],
                artifacts = ["lib/plugin/provider_lzma.so"],
                desc = "InnoDB 页压缩 LZMA provider（需要 managed xz/liblzma）",
            ),
            "provider-snappy": feature(
                needs = ["snappy"],
                configure = [
                    "-DPLUGIN_PROVIDER_SNAPPY=DYNAMIC",
                    "-DSNAPPY_INCLUDE_DIRS={dep:snappy}/include",
                    "-DSNAPPY_LIBRARIES={dep:snappy}/lib/libsnappy.so",
                ],
                disable = [
                    "-DPLUGIN_PROVIDER_SNAPPY=NO",
                ],
                artifacts = ["lib/plugin/provider_snappy.so"],
                desc = "InnoDB 页压缩 Snappy provider（需要 managed snappy）",
            ),
        },
        profile = PROFILE,
        desc = "MariaDB " + series + " 服务端和客户端核心产品",
    )


TARGET = target
