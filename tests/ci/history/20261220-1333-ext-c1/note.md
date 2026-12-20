2026-12-20 13:33 static-php-cli 参考 C1：7 个无新增依赖的外部扩展。

阶段 1 源码分析与版本边界：
- 详细来源、sha256、configure 选项和 static-php-cli 参考处理见同目录
  `analysis.md`，本批无新增 `packages/dep`。
- `inotify` 3.0.1：PECL 源码根目录有 `config.m4`，`--enable-inotify`；
  仅 Linux，recipe 声明 `PLATFORM = 'cfg(target_os = "linux")'`，7.4～8.6。
- `dio`：`0.2` 线 0.2.2 给 PHP 7.4（`php7/` 布局），`0.3` 线 0.3.0 给 8.0～8.6
  （`src/` 布局）；static-php-cli 的 shared 头文件复制在实测中不需要。
- `ev`：`1.1` 线 1.1.5 给 7.4，`1.3` 线 1.3.1 给 8.0～8.6；自带 libev，复用默认
  bundle 的 `sockets`；`--enable-ev-debug` 记 ignored。
- `excimer` 1.2.8：GitHub tag 归档，`--enable-excimer`；源码同时覆盖 PHP 7.2+ 与
  8.6；static-php-cli 在 shared 去掉 `-lphp` 的补丁 phprt 不需要。
- `deepclone` 0.8.14：GitHub tag 归档，`--enable-deepclone`；上游 package.xml /
  composer.json 要求 PHP >= 8.2，只对 8.2～8.6 写 compat 和 bundle 顶层线。
- `spx` 0.4.22：GitHub tag 归档，`--enable-spx` + `--with-zlib-dir={dep:zlib}`，复用
  既有 `zlib` 依赖槽（允许 1.3）；`--with-spx-assets-dir` 记 ignored；
  `--enable-spx-dev` 因 audit 将上游宏名解析为 `SPX-DEV` 而跳过，不写入 ignored；
  上游明确支持 PHP 5.4～8.5（`<8.6.0`），不写入 8.6 compat、bundle 和 full-ext。
- `xhprof` 2.3.10：PECL 包源码与 `config.m4` 位于 `extension/` 子目录；recipe 用
  幂等 `prepare = ["test -f config.m4 || cp -R extension/. ."]` 复制到根目录；
  static-php-cli 的 `php_pcre.h` 查找补丁在 shared 实测中不需要；7.4～8.6。

阶段 2 落点：
- 新增 `packages/components/php/{inotify,dio,ev,excimer,deepclone,spx,xhprof}/`，
  每个含 `package.toml`、`source.toml`、`<名>.star`，modes 均为 shared；
- `bundles/product/php/php@7.4.toml`～`php@8.6.toml` 顶层加入各系列支持的默认线；
- `php-full-ext@8.6.toml`、`php-zts-embed@8.6.toml` 顶层加入 8.6 支持的 6 个扩展
  （不含 spx）；`php-full-ext@8.6` 默认组件加入 `inotify`、`ev`、`excimer`、
  `deepclone`、`dio`、`xhprof`；
- `tests/ci/php-ext-matrix.sh` 增加 7 个扩展的功能烟测；
- `tests/static_plan.rs` 新增 C1 全系列 plan 回归；`tests/php_74_package.rs` 外部组件
  计数 16→22；`tests/php_85_package.rs`、`tests/php_86_package.rs` 增加组件/选项断言。

验证结果：
- PHP 8.5 单版本集成：临时根一次 install 编入全部 7 个组件，`php -m`、shared
  `.so` / `etc/conf.d/20-*.ini` 与功能烟测通过（`8.5.14 smoke OK`）：
  `inotify_init`、`dio_open` / `dio_write`、`EvLoop`、`ExcimerTimer`、
  `deepclone_to_array` / `deepclone_from_array`、`spx_profiler_start`、
  `xhprof_enable` / `xhprof_disable`；
- 统一多版本矩阵 `OFFLINE=1 tests/ci/history/20261220-1333-ext-c1/test.sh` 通过：
  `ALL PASS: 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6`（7.4～8.1 每系列 6 个组件，
  8.2～8.5 每系列 7 个，8.6 为 6 个不含 spx）；
- 非变体 `php@<系列>` bundle 的 `--static` 路径（`STATIC=1`）矩阵同样通过全部 8 个
  系列：`ALL PASS: 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6`（产品默认组件与内置组件 fold，
  依赖库使用 static 变体；C1 外部扩展仍按 shared 链接；不测 `php-full-ext@8.6`）；
- 兼容边界：`plan php@7.4 --component deepclone`、`plan php@8.1 --component deepclone`、
  `plan php@8.6 --component spx` 均在求解前报未知组件；
- `audit php@8.5` / `audit php@8.6`：本批新组件上游选项全部处置，仅余预存未解压
  组件提示；
- `cargo test -q --test static_plan --test php_74_package --test php_85_package
  --test php_86_package`、`cargo fmt --all -- --check`、`git diff --check`、
  `scripts/check-bundles.py`、`scripts/check-docs.py check` 通过；
- `php-full-ext@8.6` / `php-zts-embed@8.6` plan 通过（full-ext 默认 53 个扩展：
  38 内置 + 15 外部）。

没测：
- `php-full-ext@8.6` 的 `--static` 安装路径（本批只测非变体 `php@<系列>` bundle）；
- PHP 8.6 上显式选择 `spx` 被组件可见性拒绝，未尝试绕过 compat 强制编译；
- 7.4～8.1 上 `deepclone` 上游最低 PHP 8.2，未尝试强制编译；
- 本批外部扩展仅完成 shared 构建；未为 static fold 构建这些外部扩展。
