# Berkeley DB 5.3：只装 C 库（libdb），供 PHP dba 的 db4 handler 链接。
#
# - configure 在 dist/ 下，上游约定在 build_unix/ 里运行；用 sh -c 进入。
# - GCC 14 起 implicit int / implicit function declaration 默认是错误，configure 的
#   mutex 探测程序用了 `main() {`，探测失败会退到已删除的 FCNTL mutex 而直接报错；
#   退回 gnu17 并把这两类降为警告。
# - src/dbinc/atomic.h 自定义的 __atomic_compare_exchange 与 GCC 内建函数同名
#   （builtin-declaration-mismatch），按 Fedora libdb 的补丁改名为
#   __db_atomic_compare_exchange；sed 只匹配旧名，重复执行无副作用。
# - 只编库：make libdb-5.3.la libdb.a，不编命令行工具；install_include / install_lib
#   只装头文件和库。shared / static 两种形态都装，phprt 会删掉另一形态的文件。
def target(ctx):
    return dep(
        needs = [],
        build = script(
            configure = [
                "sh", "-c",
                "sed -i 's/\\b__atomic_compare_exchange\\b/__db_atomic_compare_exchange/g' src/dbinc/atomic.h && " +
                "mkdir -p build_unix && cd build_unix && exec ../dist/configure " +
                "--prefix={prefix} " +
                "--with-pic " +
                "--disable-cxx " +
                "--disable-java " +
                "--disable-tcl " +
                "--disable-sql " +
                "--disable-stl " +
                "--disable-dbm " +
                "--disable-compat185 " +
                "'CFLAGS=-O2 -std=gnu17 -Wno-error=implicit-int -Wno-error=implicit-function-declaration' " +
                "\"$@\"",
                "sh",
            ],
            make = [
                "cd build_unix && make libdb-5.3.la libdb.a",
                "cd build_unix && make install_include install_lib",
                "rm -f {prefix}/lib/libdb-5.3.la {prefix}/include/db_cxx.h",
            ],
            shared = {
                "on": ["--enable-shared", "--enable-static"],
                "artifacts": ["lib/libdb-5.3.so"],
            },
            static = {
                "on": ["--enable-shared", "--enable-static"],
                "artifacts": ["lib/libdb-5.3.a"],
            },
        ),
        artifacts = ["include/db.h"],
        desc = "Berkeley DB C 库，供 PHP dba 的 db4 handler 链接",
    )


TARGET = target
