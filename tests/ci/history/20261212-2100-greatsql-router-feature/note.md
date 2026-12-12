2026-12-12 21:00 产品 feature M3：GreatSQL router

测试 M3 的 router 开关：基础 configure 不再固定 `-DWITH_ROUTER=OFF`，未选中时由
feature 的 `disable` 生成；选中时追加 `-DWITH_ROUTER=ON`，artifacts 增加
`bin/mysqlrouter` / `bin/mysqlrouter_keyring`，安装后执行
`bin/mysqlrouter --version`。同时验证 router 自己的 `lib/mysqlrouter/` 目录在
product-local 布局下的 rpath。

脚本：
- `test.sh` 默认只跑 `plan` / `scheme`：默认 OFF、`--feature router`、两个一起开、
  state v9 的 scheme 往返。设置 `GREATSQL_TREE` 时额外检查安装树里的二进制、
  rpath 和 `ldd`。
- 完整构建：`phprt install greatsql@8.4 --feature '...,router' --reinstall`
  （state 已有 `...,rocksdb`，CLI 只追加 router），`--parallel 4`。

结果：
- 默认 plan：configure 有 `-DWITH_ROUTER=OFF`，artifacts 只有 `bin/mysqld`。
- `--feature router`：features 只有 `router`，configure 只有 `-DWITH_ROUTER=ON`
  （rocksdb 仍是 OFF），artifacts 增加 `bin/mysqlrouter` 和
  `bin/mysqlrouter_keyring`。
- 两个一起开：features 为 `rocksdb,router`，两个 `-DWITH_*` 都是 ON，artifacts
  同时有 `lib/plugin/ha_rocksdb.so` 和两个 router 入口。
- 完整 install 成功；state v9 的 `features` 为 `["...","rocksdb","router"]`，
  `scheme` 输出 `--feature '...,rocksdb,router'`。
- 安装树：`bin/mysqlrouter`（3.3 MB）、`bin/mysqlrouter_keyring`（7.9 MB）、
  `lib/mysqlrouter/*.so` 插件和 `lib/mysqlrouter/private/*.so*` 私有库。
- `bin/mysqlrouter --version` 输出
  `MySQL Router  Ver 8.4.4-5 for Linux on x86_64 (GreatSQL)`，安装后的 verify
  自动执行这一步。
- rpath：`bin/mysqlrouter` 为
  `$ORIGIN/../lib/private:$ORIGIN/../lib/phprt:$ORIGIN/../lib/mysqlrouter/private`；
  插件为 `$ORIGIN:$ORIGIN/private:$ORIGIN/../private:$ORIGIN/../phprt`；
  私有库为 `$ORIGIN:$ORIGIN/../../private:$ORIGIN/../../phprt`。
- `ldd` 检查 `bin/mysqlrouter`、`bin/mysqlrouter_keyring`、所有插件和私有库，
  没有 `not found`；router 私有库和 OpenSSL 都解析到安装树。

过程中发现的问题：
- 上游给 bin/ 和 lib/ 的所有 target 写同一串 `$ORIGIN` 路径，从
  `lib/mysqlrouter/private` 出发找不到 `lib/private` 里的 OpenSSL。profile 的
  `runtime.rpath` 因此补了 router 专用三条 glob。
- 第一条补丁漏了插件目录自己：`rest_connection_pool.so` 等按 SONAME 依赖
  `rest_api.so`，`ldd` 报 `not found`。插件 rpath 加上 `$ORIGIN` 后消失。

没测：
- NDB（M5 / 后续）；
- 不选 router 的完整构建：默认 plan 已确认只有 `-DWITH_ROUTER=OFF`，按约定
  不做无意义的重编；
- router 的配置文件、运行时插件加载和实际路由（属于 Router 使用，不是 feature
  选择层）。
