2026-12-12 13:13 GreatSQL rapidjson 切到 managed

测试：`phprt install greatsql@8.4 --dep 'rapidjson=source:managed' --parallel=4`。
装完跑 `test.sh` 校对版本、scheme 往返和“头文件库不进运行库”；把导出的命令
（这次还带着之前持久化的 lz4 managed）再执行一次，返回“方案与本次一致”。

改动：
- 新增 `recipes/upstream/rapidjson.star`、`recipes/dep/rapidjson.star`；纯头文件，
  只装 `include/rapidjson` 和许可证，没有 shared / static 变体。
- `catalog.toml` 加 `[rapidjson] 1.1`。
- `recipes/products/greatsql/8.4.star`：`LINES` 加 rapidjson；`need("rapidjson")`
  支持 managed，configure 用 `-DWITH_RAPIDJSON=system` +
  `-DPATH_TO_RAPIDJSON={dep:rapidjson}/include`。
- `recipes/bundles/greatsql/8.4.toml`：`[deps]` 加 `rapidjson = "1.1"`。
- `tests/dep_source.rs`：rapidjson 三来源断言。
- `docs/manual/GREATSQL.md`、方案里的版本说明同步。

关键问题：
- 第一次用 rapidjson 1.1.0 tag，CMake 配置失败：
  `HAVE_RAPIDJSON_WITH_STD_REGEX - Failed`，报 “System rapidjson lacks some
  fixes required for support of regular expressions”。
- 源码包内置的不是 1.1.0 正式版，而是 master 快照 `06d58b9e`（`extra/RAPIDJSON-README`）；
  正式 1.1.0 缺少 std::regex 修复。
- 改成同一个快照：版本 `1.1.0-06d58b9e`，URL 是
  `https://github.com/Tencent/rapidjson/archive/06d58b9e...tar.gz`。
- 单独用这段头文件跑了 MySQL 的 regex 检查（`-DRAPIDJSON_SCHEMA_USE_STDREGEX=1`），
  返回 0，通过；实际 CMake 配置也通过。

结果：
- `mysqld --version` = GreatSQL Server 8.4.4-5。
- `scheme greatsql@8.4` 输出
  `phprt install greatsql@8.4 --dep lz4=source:managed --dep rapidjson=source:managed`；
  再执行一次返回“方案与本次一致”。
- rapidjson 是头文件库，安装树 `lib/` 里没有对应的 .so。
- `cargo test --workspace`、`clippy -D warnings`、`fmt --check` 全绿。

没测：
- editline / tirpc 的 managed（方案后续阶段）。
- 默认来源没有切换，仍是 bundled。
