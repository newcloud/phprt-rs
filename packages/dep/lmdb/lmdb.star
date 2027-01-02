# LMDB：上游只有 libraries/liblmdb/Makefile，没有 configure，用 script flow 进子目录。
#
# 两条线的产物不同：
# - 0.9：liblmdb.so 不带 SONAME，Makefile 不生成 lmdb.pc；这里手工写一份 lmdb.pc。
# - 1.0：liblmdb.so.1.0（SONAME liblmdb.so.1），多一个 module.o，依赖 -ldl；
#   lmdb.pc 由 Makefile 生成（需要先编 mdb_stat 取版本号）。
# 只编库，不装 mdb_* 工具和 man；shared / static 两种形态都装，phprt 会删掉另一形态的文件。
def target(ctx):
    self = ctx["self"]
    line = self["line"]
    version = self["version"]
    cd = "cd libraries/liblmdb && "
    # 1.0 的 Makefile 第 27 行 LDFLAGS = $(THREADS) 覆盖环境值；命令行传 LDFLAGS，让 phprt 的
    # 构建期 rpath 进 .so（环境变量路径）；wrapper 路径由 wrapper 追加。
    flags = "XCFLAGS=-fPIC OPT=-O2 prefix={prefix} LDFLAGS=\"$LDFLAGS\""

    if line == "0.9":
        make = [
            cd + "make " + flags + " liblmdb.a liblmdb.so",
            "install -d {prefix}/include {prefix}/lib/pkgconfig",
            cd + "install -m 644 lmdb.h {prefix}/include/lmdb.h",
            cd + "install -m 644 liblmdb.a {prefix}/lib/liblmdb.a",
            cd + "install -m 755 liblmdb.so {prefix}/lib/liblmdb.so",
            # pc 里只写绝对路径：${...} 会被当成 phprt 的占位符。
            "printf 'prefix={prefix}\\nlibdir={prefix}/lib\\nincludedir={prefix}/include\\n\\nName: lmdb\\nDescription: OpenLDAP Lightning Memory Mapped Database library\\nVersion: " + version + "\\nLibs: -L{prefix}/lib -llmdb -pthread\\nCflags: -I{prefix}/include -pthread\\n' > {prefix}/lib/pkgconfig/lmdb.pc",
        ]
        shared_artifacts = ["lib/liblmdb.so"]
    else:
        make = [
            cd + "make " + flags + " liblmdb.a liblmdb.so.1.0 lmdb.pc",
            "install -d {prefix}/include {prefix}/lib/pkgconfig",
            cd + "install -m 644 lmdb.h {prefix}/include/lmdb.h",
            cd + "install -m 644 liblmdb.a {prefix}/lib/liblmdb.a",
            cd + "install -m 755 liblmdb.so.1.0 {prefix}/lib/liblmdb.so.1.0",
            "ln -sf liblmdb.so.1.0 {prefix}/lib/liblmdb.so.1",
            "ln -sf liblmdb.so.1.0 {prefix}/lib/liblmdb.so",
            cd + "install -m 644 lmdb.pc {prefix}/lib/pkgconfig/lmdb.pc",
        ]
        shared_artifacts = ["lib/liblmdb.so.1"]

    return dep(
        needs = [],
        build = script(
            make = make,
            shared = {
                "on": [],
                "artifacts": shared_artifacts,
            },
            static = {
                "on": [],
                "artifacts": ["lib/liblmdb.a"],
            },
        ),
        artifacts = ["include/lmdb.h", "lib/pkgconfig/lmdb.pc"],
        desc = "LMDB 内存映射键值库，供 PHP dba 的 lmdb handler 链接",
    )


TARGET = target
