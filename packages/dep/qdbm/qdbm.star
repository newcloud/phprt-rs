# QDBM 1.8：PHP dba 的 qdbm handler 只用 depot（depot.h / dpopen）。
#
# - zlib / lzo / bzip / iconv / pthread 都是可选能力，configure 默认关，dba 用不到。
# - 上游 Makefile 把 -L$HOME/lib -L/usr/local/lib 和 LD_RUN_PATH 写死在链接命令里，
#   会把宿主目录带进 RUNPATH；make 时覆盖 LIBLDFLAGS / LDENV，只编库，不编命令行工具。
# - make install 会装工具、man 和文档，这里只手工装头文件、库和 qdbm.pc；
#   shared / static 两种形态都装，phprt 会删掉另一形态的文件。
def target(ctx):
    return dep(
        needs = [],
        build = autoconf(
            configure = ["--prefix={prefix}"],
            make = [
                # 上游 Makefile 第 54～56 行把 -I$(HOME)/include -I/usr/local/include 写进 CPPFLAGS，
                # 从生成的 Makefile 删掉，避免编译器搜索宿主目录。
                "sed -i 's|-I[$](HOME)/include -I/usr/local/include||g' Makefile",
                # 原先 LIBLDFLAGS=-lc 把 phprt 的 LDFLAGS（-L / rpath）整个覆盖了；保留 LDFLAGS，
                # 只替换掉上游的宿主库目录。
                "make LIBLDFLAGS=\"$LDFLAGS -lc\" LDENV= libqdbm.a libqdbm.so.14.14.0 libqdbm.so.14 libqdbm.so",
                "install -d {prefix}/include {prefix}/lib/pkgconfig",
                "install -m 644 depot.h curia.h relic.h hovel.h cabin.h villa.h vista.h odeum.h {prefix}/include/",
                "install -m 644 libqdbm.a {prefix}/lib/libqdbm.a",
                "install -m 755 libqdbm.so.14.14.0 {prefix}/lib/libqdbm.so.14.14.0",
                "ln -sf libqdbm.so.14.14.0 {prefix}/lib/libqdbm.so.14",
                "ln -sf libqdbm.so.14.14.0 {prefix}/lib/libqdbm.so",
                "install -m 644 qdbm.pc {prefix}/lib/pkgconfig/qdbm.pc",
            ],
            shared = {
                "on": [],
                "artifacts": ["lib/libqdbm.so.14"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libqdbm.a"],
            },
        ),
        artifacts = ["include/depot.h", "lib/pkgconfig/qdbm.pc"],
        desc = "QDBM 嵌入式键值库，供 PHP dba 的 qdbm handler 链接",
    )


TARGET = target
