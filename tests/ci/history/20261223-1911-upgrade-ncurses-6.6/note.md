2026-12-23 19:11 版本升级步骤 5（新主线）：ncurses 6.6

升级单元：新增 ncurses 6.6 主线（依赖库；影响 PHP readline 经 libedit -> ncurses）。

改动：
- `packages/dep/ncurses/source.toml`
  - 新增 `[versions."6.6"]`：version=6.6，
    url=https://ftp.gnu.org/gnu/ncurses/ncurses-6.6.tar.gz，
    sha256=355b4cbbed880b0381a04c46617b7656e362585d52e9cf84a67e2009b749ff11
    （catalog update --fill-sha256 回填；直连超时，环境代理完成 3.6MB）
  - 旧 6.5 保留。
- PHP Bundle 默认线：
  - `bundles/product/php/php@7.4..8.6.toml`
  - `bundles/product/php/php-full-ext@7.4..8.6.toml`
  - `bundles/product/php/php-zts-embed@8.6.toml`
  - `[deps] ncurses = "6.6"`，旧 6.5 仍在 catalog，可 `--dep ncurses=6.5` 显式选择。
- GreatSQL 暂不修改：`packages/product/greatsql/package.toml` 仍允许 `["6.5"]`，
  `greatsql@8.4` 默认仍 6.5，按升级方案阶段 4 最后处理。
- 新增 `tests/php-ext/readline.php`：扩展加载、readline / readline_add_history /
  readline_list_history / readline_info 函数、历史记录写入与读取、确认后端为 libedit
  （library_version 为 EditLine wrapper）。

代表构建（PHP 8.6.1，临时根 `/tmp/opencode/upgrade-ncurses-8.6`）：
- 先用当前 Bundle 6.5 + `--dep ncurses=6.6` 验证 plan/install 可选新线。
- `install php@8.6 --disable-default-component all --component readline --sapi cli --offline --ui plain --no-refresh`
  约 70 秒；
  state：components 仅 readline；deps.editline = 3.1 / 3.1-20240808；
  deps.ncurses = 6.6 / 6.6；`myphp-8.6 tests/php-ext/readline.php` 通过。
- 旧线可选：`--dep ncurses=6.5` 仍解析到 6.5；GreatSQL 8.4 plan 仍使用 6.5。

多版本动态并发收尾：
- `JOBS=4 tests/ci/php-ext-matrix.sh --isolate --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" readline`
  （共享已构建依赖 opt 目录）8 个系列全部通过，自动执行 readline.php。

--static 收尾：
- `JOBS=4 STATIC=1 KEEP=1 tests/ci/php-ext-matrix.sh --isolate --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" readline`
  （共享静态依赖 opt 目录）8 个系列全部通过。
- 对每个系列确认：`ldd php` 不含 libncurses.so / libedit.so；
  `myphp-<系列> -n tests/php-ext/readline.php` 通过；state.default_static=true，
  deps.ncurses variants=["static"]。

未做：GreatSQL 的 ncurses 6.6 允许线与默认线（阶段 4）、默认组件全量 --static 回归。
