def target(ctx):
    self = ctx["self"]

    # MySQL 8.4 的客户端用 bundled editline，editline 需要 curses。
    # 只装库和头文件：terminfo 数据库沿用系统的 /usr/share/terminfo，
    # 避免把一个几百 KB 的 terminfo 目录塞进安装树。
    return dep(
        name = "ncurses",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        # ncurses 的 configure 用 cmp 比较生成的文件；缺了只是 warning，仍然补上。
        tools = [tool("cmp")],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--with-shared",
                "--with-normal",
                "--disable-widec",
                "--disable-db-install",
                "--with-default-terminfo-dir=/usr/share/terminfo",
                "--with-terminfo-dirs=/usr/share/terminfo:/lib/terminfo:/etc/terminfo",
                "--without-ada",
                "--without-manpages",
                "--without-progs",
                "--without-tests",
                "--without-cxx",
                "--without-cxx-binding",
                "--enable-pc-files",
                "--with-pkg-config-libdir={prefix}/lib/pkgconfig",
                # GCC 15 默认 C23 时 configure 认为 bool 是内建类型，
                # 生成的头会在 C++ 里 #define bool NCURSES_BOOL，和 MySQL
                # 的 bool get_one_option 冲突；用 gnu17 走 stdbool 分支。
                "CFLAGS=-O2 -std=gnu17",
            ],
            shared = {
                "on": [],
                "artifacts": ["lib/libncurses.so.6"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libncurses.a"],
            },
        ),
        desc = "ncurses 库，MySQL 客户端和 bundled editline 需要",
    )


TARGET = target
