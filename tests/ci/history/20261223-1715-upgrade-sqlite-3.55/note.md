2026-12-23 17:15 版本升级步骤 3（新主线）：sqlite 3.55.0

升级单元：新增 sqlite 3.55 主线（依赖库），涉及 PHP sqlite3 / pdo_sqlite 两个组件。

改动：
- `packages/dep/sqlite/source.toml`
  - 新增 `[versions."3.55"]`：version=3.55.0，
    url=https://www.sqlite.org/2026/sqlite-autoconf-3550000.tar.gz，
    sha256=1d9c4569215c99f8e8e1c4a8aa405a89105de45bb1ce010a6bfba9dfa74049e8
    （catalog update --fill-sha256 sqlite 回填；直连下载 >60s 未完成，环境代理下载 3.3MB 完成）
  - 旧 3.54 / 3.54.1 保留。
- `packages/product/php-7.4..8.6/package.toml`
  - `[components.pdo_sqlite.deps]` / `[components.sqlite3.deps]` 的
    `sqlite` 允许线改为 `["3.54", "3.55"]`，旧线保留。
- `bundles/product/php/php@7.4..8.6.toml`、`php-full-ext@7.4..8.6.toml`、
  `php-zts-embed@8.6.toml`
  - `[deps] sqlite = "3.55"`（原先只有 full-ext 写 3.54；default / zts 因只有一条
    允许线未写默认列表项，新增第二条后显式补默认线）。
  - 保留各 Bundle 已有 sqlite3 / pdo_sqlite 的 `column_metadata` feature 选项。
- 新增 `tests/php-ext/sqlite3.php`：SQLite3 扩展加载、SQLite 版本 >=3.55.0、
  `ENABLE_COLUMN_METADATA` 编译选项、内存库建表/插入/查询。
- 新增 `tests/php-ext/pdo_sqlite.php`：pdo_sqlite 加载、PDO sqlite driver、
  内存库 prepare/execute/查询、`getColumnMeta` 的 origin table 检查。

代表构建（PHP 8.6.1，临时根 `/tmp/opencode/upgrade-sqlite-8.6`，共享下载/构建目录）：
- `install php@8.6 --disable-default-component all --component 'sqlite3,pdo_sqlite' --sapi cli --offline --ui plain --no-refresh`
- 约 108 秒（sqlite 3.55 依赖共享构建 + PHP 8.6 重建）。
- state：components = pdo_sqlite, sqlite3；deps.sqlite line=3.55、version=3.55.0。
- `myphp-8.6 tests/php-ext/sqlite3.php` / `pdo_sqlite.php` 通过；
  `SQLite3::version()` = 3.55.0 / 3055000，PDO drivers = ["sqlite"]。
- 旧线显式可选：`plan php@8.6 ... --dep sqlite=3.54` 解析到 3.54.1，通过。

多版本并发收尾：
- 对 `7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6` 并发（`taskset` 4 组 × 6 核，组内 2 个系列串行）
  执行隔离最小构建 `--disable-default-component all --component 'sqlite3,pdo_sqlite' --sapi cli`
  + 两个 PHP 扩展测试 + state 断言。
- 8 个系列全部通过，结果日志 `/tmp/opencode/sqlite-matrix/`。
- 未做：`--static`、完整默认 SAPI、nginx / GreatSQL 的 sqlite 影响（默认 Bundle 已更新，
  待后续阶段回归）。

流程观察：
- 依赖库新线除了 source.toml，还要同时补产品 package 的两个组件 deps 允许线，以及
  所有使用该依赖的产品/变体 Bundle 默认线；原先“只有一条允许线所以未写默认项”的
  Bundle 要补显式默认线，否则出现两个候选会自动选线报错。
- sqlite.org 直连下载 3.3 MB 超 60 秒，环境代理很快完成；继续遵循直连优先、慢再代理。

## --static 测试（同日补跑）

对所有 8 个 PHP 系列并发执行隔离最小静态构建：

```bash
install php@<系列> --disable-default-component all \
  --component 'sqlite3,pdo_sqlite' --sapi cli --static --offline --ui plain --no-refresh
```

- 4 组 × 6 核（`taskset`），组内 2 个系列串行；共享 `--download-dir` / `--build-dir`。
- 每个系列检查：
  - 构建成功，`state.default_static = true`；
  - `deps.sqlite` 为 `3.55 / 3.55.0` 且 `variants = ["static"]`；
  - `ldd` 确认 `php` 不动态链接 `libsqlite3.so`；
  - `myphp-<系列> -n tests/php-ext/sqlite3.php` 和 `pdo_sqlite.php` 通过（`-n` 不加载
    ini/conf.d，证明扩展已静态编入）。
- 结果：`7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6` 全部通过；日志 `/tmp/opencode/sqlite-static/`。
- 未做：默认组件全量的 `tests/ci/php-reset-install.sh` 静态回归（最终批量阶段再做）。
