2026-12-12 12:47 GreatSQL lz4 切到 managed

测试：`phprt install greatsql@8.4 --dep 'lz4=source:managed' --parallel=4`
（先完整构建，再用 `--reinstall` 记录方案）。装完跑 `test.sh` 校对版本、
liblz4 解析和 scheme 往返；导出的命令再执行一次，返回“方案与本次一致”。

改动：
- 新增 `recipes/upstream/lz4.star`、`recipes/dep/lz4.star`，`catalog.toml` 加
  `[lz4] 1.10`（1.10.0，sha256 已核对）。
- `recipes/products/greatsql/8.4.star`：`LINES` 加 lz4；`need("lz4")` 支持
  managed，configure 用 `-DWITH_LZ4=system` + `-DLZ4_INCLUDE_DIR` /
  `-DLZ4_SYSTEM_LIBRARY`。不用 `CMAKE_PREFIX_PATH`，避免和 zstd 的同名变量冲突。
- `recipes/bundles/greatsql/8.4.toml`：`[deps]` 加 `lz4 = "1.10"`；默认来源仍是
  `bundled`。
- `docs/manual/GREATSQL.md`：来源表、示例和 CMake 限制同步。
- `tests/dep_source.rs`：lz4 三来源断言；新增显式 managed 的 scheme 导出测试；
  原来 “lz4 不接受 managed” 的拒绝样例改成 protobuf。
- `src/recipe.rs`、`src/marker.rs`：修两个实测暴露的问题——
  1. `apply_dep_specs` 没把 `--dep ... source:...` 写进 `dep_intents`，state 丢来源，
     导致 scheme 解析回默认来源；
  2. `render_scheme` 把 `source:managed` 当成隐含默认省略，bundle 默认不是 managed
     时往返会丢来源。现在显式 source 一律导出。

结果：
- 配置阶段 lz4 managed 被接受，`-DLZ4_INCLUDE_DIR` 指向 `.phprt/opt/lz4-9bebcccb`。
- `mysqld --version` = GreatSQL Server 8.4.4-5。
- `ldd`：`liblz4.so.1` 来自安装树 `lib/phprt/`，不是 `.phprt/opt` 或系统。
- `scheme greatsql@8.4` 输出 `phprt install greatsql@8.4 --dep lz4=source:managed`；
  把这条命令再执行一次，返回“方案与本次一致”。
- `cargo test --workspace`、`clippy -D warnings`、`fmt --check` 全绿。

遇到的问题：
- MySQL 的 `sql/clone_compress.h` 经 `extra/lz4/my_xxhash.h` 引用 `xxhash.h`；
  bundled 模式会把 `extra/lz4/lz4-1.10.0/lib` 加进 include 路径，system 模式只加
  `LZ4_INCLUDE_DIR`。lz4 官方 CMake 不装 `xxhash.h`，recipe 里补了一条
  `install -m 644 lib/xxhash.h {prefix}/include/xxhash.h`。这个头文件必须和
  MySQL 源码包里的 lz4 同版本，所以 GreatSQL 的 lz4 线锁在 1.10。

没测：
- rapidjson / editline / tirpc 的 managed（按方案后续阶段做）。
- 默认来源没有切换，仍是 bundled。
