2026-12-23 16:38 版本升级步骤 2（新主线）：redis 6.4.0

升级单元：新增 redis 6.4 主线，先在 PHP 8.6 验证，再并发收尾全部候选系列。

改动：
- `packages/components/php/redis/source.toml`
  - 新增 `[versions."6.4"]`：version=6.4.0，
    url=https://pecl.php.net/get/redis-6.4.0.tgz，
    sha256=d57629a0f312a0b5e6ff7c8b68c57774c743904682ee0e7ac13a2f050cd1a97a
    （`catalog update --fill-sha256 redis` 直连 PECL 下载 475 KB 回填）
  - 旧 6.3 / 6.3.0 保留。
- `packages/components/php/redis/package.toml`
  - 新增 `[compat."6.4"] series = ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"]`
  - 旧 `[compat."6.3"]` 保留。
- `bundles/product/php/php@7.4..8.6.toml` / `php-full-ext@7.4..8.5.toml`
  - 默认 redis 线改 `6.4`；保留 `[component_options.redis."6.3"] features = ["session"]`，
    同步新增 `[component_options.redis."6.4"] features = ["session"]`。
  - `php@8.6` 的 `[components]` 新增 `redis = "6.4"`；默认组件集合不变。
- 更新 `src/package.rs` 的 `php_85_external_components_and_deps_match_index_contract`：
  旧 5.1 / 6.3 线仍断言不兼容 8.6，新 5.2 / 6.4 线断言包含 8.6。
- 新增 `tests/php-ext/redis.php`：检查扩展加载、6.4+ 版本、Redis / RedisException /
  RedisCluster 类、SERIALIZER_PHP/JSON 常量、核心方法、未连接对象默认 serializer，
  以及 session feature 编译进来的 `redis.session.locking_enabled` 配置；不连真实服务。

代表构建（PHP 8.6.1，临时根 `/tmp/opencode/upgrade-redis-8.6`，共享下载/构建目录）：
- `cargo run -- ... install php@8.6 --disable-default-component all --component redis --sapi cli --offline --ui plain --no-refresh`
- 约 42 秒；selected `redis=6.4.0`，features=["session"]，依赖闭包带入 PHP 组件 `session`；
  configure 含 `--enable-redis-session`。
- state：components 仅 redis，line=6.4，version=6.4.0，installed=true。
- `myphp-8.6 tests/php-ext/redis.php` 通过；`--ri redis` 显示 Redis Version 6.4.0 和
  redis.session.* 配置。

多版本并发收尾：
- 对 `7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6` 分别执行隔离最小构建
  `install php@<系列> --disable-default-component all --component redis --sapi cli --offline --ui plain --no-refresh`
  并运行 `tests/php-ext/redis.php` + state 断言，共享 `/home/z/testphp/downloads`、
  `/home/z/testphp/build`；用 `taskset` 分核并发（每系列 4 核）。
- 结果：8 个系列全部通过；`8.4` 首次并发失败与 redis 无关：
  `strip /home/z/testphp/build/tools/patchelf-0.19.3/bin/patchelf 失败 ... 文本文件忙`，
  单独重跑通过。
- 结论：所有候选系列均有实测通过记录；compat 6.4 保留全部 8 系列，默认 Bundle 线生效。
- 未做：`--static`、完整默认 SAPI（本次仅 `--sapi cli`）、真实 Redis 服务（本测试只做
  无连接对象/常量/配置检查）、`php-full-ext@8.6` 是否恢复 redis 仍待方案评估。
