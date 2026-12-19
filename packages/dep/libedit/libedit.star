# libedit：MySQL 客户端的 editline 行编辑。MySQL 的 cmake/readline.cmake 在
# system 模式下找 editline/readline.h 和 libedit，所以这里按上游 libedit 构建。
#
# 包名是 libedit，消费方的槽名是 editline；用 package.toml 的 [provides] 填这个槽。
# ncurses 的头文件在 phprt 前缀的 include/ncurses 下，不在 include 根；autoconf
# 的 AC_CHECK_HEADER(ncurses.h) 需要显式补这个路径。CPPFLAGS 作为 configure 参数
# 传入会覆盖 build_env 里的值，libedit 只依赖 ncurses，够用。
def target(ctx):
    return dep(
        needs = ["ncurses"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "CPPFLAGS=-I{dep:ncurses}/include/ncurses",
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
