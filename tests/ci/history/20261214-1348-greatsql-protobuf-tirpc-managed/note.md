2026-12-14 13:48 GreatSQL protobuf / tirpc 切到 managed

测试：`phprt install greatsql@8.4 --dep 'libprotobuf=source:managed'
--dep 'tirpc=source:managed' --reinstall --parallel=4`（完整构建）。装完跑
`test.sh`：版本、scheme 往返、mysqld 的 libprotobuf、group_replication 的
libtirpc 都解析到 `.phprt/opt/`。

改动：
- 新增 `recipes/upstream/libprotobuf.star`、`recipes/dep/libprotobuf.star`，
  `catalog.toml` 加 `[libprotobuf] 21`（21.12，sha256 两个镜像对过）。
- `recipes/products/greatsql/8.4.star`：`LINES` 加 `libprotobuf`；
  `need("libprotobuf")` 支持 managed，configure 用 `-DWITH_PROTOBUF=system` +
  `-DProtobuf_INCLUDE_DIR` / `-DProtobuf_LIBRARY` / `-DProtobuf_LITE_LIBRARY` /
  `-DProtobuf_PROTOC_LIBRARY` / `-DProtobuf_PROTOC_EXECUTABLE`；tirpc 的 managed
  改回启用（`-DWITH_TIRPC=system`，走 pkg-config）。
- `recipes/bundles/greatsql/8.4.toml`：`[deps]` 加 `libprotobuf = "21"`；
  默认来源仍是 bundled。
- `tests/dep_source.rs`：新增 protobuf 三来源断言；“不接受 managed”的拒绝样例
  从 protobuf 换成 openssl + bundled。
- `docs/manual/GREATSQL.md`：来源表、示例、CMake 限制同步。

关键问题：
- 槽名不能叫 `protobuf`。`protobuf` 已经是 PHP 扩展的组件名（catalog 的
  `[protobuf]` 段是 PECL 包）：
  1. 依赖包叫 `protobuf` 时 `component_meta()` 先命中 dep，`bundles/defaults.toml`
     的组件线 `protobuf = "5.36"` 直接报“是内置组件，没有自己的版本线”；
  2. 依赖包叫别的名字、只声明 `PROVIDES` 填 `protobuf` 槽时，选线阶段会先拿同名
     组件的 `LINES`（5.36）过滤槽，产品的 21 线被清空，报“可用：无”。
  所以包名和槽都叫 `libprotobuf`（和 `libcurl` 一样带 lib 前缀）。PHP 扩展的
  5.36 线不受影响。
- 21.12 是 protobuf 22 之前最后一条不依赖 abseil 的线；MySQL 的
  `MIN_PROTOBUF_VERSION_REQUIRED` 是 3.5.0，21.12 满足。GCC 15 直接编得过，
  不需要补 `<cstdint>`。
- MySQL 的 `cmake/protobuf.cmake` 只认 bundled / system，system 走
  `FIND_PACKAGE(Protobuf)`；CMake 4.3 的 FindProtobuf 以 `Protobuf_*` 为主名，
  显式写这五个缓存变量后不再搜索，也不会先撞上宿主那份。
- dep 是 cmake flow 时不写 `ignored`：校验只接受 `--enable-*` / `--with-*` 形式的
  选项名，CMake 变量名会直接报错。protobuf 的开关处置写在 recipe 注释里。

结果：
- `mysqld --version` / `mysql --version` = GreatSQL Server 8.4.4-5。
- `ldd bin/mysqld`：`libprotobuf-lite.so.32` 来自 `.phprt/opt/libprotobuf-66c1b603`；
  `ldd lib/plugin/group_replication.so`：`libtirpc.so.3` 来自
  `.phprt/opt/libtirpc-c5890227`。
- `scheme greatsql@8.4` 输出
  `phprt install greatsql@8.4 --dep libprotobuf=source:managed --dep tirpc=source:managed`；
  再执行一次没有重新编译（“编译完成: 0 个”）。
- `cargo test --workspace`、`clippy -D warnings`、`fmt --check` 全绿。

没测：
- protobuf 的 system 来源：宿主没有 protobuf-devel。
- 静态变体（`--static`）：本次只构建 shared。
- 默认来源没有切换，仍是 bundled。
