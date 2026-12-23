2026-12-23 19:44 ZTS 横切验证：标准 php Bundle + 本升级方案修改组件

范围：标准 `php@7.4 ~ 8.6` Bundle（不使用 `php-zts-embed` 变体），`--thread-safety zts`，
`--disable-default-component all`，组件：
`apcu redis sqlite3 pdo_sqlite curl readline`。

命令（见 test.sh）：
- `JOBS=4 THREAD_SAFETY=zts KEEP=1 tests/ci/php-ext-matrix.sh --isolate --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" apcu redis sqlite3 pdo_sqlite curl readline`
- 共享 `/home/z/testphp/build`、`/home/z/testphp/downloads` 和依赖 opt 目录，
  离线 `--offline --no-refresh`。

过程：
- 首轮 8.1～8.6 通过；7.4 / 8.0 的构建和扩展烟测都通过，但 `tests/php-ext/curl.php`
  里硬编码 `libcurl >= 8.24.0` 失败——7.4 / 8.0 按方案保持 7.88 线，这是测试断言
  范围不对。将 curl.php 的最低版本改为 `7.88.0`（具体 8.24 线由升级步骤的 plan/state
  断言覆盖）后重跑。
- 最终 `7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6` 全部通过，自动执行 `tests/php-ext/*.php`。

结果：
- 每个系列 `PHP_ZTS=1`，state.thread_safety = zts；
- 每个系列 components 均含 apcu / redis / sqlite3 / pdo_sqlite / curl / readline；
- state.deps.ncurses = 6.6 / 6.6；state.deps.sqlite = 3.55 / 3.55.0；
- state.deps.libcurl：7.4 / 8.0 = 7.88；8.1～8.6 = 8.24 / 8.24.0；
- 安装树保留在 `/tmp/opencode/zts-matrix/`，日志在同目录 `logs/`。

未做：ZTS `--static` 全量、php-zts-embed 变体（本次按要求不用）。
