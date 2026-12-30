def target(ctx):
    self = ctx["self"]
    # 3.0.0 的 config.m4 没有链接 zlib，但随包 minizip / packager 直接调用
    # crc32 / inflate / deflate；显式链接树内 zlib（shared 与 static 都由
    # PHP_ADD_LIBRARY_WITH_PATH 按 $ext_shared 分流）。
    prepare = [
        "grep -q 'phprt: link zlib pkgconfig' config.m4 || perl -0pi -e 's~(    PHP_SUBST\\(XLSWRITER_SHARED_LIBADD\\)\\n)~    # phprt: link zlib pkgconfig\\n    PHP_ADD_LIBRARY_WITH_PATH(z, `pkg-config --variable=libdir zlib 2>/dev/null`, XLSWRITER_SHARED_LIBADD)\\n$1~' config.m4",
        # 随包 minizip 的 zip.h 和 libzip 的 zip.h 同名；config.m4 把
        # third_party/minizip 加进全局 include 后，静态折叠的 zip 扩展
        # #include <zip.h> 会先找到 minizip 的 zip.h。去掉这条全局 -I，
        # 只让 zip_io.c 用相对路径包含自己的 ioapi.h / unzip.h。
        "perl -0pi -e 's~^ *PHP_ADD_INCLUDE\\(\\[PHP_EXT_SRCDIR/library/libxlsx/third_party/minizip\\]\\)\\n~~m' config.m4",
        "perl -0pi -e 's~#include \"ioapi\\.h\"~#include \"../third_party/minizip/ioapi.h\"~; s~#include \"unzip\\.h\"~#include \"../third_party/minizip/unzip.h\"~' library/libxlsx/src/zip_io.c",
    ]
    if ctx["product_series"] == "8.6":
        # PHP 8.6 把 php_idate 从返回 int 改成 bool + 输出参数；
        # 3.0.0 仍按旧三参数调用，补一个本地包装函数保持 OLD 语义。
        prepare += [
            "grep -q 'phprt: php 8.6 php_idate' kernel/common.c || perl -0pi -e 's/php_idate\\(/xlswriter_idate(/g; s|(lxlsx_datetime timestamp_to_datetime\\(zend_long timestamp\\))|#if PHP_VERSION_ID >= 80600\\n/* phprt: php 8.6 php_idate */\\nstatic int xlswriter_idate(char format, time_t ts, bool localtime) \\x7b\\n    int result = 0;\\n    if (!php_idate(format, ts, localtime, &result)) \\x7b\\n        return 0;\\n    \\x7d\\n    return result;\\n\\x7d\\n#else\\n#define xlswriter_idate(format, ts, localtime) php_idate((format), (ts), (localtime))\\n#endif\\n\\n$1|' kernel/common.c",
        ]

    return component(
        modules = ["xlswriter"],
        modes = ["static", "shared"],
        needs = ["zlib"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--with-xlswriter"],
        # 上游 3.0.0 已无条件编译 reader，没有 --enable-reader / --with-libxlsxwriter。
        # --with-openssl 只把随包 MD5 换成 OpenSSL MD5；默认关闭，不引入额外依赖。
        features = {
            "openssl": feature(
                needs = ["openssl"],
                configure = ["--with-openssl={dep:openssl}"],
                desc = "使用 OpenSSL MD5 替代随包 md5（默认关闭）",
            ),
        },
        ignored = {
            "--enable-debug": "调试用途：不用于发布构建",
        },
        ini = "20-xlswriter.ini",
        desc = "Excel XLSX 读写扩展，随包 libxlsx / reader / expat / minizip，依赖 zlib",
    )


TARGET = target
