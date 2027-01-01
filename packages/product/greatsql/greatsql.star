# GreatSQL 8.4：MySQL 8.4 LTS 分支，上游用 CMake 构建。
#
# 源码包自带 boost 1.84 头文件和 zlib / zstd / lz4 / icu / protobuf /
# rapidjson / editline / libfido2 / tirpc 源码，这里全部用 bundled，只把 OpenSSL、
# libaio 和 ncurses 交给 phprt 的 dep：
#   - OpenSSL 用 WITH_SSL 指定 dep 前缀；
#   - libaio 的 include / lib 通过 CFLAGS、链接器 flags 传给 CMake，
#     BUILD_CONFIG=mysql_release 和 InnoDB 的 native AIO 检查都要能找到它。
#
# 认证相关的能力（LDAP / Kerberos / WebAuthn / PAM）和 NUMA 都关掉，避免
# 要求宿主装 openldap、krb5、libudev、numactl 开发包。systemd 是默认关闭的
# 产品 feature，启用时用宿主 pkg-config 的 systemd 模块（systemd-devel）。

TOOLCHAIN = toolchain(
    gcc = [toolchain_range(min = "11")],
    gxx = [toolchain_range(min = "11")],
)

def target(ctx):
    # GreatSQL 的 CMake 自己有 WITH_LTO：开启时追加 -flto / -flto=<nproc> 并切到
    # gcc-ar/gcc-ranlib。recipe 按 Product LTO 动态传上游开关，phprt 不再重复注入
    # 统一 LTO 参数；关闭时显式传 OFF。Clang 下上游只加 -flto（不带
    # -ffat-lto-objects），.a 里是纯 bitcode：Strip 检测到 bitcode 成员后跳过该归档。
    lto = "-DWITH_LTO=ON" if ctx["lto"] else "-DWITH_LTO=OFF"
    return product(
        toolchain = TOOLCHAIN,
        lto = "self",
        # InnoDB 的 ut::allocator 默认构造函数是 explicit；libstdc++ 15 的
        # _Hashtable_alloc 用 `_M_alloc{}` 做拷贝列表初始化，Clang 按标准拒绝
        # （chosen constructor is explicit in copy-initialization），GCC 接受。
        # 只在 clang 构建时去掉这个 explicit，GCC 构建的源码不变。
        prepare = [
            'case "$CC" in *clang*) sed -i "s/^  explicit allocator(PSI_memory_key key = mem_key_std)/  allocator(PSI_memory_key key = mem_key_std)/" storage/innobase/include/ut0new.h ;; esac',
        ],
        # GreatSQL 的 CMake 在 WITH_SSL 指向自定义前缀时会复制
        # ${WITH_SSL_PATH}/bin/openssl 生成安装用的 bin/my_openssl；托管 OpenSSL
        # 默认 no-apps 没有这个命令，导致 install 引用 OPENSSL_EXECUTABLE-NOTFOUND。
        # 因此要求 managed OpenSSL 构建 apps feature（对应系统 OpenSSL 自带 CLI）。
        deps = {"openssl": ["apps"]},
        # 依赖来源能力写在消费边：sources 是能接受的来源，configure 是每种来源
        # 追加给 CMake 的参数。默认来源在 bundle 的 [dep_sources]，这里不写默认。
        needs = [
            need(
                "openssl",
                sources = ["managed", "system"],
                configure = {
                    "managed": ["-DWITH_SSL={dep:openssl}"],
                    "system": ["-DWITH_SSL=system"],
                },
            ),
            # libaio / ncurses 的参数编在 CMAKE_C_FLAGS / LINKER_FLAGS 里，
            # 继续按 managed-only 的裸声明处理。
            "libaio",
            "ncurses",
            need(
                "zlib",
                sources = ["bundled", "managed", "system"],
                # MySQL 的 cmake/zlib.cmake 只认 bundled / system；phprt 构建的
                # 依赖按 system 交给 FindZLIB，用 ZLIB_ROOT 指向 phprt 前缀。
                configure = {
                    "bundled": ["-DWITH_ZLIB=bundled"],
                    "managed": ["-DWITH_ZLIB=system", "-DZLIB_ROOT={dep:zlib}"],
                    "system": ["-DWITH_ZLIB=system"],
                },
            ),
            need(
                "zstd",
                sources = ["bundled", "managed", "system"],
                # cmake/zstd.cmake 同样只认 bundled / system；用 CMAKE_PREFIX_PATH
                # 让 FIND_PATH / FIND_LIBRARY 在 phprt 前缀里找 zstd.h / zstd。
                configure = {
                    "bundled": ["-DWITH_ZSTD=bundled"],
                    "managed": [
                        "-DWITH_ZSTD=system",
                        "-DCMAKE_PREFIX_PATH={dep:zstd}",
                    ],
                    "system": ["-DWITH_ZSTD=system"],
                },
            ),
            need(
                "icu",
                sources = ["bundled", "managed", "system"],
                configure = {
                    "bundled": ["-DWITH_ICU=bundled"],
                    "managed": ["-DWITH_ICU={dep:icu}"],
                    "system": ["-DWITH_ICU=system"],
                },
            ),
            need(
                "libcurl",
                sources = ["bundled", "managed", "system"],
                configure = {
                    "bundled": ["-DWITH_CURL=bundled"],
                    "managed": ["-DWITH_CURL={dep:libcurl}"],
                    "system": ["-DWITH_CURL=system"],
                },
            ),
            need(
                "lz4",
                sources = ["bundled", "managed", "system"],
                # cmake/lz4.cmake 只认 bundled / system；managed 用 system +
                # 缓存变量指到 phprt 前缀。不要用 CMAKE_PREFIX_PATH：zstd 的
                # managed 已经占用它，同名 -D 只保留最后一个。
                configure = {
                    "bundled": ["-DWITH_LZ4=bundled"],
                    "managed": [
                        "-DWITH_LZ4=system",
                        "-DLZ4_INCLUDE_DIR={dep:lz4}/include",
                        "-DLZ4_SYSTEM_LIBRARY={dep:lz4}/lib/liblz4.so",
                    ],
                    "system": ["-DWITH_LZ4=system"],
                },
            ),
            need(
                "protobuf",
                sources = ["bundled", "managed", "system"],
                # cmake/protobuf.cmake 只认 bundled / system；system 走
                # FIND_PACKAGE(Protobuf)，managed 用缓存变量把每一份都指到
                # phprt 前缀（FindProtobuf 对已定义的 *_INCLUDE_DIR / *_LIBRARY
                # 不再搜索，也不会先撞上宿主的那份）。
                configure = {
                    "bundled": ["-DWITH_PROTOBUF=bundled"],
                    "managed": [
                        "-DWITH_PROTOBUF=system",
                        "-DProtobuf_INCLUDE_DIR={dep:protobuf}/include",
                        "-DProtobuf_LIBRARY={dep:protobuf}/lib/libprotobuf.so",
                        "-DProtobuf_LITE_LIBRARY={dep:protobuf}/lib/libprotobuf-lite.so",
                        "-DProtobuf_PROTOC_LIBRARY={dep:protobuf}/lib/libprotoc.so",
                        "-DProtobuf_PROTOC_EXECUTABLE={dep:protobuf}/bin/protoc",
                        # MySQL 用 FIND_LIBRARY_DEPENDENCIES（ldd）把 protobuf 的
                        # 传递依赖写成不带路径的 -lprotobuf / -labsl_*（shared
                        # abseil 时有 -labsl_*）；这些前缀不在链接器默认目录里，
                        # 不补 -L 会撞上宿主的旧 protobuf。static abseil 时
                        # libprotobuf*.so 不导出 NEEDED，但 protobuf recipe
                        # 关了 version script，absl 符号直接从 libprotobuf*.so
                        # 导出，消费方照常链 -lprotobuf 即可。
                        # 这里用 config 专用的 linker flags：通用的
                        # CMAKE_*_LINKER_FLAGS 已经被 libaio 的 -L / rpath 占用，
                        # 同一个 -D 写两次只有最后一条生效。BUILD_CONFIG 固定是
                        # mysql_release，对应的 CMAKE_BUILD_TYPE 就是 RelWithDebInfo。
                        "-DCMAKE_EXE_LINKER_FLAGS_RELWITHDEBINFO=-L{dep:protobuf}/lib -L{dep:abseil}/lib",
                        "-DCMAKE_SHARED_LINKER_FLAGS_RELWITHDEBINFO=-L{dep:protobuf}/lib -L{dep:abseil}/lib",
                        "-DCMAKE_MODULE_LINKER_FLAGS_RELWITHDEBINFO=-L{dep:protobuf}/lib -L{dep:abseil}/lib",
                    ],
                    "system": ["-DWITH_PROTOBUF=system"],
                },
            ),
            need(
                "rapidjson",
                sources = ["bundled", "managed", "system"],
                # rapidjson 是头文件库；managed 用 system + 缓存变量指到前缀。
                configure = {
                    "bundled": ["-DWITH_RAPIDJSON=bundled"],
                    "managed": [
                        "-DWITH_RAPIDJSON=system",
                        "-DPATH_TO_RAPIDJSON={dep:rapidjson}/include",
                    ],
                    "system": ["-DWITH_RAPIDJSON=system"],
                },
            ),
            need(
                "editline",
                sources = ["bundled", "managed", "system"],
                # readline.cmake 在 system 模式下找 editline/readline.h 和 libedit；
                # managed 用缓存变量直接指到 phprt 前缀。
                configure = {
                    "bundled": ["-DWITH_EDITLINE=bundled"],
                    "managed": [
                        "-DWITH_EDITLINE=system",
                        "-DFOUND_EDITLINE_READLINE={dep:editline}/include",
                        "-DEDITLINE_LIBRARY={dep:editline}/lib/libedit.so",
                    ],
                    "system": ["-DWITH_EDITLINE=system"],
                },
            ),
            need(
                "tirpc",
                sources = ["bundled", "managed", "system"],
                # system / managed 分支走 pkg-config；phprt 已把 dep 的 lib/pkgconfig
                # 放进 PKG_CONFIG_PATH，managed 不需要额外变量。
                configure = {
                    "bundled": ["-DWITH_TIRPC=bundled"],
                    "managed": ["-DWITH_TIRPC=system"],
                    "system": ["-DWITH_TIRPC=system"],
                },
            ),
        ],
        build = cmake(
        configure = [
            "-DBUILD_CONFIG=mysql_release",
            "-DCMAKE_BUILD_TYPE=RelWithDebInfo",
            lto,
            # 源码包里的 extra/coredumper 还写着 cmake_minimum_required(<3.5)，
            # CMake 4 会直接拒绝；把它拉回 3.5 策略继续配置。
            "-DCMAKE_POLICY_VERSION_MINIMUM=3.5",
            "-DINSTALL_LAYOUT=STANDALONE",
            "-DCURSES_INCLUDE_PATH={dep:ncurses}/include/ncurses",
            "-DCURSES_LIBRARY={dep:ncurses}/lib/libncurses.so",
            "-DCURSES_NCURSES_LIBRARY={dep:ncurses}/lib/libncurses.so",
            "-DWITH_FIDO=none",
            "-DWITH_UNIT_TESTS=OFF",
            "-DWITH_NDB=OFF",
            # Percona 的 UUID_VX UDF 固定链接 -latomic；镜像里不一定有
            # libatomic 运行时（Fedora 的 gcc 只有指向 /usr/lib64 的链接脚本）。
            "-DWITH_UUID_VX_UDF=OFF",
            "-DWITH_AUTHENTICATION_LDAP=OFF",
            "-DWITH_PERCONA_AUTHENTICATION_LDAP=OFF",
            "-DWITH_AUTHENTICATION_KERBEROS=OFF",
            "-DWITH_AUTHENTICATION_WEBAUTHN=OFF",
            "-DWITH_PAM=OFF",
            "-DWITH_NUMA=OFF",
            "-DCOMPILATION_COMMENT=GreatSQL",
            "-DCOMPILATION_COMMENT_SERVER=GreatSQL Server",
            # bundled libtirpc 1.3.5 的 auth_none.c 用的是 K&R 风格的
            # `extern bool_t xdr_opaque_auth();`；GCC 15 默认 C23 会把 `()` 当成
            # “无参数”并与头文件原型冲突。整个 C 编译退回 gnu17。
            #
            # ncurses 的头文件在 include/ncurses 下，且自己 include 了
            # <ncurses/...>；两个目录都要进搜索路径，bundled editline 的
            # CHECK_INCLUDE_FILES(term.h) 才能找到 termcap 声明。
            #
            # GCC 15 收紧了传递包含，rpl_channel_service_interface.h 等直接用
            # uint64_t 却没 include <cstdint>；用 -include 全局补上。
            #
            # 镜像里没有 libquadmath-devel，boost 的 float128 支持会去 include
            # <quadmath.h>；GIS 不需要它，undef __SIZEOF_FLOAT128__ 让 boost 走
            # 普通浮点分支。
            "-DCMAKE_C_FLAGS=-std=gnu17 -I{dep:libaio}/include -I{dep:ncurses}/include -I{dep:ncurses}/include/ncurses",
            "-DCMAKE_CXX_FLAGS=-I{dep:libaio}/include -I{dep:ncurses}/include -I{dep:ncurses}/include/ncurses -include cstdint -U__SIZEOF_FLOAT128__",
            # libaio 不在系统库目录；除了 -L 还要写 rpath，否则构建期
            # Docs/INFO_BIN 执行 mysqld --help 时会找不到 libaio.so.1。
            # 安装后 phprt 按 profile 的 runtime.rpath 重写，这里只影响构建树。
            "-DCMAKE_EXE_LINKER_FLAGS=-L{dep:libaio}/lib -Wl,-rpath,{dep:libaio}/lib",
            "-DCMAKE_SHARED_LINKER_FLAGS=-L{dep:libaio}/lib -Wl,-rpath,{dep:libaio}/lib",
            "-DCMAKE_MODULE_LINKER_FLAGS=-L{dep:libaio}/lib -Wl,-rpath,{dep:libaio}/lib",
        ],
    ),
        artifacts = ["bin/mysqld"],
        features = {
            "rocksdb": feature(
                configure = ["-DWITH_ROCKSDB=ON"],
                disable = ["-DWITH_ROCKSDB=OFF"],
                artifacts = ["lib/plugin/ha_rocksdb.so"],
                desc = "RocksDB 存储引擎（MyRocks）",
            ),
            "router": feature(
                configure = ["-DWITH_ROUTER=ON"],
                disable = ["-DWITH_ROUTER=OFF"],
                artifacts = ["bin/mysqlrouter", "bin/mysqlrouter_keyring"],
                verify = ["{tree}/bin/mysqlrouter --version"],
                desc = "MySQL Router（读写分离 / 高可用路由）",
            ),
            "systemd": feature(
                configure = ["-DWITH_SYSTEMD=ON"],
                disable = ["-DWITH_SYSTEMD=OFF"],
                # 上游 pkg-config 模块 systemd 由宿主提供；缺包时给出 systemd-devel 安装提示。
                tools = [tool("pkg-config", min = "0.29", feature_checks = ["systemd"])],
                artifacts = [
                    "bin/mysqld_pre_systemd",
                    "usr/lib/systemd/system/mysqld.service",
                    "usr/lib/systemd/system/mysqld@.service",
                    "usr/lib/tmpfiles.d/mysql.conf",
                ],
                desc = "安装 systemd unit 和 tmpfiles 配置（需要宿主 systemd-devel）",
            ),
        },
        profile = PROFILE,
        desc = "GreatSQL 8.4 数据库服务端和客户端（MySQL 8.4 LTS 分支）",
    )


TARGET = target
