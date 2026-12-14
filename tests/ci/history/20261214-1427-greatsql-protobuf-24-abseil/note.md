2026-12-14 14:27 GreatSQL 的 managed protobuf 换成 24.4 + abseil

上一轮（`20261214-1348-greatsql-protobuf-tirpc-managed`）managed protobuf 选了
21.12，理由是 22 起依赖 abseil、而 phprt 没有 abseil dep。这次按要求改成和官方包 /
源码包一致的 24.4，并新增 abseil 依赖。

测试：`phprt install greatsql@8.4 --dep 'libprotobuf=source:managed'
--dep 'tirpc=source:managed' --reset --parallel=4`（完整构建；state 里还记着 21 线，
所以用 `--reset` 重新解析）。装完跑 `test.sh` 全绿。

改动：
- 新增 `recipes/dep/abseil.star`（cmake，shared/static，按上游默认每个组件一个
  `.so`，`ABSL_ENABLE_INSTALL=ON` + `ABSL_PROPAGATE_CXX_STD=ON`）、
  `recipes/upstream/abseil.star`（git tag，tag 归档地址）。
- `catalog.toml`：`[abseil] "20230802"`（20230802.1），`[libprotobuf]` 从 21 换成
  24（24.4，资产名 22 起改成 `protobuf-24.4.tar.gz`）。sha256 用直连和
  gh-proxy 两个来源各下一份对过。
- `recipes/dep/libprotobuf.star`：`needs = ["abseil"]`、
  `protobuf_ABSL_PROVIDER=package` + `CMAKE_PREFIX_PATH={dep:abseil}`、
  `protobuf_INSTALL=ON`（24 线默认不生成安装规则）。
- `recipes/products/greatsql/8.4.star`：`LINES` 的 `libprotobuf` 换成 24；managed
  分支加三条 config 专用 linker flags：`-DCMAKE_{EXE,SHARED,MODULE}_LINKER_FLAGS_
  RELWITHDEBINFO=-L<protobuf>/lib -L<abseil>/lib`。
- bundle / 测试 / `docs/manual/GREATSQL.md` 同步。

关键问题：
- **`-lprotobuf` / `-labsl_*` 会撞宿主**。MySQL 的 `cmake/protobuf.cmake` 用
  `FIND_LIBRARY_DEPENDENCIES`（ldd）收集传递依赖，只留下库名，交给
  `ext::libprotobuf` 的 `INTERFACE_LINK_LIBRARIES`。宿主装了 protobuf-devel 3.19
  和 abseil 2508，第一次构建就出现两件事：`-lprotobuf` 静默解析到
  `/usr/lib64/libprotobuf.so`（3.19），`-labsl_*` 直接 “找不到”（宿主只有带版本
  的 absl，没有 `libabsl_*.so` 符号链接）。修法是 managed 分支给链接器补
  `-L<protobuf>/lib -L<abseil>/lib`。
- **不能再用通用的 `CMAKE_*_LINKER_FLAGS`**：libaio 已经占用了这三个变量，同一个
  `-D` 写两次只有最后一条生效（plan 里会看到两条同名 `-D`）。改用
  `CMAKE_{EXE,SHARED,MODULE}_LINKER_FLAGS_RELWITHDEBINFO`；recipe 固定
  `BUILD_CONFIG=mysql_release`，对应 `CMAKE_BUILD_TYPE=RelWithDebInfo`。
- **24 线默认不安装**：`option(protobuf_INSTALL ... OFF)`，不写
  `-Dprotobuf_INSTALL=ON` 时 bin/、lib/、.pc 都不落盘。
- abseil 独立构建时 `ABSL_ENABLE_INSTALL` 默认 ON（作为子项目才 OFF），这里显式
  写出来；`ABSL_PROPAGATE_CXX_STD=ON` 让导出的 target 带 C++14 标准要求。
- opt 里的 dep 二进制不带闭包 rpath（protoc 只有 `$ORIGIN/../lib`，icu / libde265
  的二进制更明显），所以 `test.sh` 跑 protoc 时按构建期的做法补
  `LD_LIBRARY_PATH`。这不是本次引入的：icu / libde265 一直是这个状态。

结果：
- `mysqld --version` / `mysql --version` = GreatSQL Server 8.4.4-5。
- `protoc --version` = libprotoc 24.4。
- `ldd bin/mysqld`：`libprotobuf-lite.so.24.4.0` 来自
  `.phprt/opt/libprotobuf-ed999ab9`；65 条 `libabsl_*.so.2308.0.0` 全部来自
  `.phprt/opt/abseil-0b6e5b8f`；没有 `libprotobuf.so.30`（宿主 3.19）。
- 和 bundled 构建对比：bundled 的 mysqld 也是 65 条 absl（`lib/private` 里 85 个
  absl 文件），managed 的 abseil 前缀同样 85 个库，两者的库形状一致。
- `ldd lib/plugin/group_replication.so`：`libtirpc.so.3` 来自
  `.phprt/opt/libtirpc-c5890227`。
- `scheme greatsql@8.4` 输出
  `phprt install greatsql@8.4 --dep libprotobuf=source:managed --dep tirpc=source:managed`。
- `cargo test --workspace -- --include-ignored`、`clippy -D warnings`、`fmt --check`
  全绿。

没测：
- protobuf / abseil 的 system 来源（宿主只有 protobuf-devel 3.19，会被
  `MIN_PROTOBUF_VERSION_REQUIRED` 和消歧挡住）。
- 静态变体（`--static`）：本次只构建 shared。
- 默认来源没切换，仍是 bundled。
