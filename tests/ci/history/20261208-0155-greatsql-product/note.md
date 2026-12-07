# 2026-12-08 02:15 GreatSQL 8.4 buildimage 构建与运行验证

给 phprt 新增 `greatsql@8.4` 产品（MySQL 8.4 LTS 的 GreatSQL 分支），在 fedora43
buildimage 实例 `greatsql-fedora43` 里从源码构建，然后初始化数据目录、启动、读写。

## 构建方式

```bash
phprt --recipes <recipes> --root . install greatsql@8.4 --instance greatsql-fedora43
```

实例里由 phprt 自动装 `gcc` / `g++` / `make` / `cmake` / `perl` / `diffutils`；
`patchelf`、`rpcgen` 从 catalog 构建；依赖 `openssl`、`libaio`、`ncurses` 由 phprt
编译到本项目的 `.phprt/opt/`。

## 构建时修掉的问题

1. **cmake flow 的产品校验**：`require_build` 只查 `Target.tools`，产品把 `cmake`
   写在 profile 的 `tools` 里会被拒；改成也查 `profile.tools`。
2. **sccache + CMake**：`PHPRT_SCCACHE=1` 时 `CC="sccache gcc"`，CMake 会把它拆成
   “编译器 sccache + 参数 gcc”，bundled tirpc 的 autoconf 和 zstd 的 `.S` 汇编
   会执行 `sccache -D...` / `sccache -g` 失败。cmake 节点改用
   `CMAKE_C_COMPILER_LAUNCHER` / `CMAKE_CXX_COMPILER_LAUNCHER`，`CC` / `CXX`
   保持真实编译器。
3. **bundled tirpc 1.3.5**：`auth_none.c` 的 `extern bool_t xdr_opaque_auth();`
   在 GCC 15 默认 C23 下与头文件原型冲突；`CMAKE_C_FLAGS` 加 `-std=gnu17`。
4. **bundled editline 需要 curses**：新增 `ncurses` dep。
   - `--disable-widec` 才有窄库 `libncurses.so.6`；`--disable-db-install` 不装
     terminfo 数据，运行时用系统的 `/usr/share/terminfo`。
   - ncurses 自己的 configure 也要 `CFLAGS=-O2 -std=gnu17`；否则 GCC 15 下
     configure 认为 `bool` 是内建类型，生成的 `curses.h` 会在 C++ 里
     `#define bool NCURSES_BOOL`，和 MySQL 的 `bool get_one_option` 冲突。
   - MySQL 的 `CHECK_INCLUDE_FILES(term.h)` 需要 ncurses 的
     `include/` 和 `include/ncurses/` 都在搜索路径里，否则 libedit 找不到
     `tgetent` / `tgoto` 声明。
5. **镜像缺 diff / cmp**：MySQL 的 ABI check 调用 `diff`，ncurses configure 调
   `cmp`。`diff` 和 `cmp` 都映射到 `diffutils`，写进 `recipes/images.toml`。
6. **uuid_vx UDF**：Percona 的组件固定 `-latomic`，Fedora 镜像里只有指向
   `/usr/lib64/libatomic.so.1.2.0` 的链接脚本、没有 libatomic 运行时；
   `WITH_UUID_VX_UDF=OFF`。
7. **GCC 15 传递包含**：`rpl_channel_service_interface.h` 等直接用 `uint64_t`
   却没 include `<cstdint>`；`CMAKE_CXX_FLAGS` 加 `-include cstdint`。
8. **构建期找不到 libaio**：链接参数只加了 `-L`，最后一步 `Docs/INFO_BIN` 要执行
   刚编出的 `mysqld --help`，`libaio.so.1` 不在系统库里会直接失败；三个
   `CMAKE_*_LINKER_FLAGS` 都加 `-Wl,-rpath,{dep:libaio}/lib`，只影响构建树，
   安装后 phprt 按 profile 的 `runtime.rpath` 重写。

## 结果

`phprt install greatsql@8.4 --instance greatsql-fedora43` 通过（重链后
`cmake --install` + rpath 重写 + 依赖库收集）。安装树 1.5 GB，state 记录
`installed_version = 8.4.4-5`、deps openssl 3.5.10 / libaio 0.3.113 / ncurses 6.5。

```text
$ .phprt/greatsql-8.4.4-5/bin/mysqld --version
.../bin/mysqld  Ver 8.4.4-5 for Linux on x86_64 (GreatSQL Server)
```

运行时库全部落在安装树里，不设 `LD_LIBRARY_PATH`：

```text
libssl.so.3     => <tree>/bin/../lib/private/libssl.so.3
libaio.so.1     => <tree>/bin/../lib/phprt/libaio.so.1
libncurses.so.6 => <tree>/bin/../lib/phprt/libncurses.so.6
```

`test.sh` 全绿：`--initialize-insecure` 初始化数据目录、socket 启动、
`SELECT VERSION()/@@version_comment`、InnoDB 建表写入读回、`mysqladmin shutdown`。

```text
$ bash tests/ci/history/20261208-0155-greatsql-product/test.sh
OK
```

注意 `libssl` 被 MySQL 自己装到 `lib/private`（STANDALONE 布局的行为），
`lib/phprt` 里也有一份 phprt 收的副本；rpath 先命中 `lib/private`，两份都能用。

