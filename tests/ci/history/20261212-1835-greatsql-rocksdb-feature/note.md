2026-12-12 18:35 产品 feature M2：GreatSQL rocksdb

测试 M2 的完整链路：Feature 的 disable / artifacts / verify / desc 字段、未选中时应用
disable、选中时产物并入产品树，以及 GreatSQL rocksdb 的默认关 / 显式开。

用 `plan greatsql@8.4` 和 `plan greatsql@8.4 --feature rocksdb` 对比 configure 与
artifacts，然后完整 `install greatsql@8.4 --feature rocksdb --reinstall`。

结果：
- 默认 plan：`-DWITH_ROCKSDB=OFF`，artifacts 只有 `bin/mysqld`。
- `--feature rocksdb`：只有 `-DWITH_ROCKSDB=ON`，artifacts 增加
  `lib/plugin/ha_rocksdb.so`；完整 install 成功，插件 53 MB，NEEDED 正常。
- 服务能启动，`SHOW ENGINES` 初始没有 ROCKSDB；执行
  `INSTALL PLUGIN rocksdb SONAME 'ha_rocksdb.so'` 后显示 `ROCKSDB YES`。
- `scheme` 输出 `--feature rocksdb`，state 的 `features` 为 `["rocksdb"]`。

没测：router / ndb（M3 / 后续）；组件 feature 的 disable 还没有真实 recipe 用例，
只有单元测试。

可能问题：rocksdb 插件不自动加载，首次使用需要 INSTALL PLUGIN 或
`--plugin-load-add`；这是上游行为，已写进 docs/manual/GREATSQL.md。
