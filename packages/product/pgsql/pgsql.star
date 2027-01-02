# PostgreSQL 服务端产品，18 / 19 共用产品入口。
#
# 第一阶段先做最小闭环：OpenSSL + zlib，关闭需要额外依赖的构建能力。
# 后续再按 FEATURES.md 逐个打开 ICU / LZ4 / Zstd / libxml2 / libxslt / libedit 等。

def target(ctx):
    return product(
        needs = [
            "openssl",
            "zlib",
            "icu",
            "lz4",
            "zstd",
            "libxml2",
            "libxslt",
            "editline",
            "libuuid",
        ],
        features = {
            # 宿主 LLVM：默认关闭；不开时 product-local 自包含不受影响。
            # 开启后 llvmjit.so 动态依赖宿主 libLLVM，目标机需要匹配的 LLVM 运行时。
            "llvm": feature(
                configure = [
                    "--with-llvm",
                    # PG 只把 pkg-config 找到的 ICU / libxml2 / LZ4 / Zstd 写进
                    # Makefile 的 CPPFLAGS；其余依赖的头文件平时靠 phprt 的 ccwrap
                    # 注入。LLVM 的 .bc 规则直接调用 CLANG，不经过 ccwrap，所以这里
                    # 显式给出依赖头文件目录，gcc 和 clang 工具链都能生成 bitcode。
                    "--with-includes=" +
                    " ".join([
                        "{dep:openssl}/include",
                        "{dep:zlib}/include",
                        "{dep:icu}/include",
                        "{dep:lz4}/include",
                        "{dep:zstd}/include",
                        "{dep:libxml2}/include",
                        "{dep:libxml2}/include/libxml2",
                        "{dep:libxslt}/include",
                        "{dep:editline}/include",
                        "{dep:libuuid}/include",
                        "{dep:ncurses}/include",
                        "{dep:ncurses}/include/ncurses",
                    ]),
                ],
                tools = [tool("llvm-config", min = "14")],
                requires = {"commands": ["clang"]},
                verify = [
                    "test -f {tree}/lib/llvmjit.so && test -f {tree}/lib/llvmjit_types.bc",
                ],
                desc = "LLVM JIT（使用宿主 llvm-config >= 14、clang 和 LLVM 运行时）",
            ),
            # PG 18/19 的 --with-liburing：启用 io_uring 异步 I/O，默认关闭。
            # 需要 managed liburing（2.15），并限制在 Linux。
            "liburing": feature(
                needs = ["liburing"],
                configure = ["--with-liburing"],
                requires = {"platform": 'cfg(target_os = "linux")'},
                verify = ["{tree}/bin/pg_config --configure | grep -q -- --with-liburing"],
                desc = "io_uring 异步 I/O（PG 18+，依赖 liburing）",
            ),
            # PG 18/19 的 --with-libcurl：libpq OAuth 2.0 客户端流程，默认关闭。
            # 使用 managed libcurl（8.24，平台默认开启 ssl/nghttp2/zlib/libidn2）。
            "libcurl": feature(
                needs = ["libcurl"],
                configure = ["--with-libcurl"],
                verify = ["{tree}/bin/pg_config --configure | grep -q -- --with-libcurl"],
                desc = "libpq OAuth 2.0 客户端流程（PG 18+，依赖 libcurl）",
            ),
            # 以下三项系统集成能力默认关闭。
            "libnuma": feature(
                needs = ["libnuma"],
                configure = ["--with-libnuma"],
                verify = ["grep -q '#define USE_LIBNUMA 1' {tree}/include/server/pg_config.h"],
                desc = "NUMA 支持（使用 managed libnuma）",
            ),
            "selinux": feature(
                configure = ["--with-selinux"],
                tools = [tool("pkg-config", min = "0.29", feature_checks = ["libselinux"])],
                verify = [
                    "{tree}/bin/pg_config --configure | grep -q -- --with-selinux && test -f {tree}/lib/sepgsql.so && test -f {tree}/share/contrib/sepgsql.sql",
                ],
                desc = "SELinux / sepgsql 集成（需要宿主 libselinux-devel）",
            ),
            "systemd": feature(
                configure = ["--with-systemd"],
                tools = [tool("pkg-config", min = "0.29", feature_checks = ["libsystemd"])],
                verify = [
                    "{tree}/bin/pg_config --configure | grep -q -- --with-systemd && grep -q '#define USE_SYSTEMD 1' {tree}/include/server/pg_config.h",
                ],
                desc = "systemd sd_notify 支持（需要宿主 systemd-devel / libsystemd）",
            ),
            # PG 18/19 的 --with-perl：构建 PL/Perl / PL/PerlU，默认关闭。
            # 使用宿主 Perl（shared libperl、Perl 头文件、ExtUtils::Embed）。
            "plperl": feature(
                configure = ["--with-perl"],
                verify = [
                    "{tree}/bin/pg_config --configure | grep -q -- --with-perl && test -f {tree}/lib/plperl.so && test -f {tree}/share/extension/plperl.control",
                ],
                desc = "PL/Perl / PL/PerlU（PG 18/19，使用宿主 Perl）",
            ),
        },
        build = autoconf(
            configure = [
                "--prefix={tree}",
                "--disable-rpath",
                "--disable-nls",
                "--with-ssl=openssl",
                "--with-icu",
                "--with-lz4",
                "--with-zstd",
                "--with-libxml",
                "--with-libxslt",
                "--with-libedit-preferred",
                "--with-uuid=e2fs",
            ],
            make = [
                "make world-bin",
                "make install-world-bin",
            ],
        ),
        artifacts = ["bin/postgres"],
        profile = PROFILE,
        desc = "PostgreSQL " + ctx["product_series"] + " 服务端和客户端",
    )


TARGET = target
