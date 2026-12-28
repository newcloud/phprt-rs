def target(ctx):
    return dep(
        # 必需依赖：YAJL（JSON 审计日志/测试）和 PCRE2（默认正则后端）。
        needs = ["yajl", "pcre2"],
        # 7 个可选库（geoip 旧库不提供，见 ignored/configure）；全部默认关闭：
        # 上游 MSC_CHECK_LIB 不带参数时会自动探测并扫描 /usr /usr/local /opt，
        # 宿主装了同名库就会悄悄编进去，所以每个都在关闭时显式 --without-X。
        # 打开时用 --with-X={dep:Y}（=PATH 分支：mandatory + 只在该前缀找）。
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
        ignored = {
            "--with-geoip": "遗留 GeoIP v1（.dat）后端，上游库已归档；GeoIP2 走 maxmind feature",
            "--with-pcre": "遗留 PCRE1 后端，默认用 PCRE2",
            "--enable-assertions": "调试用：打开断言，发布构建不需要",
            "--enable-afl-fuzz": "模糊测试工具，发布构建不需要",
            "--enable-parser-generation": "默认用随包预生成的 SecLang parser；重生成需要 flex/bison",
            "--enable-mutex-on-pm": "性能调优开关（pm 操作加锁），默认保持关闭",
            "--enable-regex-dollar-endonly": "改变 @rx 语义（DOLLAR_ENDONLY vs MULTILINE），默认保持上游行为",
            "--enable-doxygen-doc": "文档生成，发布构建不需要",
            "--enable-doxygen-dot": "文档生成，发布构建不需要",
            "--enable-doxygen-man": "文档生成，发布构建不需要",
            "--enable-doxygen-rtf": "文档生成，发布构建不需要",
            "--enable-doxygen-xml": "文档生成，发布构建不需要",
            "--enable-doxygen-chm": "文档生成，发布构建不需要",
            "--enable-doxygen-chi": "文档生成，发布构建不需要",
            "--enable-doxygen-ps": "文档生成，发布构建不需要",
            "--enable-doxygen-pdf": "文档生成，发布构建不需要",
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
