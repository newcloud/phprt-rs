2026-12-20 G0：声明收口、opentelemetry 8.0 复核、外部扩展 static/shared 双模式与依赖默认线复核。

阶段 1 源码分析见同目录 `analysis.md`。

本轮变更：
- `bundles/product/php/php@7.4.toml` 补齐 `apcu`、`igbinary`、`msgpack`、`yaml`、
  `memcached`、`imagick`、`redis`、`rdkafka` 8 条默认线；新增 plan 回归
  `tests/static_plan.rs::php_default_bundles_declare_every_external_compat_line`
  检查 7.4～8.6 顶层线与 compat 一致。
- `opentelemetry` 8.0 实测通过，保留 compat 8.0～8.6；新增回归
  `opentelemetry_8_0_plan_and_7_4_rejected`。
- 29 个外部扩展（`packages/components/php/*`）全部补 `static` / `shared` 双模式声明；
  static fold 必需的 prepare 补丁见 `analysis.md`（dio/xdebug/spx/xhprof/imagick/
  pcov/rdkafka）。
- 框架前置能力：
  - `product(prepare = [...])`（`packages/defs.star`、`src/recipe.rs`、`src/build.rs`）；
  - 外部 fold 组件源码先清理上次 shared 的 phpize 产物、跑 prepare 后复制到产品源码树的
    `bundled_path`，并写 `.phprt-fold-external` 标记；
  - fold 外部组件的 `tools` 解析到产品节点；
  - PHP 各系列 `_profile.star` 加 `EXT_FOLD_PREPARE`，检测到标记时执行
    `./buildconf --force` 重新扫描 `ext/`。
- `packages/dep/librdkafka` 增加 `--disable-lz4-ext`，改用内置 lz4，避免静态归档引用
  未声明的宿主 liblz4。
- 文档：`docs/design/CONTRACT.md`、`ADD-RECIPE.md`、`PRODUCT.md`、`docs/manual/PHP.md`
  同步外部扩展双模式、产品 prepare 与 fold 外部组件源码复制规则。

阶段 2 补充（验证中发现并修复）：
- `dio` 0.2（7.4）在 `php7/` 下，按布局复制 `php7/php_dio.h`；`ev` 1.1（7.4）in-tree
  configure 的 `php_version.h` 检测缺 `-I$abs_srcdir/main`，同时复制 `php7/php_ev.h`；
- `rdkafka` 静态 fold：保留 `$LDFLAGS` 的 `-L` 全局依赖路径；`rdkafka.c` 顶部在
  `php.h` 之前看不到 `HAS_RD_KAFKA_TRANSACTIONS`，改为无条件包含
  `kafka_error_exception.h` 并去掉其守卫；
- `xdebug` 3.1 的 `xdebug_zend_startup` 在 static 下直接返回 SUCCESS，避免模块重复
  注册；
- `swoole` 4.8 bundled nghttp2 放进 `PHP_HTTP2=yes` 条件里；4.8 / 5.1 默认探测
  brotli 时 swoole.so 会带 `libbrotlienc.so.1` / `libbrotlidec.so.1` 的 `DT_NEEDED`
  （由 PHP 进程加载，recipe 不声明 libbrotli），新增组件级 `runtime_ignore`（SONAME ->
  理由）白名单，只在 4.8 / 5.1 版本线跳过运行时审计告警；复制 / ldd / RPATH 检查不变；
- `spx` prepare 把 `PHP_ARG_ENABLE(SPX-DEV)` 改成小写后 audit 能解析
  `--enable-spx-dev`，补入 ignored。

验证结果：
- `php@7.4`～`php@8.6` 默认 shared 矩阵（非变体 bundle，不含用 ZTS 单独测的
  parallel）全部通过：`ALL PASS: 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6`（7.4 19 个外部
  组件、8.0～8.1 22 个、8.2～8.5 26 个、8.6 12 个）；加 `runtime_ignore` 后重跑
  7.4 / 8.0 也通过且安装日志 0 条“警告”。
- `STATIC=1` 非变体 bundle 静态路径 7.4～8.6 全部通过：7.4 / 8.0～8.4 / 8.6 一次
  矩阵 `ALL PASS`，8.5 单版本先跑 `ALL PASS: 8.5`；`php -n -m` 可见折叠的 xdebug /
  redis / swoole / imagick / rdkafka 等模块，xdebug 在 `[Zend Modules]`。
- `parallel`：`THREAD_SAFETY=zts` 在 `php@8.6` 上 shared / static 双模式均
  `ALL PASS: 8.6`；shared 产出 `parallel.so` 并加载，static 的 `myphp-8.6 -n -m`
  可见内置 `parallel`。
- 依赖备选线 plan 抽查：`php@8.6 pgsql --dep libpq=19`→19.0（默认 18.7）、
  `php@8.6 intl --dep icu=78.3`→78.3（默认 79.1）、`php@8.5 openssl --dep openssl=4.0`
  →4.0.4；libxml2 按系列默认 2.11（7.4/8.0）/ 2.15（8.1～8.6），默认线选择依据见
  `analysis.md` §4。
- `opentelemetry` PHP 8.0.30 实测编译 / 加载 / `--ri` 通过；7.4 plan 拒绝。
- `audit php@8.6` 通过；`audit php@8.5` 仅剩预存 `parallel` 未解压提示（本批新组件
  上游选项均已处置，含 spx `--enable-spx-dev`）。
- `cargo test --workspace` 通过；`cargo test -q --test static_plan --test php_74_package
  --test php_85_package --test php_86_package --test check_bundles` 通过；
  `cargo fmt --all -- --check`、`git diff --check`、`scripts/check-bundles.py`、
  `scripts/check-docs.py check` 通过。

验证脚本：同目录 `test.sh`（默认 shared 与 `STATIC=1` 全系列矩阵 + parallel ZTS
shared/static）。

没测：
- `php-full-ext@8.6` 的专项构建（按规则只测非变体 bundle）；
- 8.6 上仍未适配的外围扩展（G1 等上游稳定版，不引入预发布线）。
