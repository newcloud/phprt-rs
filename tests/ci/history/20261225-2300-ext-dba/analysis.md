# dba 接入问题记录

1. Berkeley DB 5.3.28 configure 在 GCC 15 上失败：`Support for FCNTL mutexes was removed in BDB 4.8.`
   - 原因：mutex 探测程序写的是 `main() {`，GCC 14 起 implicit int 默认是错误，探测全部失败后
     退到已删除的 FCNTL mutex（`config.log` 中 `error: return type defaults to 'int'`）。
     单加 `-std=gnu17` 不够。
   - 处理：`CFLAGS=-O2 -std=gnu17 -Wno-error=implicit-int -Wno-error=implicit-function-declaration`，
     之后探测到 `POSIX/pthreads/library/x86_64/gcc-assembly`。
2. Berkeley DB 编译 250 条 `-Wbuiltin-declaration-mismatch`：`src/dbinc/atomic.h` 自定义的
   `__atomic_compare_exchange` 与 GCC 内建函数同名。按 Fedora libdb 补丁
   （`db-5.3.28-atomic_compare_exchange.patch`）改名为 `__db_atomic_compare_exchange`；
   改名后抽查重编 `bt_compare.c` 为 0 条。
3. QDBM 原地址 `fallabs.com/qdbm/qdbm-1.8.78.tar.gz` 返回 404，改用 `dbmx.net`（同作者新站点），
   sha256 与 Debian `qdbm_1.8.78.orig.tar.gz` 一致（b466fe73…）。
4. QDBM Makefile 把 `-L$HOME/lib -L/usr/local/lib` 和 `LD_RUN_PATH` 写进链接命令：覆盖
   `LIBLDFLAGS=-lc LDENV=`，安装后 `libqdbm.so.14` 只有 phprt 写入的 `$ORIGIN` RPATH。
5. lmdb 0.9 recipe 首轮矩阵全部 FAIL-INSTALL：手写 `lmdb.pc` 里的 `${libdir}` 被 phprt 当成占位符
   （`error: 未知占位符 {libdir}`）。改为直接写 `{prefix}/lib` 绝对路径后通过。
6. 烟测脚本两处调整（不是 handler 问题）：inifile 是文本格式，值里的 NUL 会被截断，改为只测文本值；
   lmdb 打开时带 `l` 标志会报 Notice（handler 自己加锁），去掉该标志。
