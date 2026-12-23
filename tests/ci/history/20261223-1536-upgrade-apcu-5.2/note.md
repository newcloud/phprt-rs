2026-12-23 15:36 版本升级步骤 1（新主线）：apcu 5.2.0 / PHP 8.6

升级单元：新增 apcu 5.2 主线，先在 PHP 8.6 验证兼容性。

改动：
- `packages/components/php/apcu/source.toml`
  - 新增 `[versions."5.2"]`：version=5.2.0，
    url=https://pecl.php.net/get/apcu-5.2.0.tgz，
    sha256=3ee4330c8405c30f2befa8af0824d634cd8a08abf0393f999a56d2e44069281b
    （`catalog update --fill-sha256 apcu` 回填）
  - 旧 5.1 / 5.1.28 保留。
- `packages/components/php/apcu/package.toml`
  - 新增 `[compat."5.2"] series = ["8.6"]`（先按单系列验证；其他系列待批量矩阵）
  - 旧 `[compat."5.1"]` 保留。
- `bundles/product/php/php@8.6.toml`
  - `[components]` 新增 `apcu = "5.2"`；其余组件/依赖行保持，php@8.6 默认组件集合不变。

执行：
- `cargo run -- catalog update --fill-sha256 apcu`
  - 直连 PECL 成功，无更新 5.1 / 5.2 后回填 5.2.0 sha256；
    旧 5.1.28 保留。
- 单组件最小构建（临时根 `/tmp/opencode/upgrade-apcu-8.6`，共享下载/构建目录）：
  `cargo run -- --root "$DEV_ROOT" --resources <repo> --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build --parallel 4 install php@8.6 --disable-default-component all --component apcu --sapi cli --offline --ui plain --no-refresh`
  - 为缩短开发构建耗时使用 `--sapi cli`（默认 8.6 还带 fpm/embed）。
  - 结果：PHP 8.6.1 + apcu 5.2.0 构建成功，约 75 秒。
  - state：components 仅 `apcu`，line=5.2，version=5.2.0，installed=true。
  - 运行验证：`myphp-8.6 -m` 含 `apcu`；`extension_loaded("apcu")=true`，
    `phpversion("apcu")="5.2.0"`，`apcu_store("k","v")=true`，
    `apcu_fetch("k")="v"`。
  - 新增组件功能测试 `tests/php-ext/apcu.php`，通过入口运行通过：
    覆盖扩展加载、版本、`apcu_clear_cache` / `apcu_store` / `apcu_fetch`、
    已有 key 上 `apcu_add` 失败、`apcu_inc` / `apcu_dec`、`apcu_delete`、
    `apcu_cache_info`、`apcu_sma_info`。
  - 日志：`/home/z/testphp/build/logs/product-php-8.6.1.log`、
    `/home/z/testphp/build/logs/component-apcu-5.2.0.log`。

流程观察与修订：
- 新主线流程已实际跑通：`source.toml` 新建线 + `sha256=""` →
  `catalog update --fill-sha256` 回填 → `package.toml` 加 compat/允许线 →
  Bundle 默认线 → `--disable-default-component all --component` 最小构建。
- PECL 直连下载很快（96 KB），不需要代理；之前 libsodium 直连慢是站点差异，
  流程仍保持“先直连，慢再走环境代理”。
- 为单组件开发验证可加 `--sapi cli`，减少不相关 SAPI 构建；默认 8.6 完整 SAPI
  覆盖留到批量验收。
- 新增 compat 先只写本次实测的 `8.6`；待确认其他系列后再扩 compat，避免未测先声明。
- 未做：PHP 7.4～8.5 与 php-full-ext / 其他 Bundle、shared/static（apcu 默认
  external shared 已测）、`--static`、旧线显式可选 plan 回归；留待下一步/批量。

## 多版本并发收尾（同日补跑）

候选矩阵：`7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6`。

执行方式：
- 使用 `tests/ci/php-ext-matrix.sh` 分 4 组并发（`taskset` 每组 6 核，避免同时起太多
  `make`），共享 `BUILD_DIR=/home/z/testphp/build`、`DOWNLOAD_DIR=/home/z/testphp/downloads`，
  离线、`--component apcu`：
  - 组 1：`7.4 8.0` → 通过
  - 组 2：`8.1 8.2` → `8.1` 通过；`8.2` 的默认组件全量构建过慢，终止后改用隔离最小构建
  - 组 3：`8.3 8.4` → 通过
  - 组 4：`8.5 8.6` → `8.5` 通过；`8.6` 的默认组件全量构建过慢，终止后改用隔离最小构建
- `8.2` / `8.6` 最小隔离构建（`--disable-default-component all --component apcu --sapi cli`）
  + `tests/php-ext/apcu.php` 均通过；`8.6` 为步骤 1 的首次构建，`8.2` 为本次补跑。

结果：所有候选系列 `7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6` 均通过。

改动收尾：
- `packages/components/php/apcu/package.toml`：`[compat."5.2"] series` 更新为
  `["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"]`。
- `bundles/product/php/php@7.4..8.6.toml`：`[components] apcu = "5.2"`。
- `bundles/product/php/php-full-ext@7.4..8.5.toml`：`[components] apcu = "5.2"`。
- `php-full-ext@8.6` 是否恢复 apcu 默认扩展仍按升级方案待评估；`php@8.6` 默认组件
  集合不变。

流程观察：
- `tests/ci/php-ext-matrix.sh` 目前是**按系列串行**且安装默认 Bundle 全部组件（不会
  自动带 `--disable-default-component all`）；对 8.2 / 8.6 这类默认组件多的系列，
  并发跑全量太慢。当前用“分组合并发 `--series` + taskset + 8.2/8.6 改用隔离最小
  构建”完成收尾。
- 后续应给 `tests/ci/php-ext-matrix.sh` 补内置 `JOBS` 并发和隔离选项（或在矩阵
  脚本里支持 `--disable-default-component all` / 指定组件测试），避免每次都靠外部
  并发包装。
