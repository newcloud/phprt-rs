def target(ctx):
    return dep(
        # 必需依赖：YAJL（JSON 审计日志/测试）和 PCRE2（默认正则后端）。
        needs = ["yajl", "pcre2"],
        # 6 个可选库（geoip 旧库不做，见 configure）；recipe 默认全关：
        # 上游 MSC_CHECK_LIB 不带参数时会自动探测并扫描 /usr /usr/local /opt，
        # 宿主装了同名库就会悄悄编进去，所以每个都在关闭时显式 --without-X。
        # 打开时用 --with-X={dep:Y}（=PATH 分支：mandatory + 只在该前缀找）。
        # nginx product bundle 通过 dep_options 默认开 ssdeep/lmdb/maxmind/
        # curl/libxml2，lua 保持 opt-in（参考 Fedora 43 打包）。
        features = {
            "ssdeep": feature(
                needs = ["ssdeep"],
                configure = ["--with-ssdeep={dep:ssdeep}"],
                disable = ["--without-ssdeep"],
                desc = "@fuzzyHash 操作符（libfuzzy 模糊哈希）",
            ),
            "lmdb": feature(
                needs = ["lmdb"],
                configure = ["--with-lmdb={dep:lmdb}"],
                disable = ["--without-lmdb"],
                desc = "集合持久化后端（GLOBAL/RESOURCE/IP/SESSION/USER，跨 worker、重启保留）",
            ),
            "lua": feature(
                needs = ["luajit"],
                configure = ["--with-lua={dep:luajit}"],
                disable = ["--without-lua"],
                desc = "SecLuaEngine / 规则中的 Lua（用 LuaJIT 2.1）",
            ),
            "maxmind": feature(
                needs = ["libmaxminddb"],
                configure = ["--with-maxmind={dep:libmaxminddb}"],
                disable = ["--without-maxmind"],
                desc = "@geoLookup 的 GeoIP2 / GeoLite2（.mmdb）支持",
            ),
            "curl": feature(
                needs = ["libcurl"],
                configure = ["--with-curl={dep:libcurl}"],
                disable = ["--without-curl"],
                desc = "SecRemoteRules 远程规则下载",
            ),
            "libxml2": feature(
                needs = ["libxml2"],
                configure = ["--with-libxml={dep:libxml2}"],
                disable = ["--without-libxml"],
                desc = "@validateDTD / @validateSchema 操作符",
            ),
        },
        # 已由 configure 固定的选项不在这里重复（--without-pcre / --without-geoip /
        # --disable-doxygen-doc / --disable-doxygen-html / --disable-examples）。
        ignored = {
            "--enable-assertions": "调试用途：打开断言，发布构建不需要",
            "--enable-afl-fuzz": "调试用途：AFL 模糊测试入口，发布构建不需要",
            "--enable-debug-logs": "调试用途：关闭 SecDebugLog 功能的调试开关",
            "--enable-parser-generation": "调试用途：默认用随包预生成的 SecLang parser；重生成需要 flex/bison",
            "--enable-valgrind": "调试用途：Valgrind 单测选项",
            "--disable-valgrind-memcheck": "调试用途：Valgrind 单测选项",
            "--disable-valgrind-helgrind": "调试用途：Valgrind 单测选项",
            "--disable-valgrind-drd": "调试用途：Valgrind 单测选项",
            "--enable-valgrind-sgcheck": "调试用途：Valgrind 单测选项",
            "--enable-cxx-stdlib": "少用：libtool 的 C++ 标准库选择，默认由编译器决定",
            "--enable-pic": "少用：libtool 的 PIC 优化模式，默认由 libtool 管理",
            "--enable-mutex-on-pm": "少用：性能调优开关（pm 操作加锁），默认保持关闭",
            "--enable-regex-dollar-endonly": "少用：改变 @rx 语义（DOLLAR_ENDONLY vs MULTILINE），保持上游默认",
            "--enable-doxygen-dot": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-man": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-rtf": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-xml": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-chm": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-chi": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-ps": "调试用途：文档生成，发布构建不需要",
            "--enable-doxygen-pdf": "调试用途：文档生成，发布构建不需要",
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # 必需库用 =PATH 强制；--without-pcre 走 PCRE2 分支
                "--with-yajl={dep:yajl}",
                "--with-pcre2={dep:pcre2}",
                "--without-pcre",
                # 旧 GeoIP v1 不做（geoip2 走 maxmind feature）
                "--without-geoip",
                # 默认会编 examples，且有 yajl 时会编 test utilities；只留库
                "--disable-examples",
                "--disable-doxygen-doc",
                "--disable-doxygen-html",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libmodsecurity.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libmodsecurity.a"],
            },
        ),
        artifacts = ["include/modsecurity/modsecurity.h", "lib/pkgconfig/modsecurity.pc"],
        desc = "ModSecurity v3 引擎库（libmodsecurity）",
    )


TARGET = target
