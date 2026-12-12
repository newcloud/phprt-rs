2026-12-12 12:07 GreatSQL 默认 managed 依赖的 CMake 映射

测试：`phprt install greatsql@8.4 --parallel=4 --reset`（完整构建），装完用
`test.sh` 校对版本、运行库解析和 scheme 往返。

目标：bundle 把 zlib / zstd / icu / libcurl 默认设为 managed 后，MySQL 的 CMake
配置报 `WITH_ZLIB must be bundled or system`。

改动：
- `recipes/products/greatsql/8.4.star`：zlib / zstd 的 managed 改成
  `-DWITH_ZLIB=system -DZLIB_ROOT={dep:zlib}`、
  `-DWITH_ZSTD=system -DCMAKE_PREFIX_PATH={dep:zstd}`。
  MySQL 的这两个 CMake 模块只认 bundled / system；ICU / libcurl / OpenSSL
  的模块接受路径，写法不变。
- `tests/dep_source.rs`、`tests/static_plan.rs`：默认来源从 bundled 改成 managed，
  断言同步；zlib 切换要连带 libcurl（managed 消费边约束）。
- `docs/manual/GREATSQL.md`：默认来源、运行库收集范围、这段 CMake 限制。

结果：
- 配置通过，`CONFIG_CLIENT_LIBS -lz -lzstd …`，zlib / zstd 从 `.phprt/opt` 找到。
- `mysqld --version` = GreatSQL Server 8.4.4-5。
- `ldd`：libz / libzstd / libicuuc 来自安装树 `lib/phprt/`，libssl 来自
  `lib/private/`（产品自管），没有指到 `.phprt/opt` 或系统。
- `scheme greatsql@8.4` 输出 `phprt install greatsql@8.4`（全是 bundle 默认）。
- `cargo test --workspace`、`clippy -D warnings`、`fmt --check` 全绿。

没测：
- `--dep 'icu=source:system'` 之类的真实构建，只验证到 plan / configure 参数。
- 构建用了 `--parallel=4`；phprt 默认是 CPU 数 - 1（这台 24 → 23），
  MySQL 在 31G 内存的机器上不建议用默认值。

可能问题：
- 第一次失败留下的 `.phprt/greatsql-8.4.4-5-backup-2026-12-12-1150` 还在，可手工删。
- `docs/plan/统一 Spec DSL 重构开发计划.md` 仍是未追踪草稿，内容已被归档方案覆盖。
