2026-12-12 13:53 GreatSQL tirpc 切到 managed

测试：`phprt install greatsql@8.4 --dep 'tirpc=source:managed' --parallel=4`
（完整构建）。装完跑 `test.sh` 校对版本、scheme 往返和 group_replication
插件的 libtirpc 解析；把导出的命令再执行一次确认方案一致。

改动：
- 新增 `recipes/upstream/libtirpc.star`、`recipes/dep/libtirpc.star`，catalog 加
  `[libtirpc] 1.3`（1.3.5，和源码包内置一致）。
- recipe 关掉 GSSAPI；包名是 libtirpc、槽名是 tirpc，用 `PROVIDES` 声明。
- GreatSQL 的 `need("tirpc")` 支持 managed，configure 只加
  `-DWITH_TIRPC=system`；pkg-config 由 phprt 的 `PKG_CONFIG_PATH` 提供。
- `tests/dep_source.rs` 加三来源断言；`docs/manual/GREATSQL.md` 同步。

遇到的 libtirpc 自身问题：
- 1.3.5 的 `auth_none.c` 还是 K&R 风格，GCC 15 默认 C23 报
  `too many arguments to function 'xdr_opaque_auth'`。recipe 的 configure 里带
  `CFLAGS=-O2 -std=gnu17`，只影响 libtirpc 自己。
- libtirpc 的 `DISTCLEANFILES` 包含 `Makefile.in`，autoconf flow 的
  `make distclean` 会把源树的 Makefile.in 删掉，参数变化后再 configure 报
  `cannot find input file: Makefile.in`。改用 script flow，clean 只跑
  `make clean || true`。
- 第一次失败后源树已经损坏（Makefile.in 被删），删掉工作区重新解压才恢复；
  recipe 改成 script flow 后不会再出现。

结果：
- CMake 的 `pkgcfg_lib_TIRPC_tirpc` =
  `.phprt/opt/libtirpc-c5890227/lib/libtirpc.so`，`TIRPC_LDFLAGS=-L… -ltirpc`。
- `ldd lib/plugin/group_replication.so` 的 `libtirpc.so.3` 来自安装树
  `lib/phprt/`；`mysqld --version` = GreatSQL Server 8.4.4-5。
- `scheme greatsql@8.4` 输出
  `phprt install greatsql@8.4 --dep editline=source:managed --dep lz4=source:managed --dep rapidjson=source:managed --dep tirpc=source:managed`；
  再执行一次返回“方案与本次一致”。
- `cargo test --workspace`、`clippy -D warnings`、`fmt --check` 全绿。

保留的 workaround：
- 产品全局 `CMAKE_C_FLAGS` 里的 `-std=gnu17` 没有删：默认来源仍是 bundled，
  MySQL 自带的 tirpc 还需要它。只有把默认切到 managed，或给 libtirpc 打补丁
  去掉 K&R 原型后才去掉。

没测：
- tirpc 的 system 来源：宿主没有 libtirpc-devel，无法实测。
- 默认来源没有切换，仍是 bundled。
