# libedit：MySQL 客户端的 editline 行编辑。MySQL 的 cmake/readline.cmake 在
# system 模式下找 editline/readline.h 和 libedit，所以这里按上游 libedit 构建。
#
# 包名是 libedit，消费方的槽名是 editline；用 package.toml 的 [provides] 填这个槽。
# ncurses 的头文件在 phprt 前缀的 include/ncurses 下，不在 include 根；autoconf
# 的 AC_CHECK_HEADER(ncurses.h) 需要显式补这个路径。CPPFLAGS 作为 configure 参数
# 传入会覆盖 build_env 里的值，所以 include 根也要写上：ncurses.h 第 90 行
# #include <ncurses/ncurses_dll.h> 靠它解析。只写 include/ncurses 时宿主装了
# ncurses-devel 会静默用到 /usr/include/ncurses/ncurses_dll.h，OCI 镜像里没有就报
# "ncurses.h, curses.h, or termcap.h is required"（2026-12-30 实测）。
def target(ctx):
    return dep(
        needs = ["ncurses"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "CPPFLAGS=-I{dep:ncurses}/include/ncurses -I{dep:ncurses}/include",
            ],
            shared = {
                "on": ["--enable-shared"],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libedit.so"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libedit.a"],
            },
        ),
        desc = "libedit 行编辑库，供 MySQL 客户端的 editline 使用",
    )


TARGET = target
