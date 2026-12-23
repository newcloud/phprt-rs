def target(ctx):
    # MySQL 8.4 的客户端用 bundled editline，editline 需要 curses。
    # 只装库和头文件：terminfo 数据库沿用系统的 /usr/share/terminfo，
    # 避免把一个几百 KB 的 terminfo 目录塞进安装树。
    return dep(
        needs = [],
        # ncurses 的 configure 用 cmp 比较生成的文件；缺了只是 warning，仍然补上。
        tools = [tool("cmp")],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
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
                "--without-debug",
                "--enable-pc-files",
                "--with-pkg-config-libdir={prefix}/lib/pkgconfig",
                # GCC 15 默认 C23 时 configure 认为 bool 是内建类型，
                # 生成的头会在 C++ 里 #define bool NCURSES_BOOL，和 MySQL
                # 的 bool get_one_option 冲突；用 gnu17 走 stdbool 分支。
                # configure 参数里的 CFLAGS 会覆盖环境注入的 -fPIC，
                # 静态库随后会被 PHP 的 shared/embed 产物链接，这里显式补上。
                "CFLAGS=-O2 -std=gnu17 -fPIC",
            ],
            shared = {
                "on": ["--with-shared"],
                "off": ["--without-shared"],
                "artifacts": ["lib/libncurses.so.6"],
            },
            static = {
                "on": ["--with-normal"],
                "off": ["--without-normal"],
                "artifacts": ["lib/libncurses.a"],
            },
        ),
        desc = "ncurses 库，MySQL 客户端和 bundled editline 需要",
    )


TARGET = target
