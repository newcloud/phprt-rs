2026-12-14 14:46 GreatSQL 在 product-local 布局下的安装

把 `phprt.local.toml` 的 `dependency_layout` 从 `shared-opt` 改成 `product-local`
再装一次（`phprt.toml` 的默认值本来就是 product-local，本地 override 一直在测
非默认路径）。

测试：`phprt install greatsql@8.4 --dep 'libprotobuf=source:managed'
--dep 'tirpc=source:managed' --parallel=4`，装完跑 `test.sh`（215 个文件、
85 个 absl 真实文件、rpath 全是 `$ORIGIN`、`ldd` 无 `not found`）。

发现的问题：
- `artifacts` 在 `product-local` 下是**收库白名单**，不只是构建成功判据。
  `deploy_libs` 只复制 `shared` 变体声明的产物、它们的软链链和指向它们的 SONAME
  别名。第一轮只写了 `lib/libabsl_base.so` / `lib/libprotobuf.so`，装出来的树里
  64 个 absl 和 `libprotobuf-lite.so.24.4.0` 全缺，运行时审计直接失败：
  `bin/mysqld 解析不到 libabsl_*.so.2308.0.0`。
- 修法：abseil shared 产物改成通配 `lib/libabsl_*.so`；libprotobuf shared 加
  `libprotobuf-lite.so` / `libprotoc.so`（mysqld 用 lite，xprotocol 插件用 protoc）。
  `path_exists` / `dep_files` 本来就支持 `*`，只是文档没写、也没有 recipe 用过。
- `docs/design/CONTRACT.md` 补一条：shared 的 `artifacts` 同时是 product-local 的
  收库白名单，必须覆盖该 dep 全部运行时 `.so`；并注明允许 `*` 通配。

结果：
- `lib/phprt`：215 个文件（含软链），85 个 `libabsl_*.so.*` 真实文件、
  `libprotobuf-lite.so.24.4.0`、`libprotobuf.so.24.4.0`、`libprotoc.so.24.4.0`、
  `libtirpc.so.3` 都在。
- `bin/mysqld` rpath `$ORIGIN/../lib/private:$ORIGIN/../lib/phprt`；
  `lib/plugin/group_replication.so` rpath `$ORIGIN/../private:$ORIGIN/../phprt`。
- `ldd bin/mysqld`：protobuf / 65 条 absl 都解析到 `<tree>/lib/phprt`；只有
  `libssl.so.3` / `libcrypto.so.3` 在 `<tree>/lib/private`（OpenSSL 产品自管），
  没有依赖落到 `.phprt/opt`。
- `lib/plugin/*.so` 逐个 `ldd`，没有 `not found`。

没测：
- static 变体；system 来源。
- 切回 shared-opt 后的复用（build_id 只由 dep 决定，产品会按布局重编）。
