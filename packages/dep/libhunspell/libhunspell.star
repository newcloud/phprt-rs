# Hunspell 1.7：PHP enchant 经 libenchant 的 hunspell 后端使用。
#
# 默认只读装库、头文件和 hunspell.pc：不启用 UI/readline（上游默认关闭），
# 不编命令行程序，libhunspell 不依赖 curses/tinfo。
#
# bin feature 才额外编 src/tools/hunspell 并装 {prefix}/bin/hunspell。命令行程序
# 用 curses UI；需要 ncurses（及其终端 terminfo/tinfo 支持），所以依赖挂在 feature 上，
# 默认 PHP 依赖图不会拉它。不启用 GNU readline（项目没有 GNU readline 依赖，CLI
# 仍支持 -a/-l 等非交互接口）。--with-pic 让 static 变体的 .a 也能被自包含 provider
# 模块链接。
def target(ctx):
    return dep(
        needs = [],
        features = {
            "bin": feature(
                needs = ["ncurses"],
                configure = [
                    "--with-ui",
                    "CPPFLAGS=-I{dep:ncurses}/include/ncurses -I{dep:ncurses}/include",
                ],
                make = [
                    "make -C src/parsers",
                    "make -C src/tools hunspell",
                    "install -d {prefix}/bin",
                    "install -m 755 src/tools/hunspell {prefix}/bin/hunspell",
                ],
                desc = "构建并安装 hunspell 命令行程序（curses UI，依赖 ncurses/tinfo）",
            ),
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-rpath",
                "--disable-nls",
                "--with-pic",
                "--without-readline",
            ],
            make = [
                "make -C src/hunspell",
                "make -C src/hunspell install",
                "install -d {prefix}/lib/pkgconfig",
                "install -m 644 hunspell.pc {prefix}/lib/pkgconfig/hunspell.pc",
                "rm -f {prefix}/lib/*.la",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libhunspell-1.7.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libhunspell-1.7.a"],
            },
        ),
        artifacts = [
            "include/hunspell/hunspell.h",
            "include/hunspell/hunspell.hxx",
            "include/hunspell/hunvisapi.h",
            "include/hunspell/hunversion.h",
            "lib/pkgconfig/hunspell.pc",
        ],
        desc = "Hunspell 拼写检查库，供 libenchant 的 hunspell 后端使用",
    )


TARGET = target
