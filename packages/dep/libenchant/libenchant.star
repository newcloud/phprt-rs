# Enchant 2.8：拼写检查 broker，只构建 libenchant 库和 hunspell provider 模块。
#
# - GLib >= 2.76 和 Hunspell 都走树内依赖；其余 provider 固定关闭，避免探测宿主库。
# - 上游 configure 强制查 doxygen；DOXYGEN=true 只是绕过文档工具检查，不生成文档。
# - 发布包自带 Vala 生成的 .c；没有 valac 也按时间戳直接编 .c。
# - 默认同时产出 shared 和 static：static 用例需要 libenchant.a；provider 模块始终是
#   动态加载的 .so。static 变体在安装后用 static libenchant.a + 静态 GLib/Hunspell
#   重新链接 provider，避免 provider 依赖已被清理的 libenchant-2.so.2 等动态库。
# - 装一份 enchant.pc 别名，供只查 pkg-config 模块 `enchant` 的 PHP 7.4 使用。
def target(ctx):
    return dep(
        needs = ["glib", "libhunspell"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--enable-shared",
                "--enable-static",
                "--with-pic",
                "--disable-gcc-warnings",
                "--disable-dependency-tracking",
                "--with-hunspell",
                "--without-nuspell",
                "--without-aspell",
                "--without-hspell",
                "--without-voikko",
                "--without-winspell",
                "--without-applespell",
                "--without-zemberek",
                "DOXYGEN=true",
            ],
            make = [
                "make -C libgnu",
                "make -C lib",
                "make -C providers",
                "make -C lib install",
                "make -C providers install",
                "make install-pkgconfigDATA",
                "rm -f {prefix}/lib/*.la",
                "rm -rf {prefix}/share/doc {prefix}/share/man",
                # enchant.pc 别名：7.4 config.m4 只 PKG_CHECK_MODULES(ENCHANT, enchant)。
                "sed -i 's|^Requires.private:.*|Requires.private: glib-2.0 gmodule-no-export-2.0 gobject-2.0 gio-2.0|' {prefix}/lib/pkgconfig/enchant-2.pc",
                "sed 's|^Name: libenchant|Name: enchant|' {prefix}/lib/pkgconfig/enchant-2.pc > {prefix}/lib/pkgconfig/enchant.pc",
                # static 变体：Hunspell 静态前缀里只有 .a，此时 provider 改为自包含静态链接。
                "if [ -f {dep:libhunspell}/lib/libhunspell-1.7.a ]; then cxx=$CXX; test -n \"$cxx\" || cxx=g++; $cxx -shared -o {prefix}/lib/enchant-2/enchant_hunspell.so providers/.libs/enchant_hunspell_la-enchant_hunspell.o lib/.libs/libenchant-2.a `pkg-config --static --libs glib-2.0 gmodule-no-export-2.0 gobject-2.0 gio-2.0` `pkg-config --libs hunspell` -lstdc++ -lm -ldl -pthread; fi",
            ],
            shared = {
                "on": [],
                "artifacts": [
                    "lib/libenchant-2.so",
                    "lib/enchant-2/enchant_hunspell.so",
                ],
            },
            static = {
                "on": [],
                "artifacts": [
                    "lib/libenchant-2.a",
                    "lib/enchant-2/enchant_hunspell.so",
                ],
            },
        ),
        artifacts = [
            "include/enchant-2/enchant.h",
            "include/enchant-2/enchant++.h",
            "lib/pkgconfig/enchant-2.pc",
            "lib/pkgconfig/enchant.pc",
            "share/enchant-2/enchant.ordering",
        ],
        desc = "Enchant 拼写检查 broker 库，含 Hunspell provider，供 PHP enchant 扩展链接",
    )


TARGET = target
