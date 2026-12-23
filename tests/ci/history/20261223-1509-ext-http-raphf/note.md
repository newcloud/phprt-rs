2026-12-23 PECL http / raphf 接入验证记录

阶段 1 源码分析见同目录 `analysis.md`。

阶段 2 改动：
- 新增 `packages/components/php/raphf/`（2.0.2，compat 7.4～8.6）和
  `packages/components/php/http/`（4.3.1，compat 8.0～8.6）；
- `raphf` recipe 的 `prepare`：PHP 8.6 兼容宏（`ZEND_RESULT_CODE`、`zval_dtor`、
  `XtOffsetOf`）、发布 `php_raphf_api.h`、移除 `Makefile.frag` clean 钩子、展平
  `config0.m4`；
- `http` recipe 的 `prepare`：`config9.m4` 绝对 m4 路径并展平、发布 `src/*.h`；
  PHP 8.6 兼容转换 `ai_user_handler` 为 `zend_arg_info`、补 stream filter ops/alloc
  和 bool 工厂签名、映射 `_php_stream_read` / `_php_stream_write`；`env` 设置
  `PECL_cv_HAVE_EXT_raphf=yes`。`needs` 含 `component("raphf")`、`libcurl`、`zlib`、
  `libbrotli`，可选库显式 `--without-http-*-dir`，`--with-http-shared-deps` 记 `ignored`；
- `packages/dep/libcurl/libcurl.star` 默认 make 增加 `make install-binSCRIPTS`，安装
  `curl-config`；
- 各 `php@<系列>`、`php-full-ext@<系列>`、`php-zts-embed@8.6` bundle 补顶层线；
  `php-full-ext@8.6` 默认组件加入 `raphf` / `http`；
- 同步 `docs/manual/PHP.md`、`docs/design/PHP-8.6-EXTENSIONS.md`、
  `docs/manual/RECIPES.md`、`docs/plan/PHP-EXTENSIONS-STATIC-PHP-CLI.md`、
  `docs/plan/PHP-EXTENSIONS-GAPS.md`，并把原方案归档到
  `docs/history/completed/http-raphf接入.md`。

阶段 3/4 验证（`tests/ci/history/20261223-1509-ext-http-raphf/test.sh`）：
- 8.5 单版本集成：最小 shared 与 `--static` 均通过；`php -m` / `php -n -m`
  包含 `raphf`、`http`，`http\Client` / `http\Url` / deflate 编码 smoke 通过；
  shared ini 顺序为 `20-raphf.ini`、`21-http.ini`；static 无这两个 ini，`ldd` 不链接
  树内 `libcurl` / `libz` / `libbrotli` / `libssl` / `libcrypto`；
- 后续用 PHP 本地 HTTP 请求烟测（ZTS 记录见 `20261223-1555-ext-http-raphf-zts/`）
  发现 PHP 8.0 的 libcurl 7.88 因 GCC 15 下 IPv6 探测误判，运行时拒绝
  `CURLOPT_ADDRESS_SCOPE`，使 `http\Client::enqueue()` 失败；已在 `libcurl.star` 对
  7.88 线强制 `--enable-ipv6` 并在 ZTS 矩阵验证；
- 完整最小安装矩阵（`--disable-default-component all --component 'http'` /
  `'raphf'`，shared 与 `--static`）最终一次运行 `ALL PASS`：
  - 7.4：`raphf` shared / static 通过；`http` 在求解阶段被拒绝；
  - 8.0～8.6：`http`（自动带入组件 `raphf`）shared / static 通过；
  - state 只保存显式组件（`http` 时不含隐式 `raphf`），`scheme` 导出不把隐式
    `raphf` 写成显式组件；重复 `install` 命中“方案与本次一致”；
- PHP 8.6 实际编译失败与补丁：`ZEND_RESULT_CODE` / `zval_dtor` / `XtOffsetOf` 缺失、
  internal function `arg_info` 类型变化、stream filter ops 新增 seek / alloc 参数 /
  factory `bool`、`_php_stream_read` / `_php_stream_write` 改名；均在 recipe
  `prepare` 按 `PHP_VERSION_ID >= 80600` 条件处理。PHP 8.0～8.5 未改变源码语义；
- `audit php@8.5`：`http` 的上游选项均有处置（configure 或 ignored），`raphf` 的
  `--enable-raphf` 为 configure；无未处理选项；
- `cargo test --test static_plan`（含新增
  `component_dependencies_plan_http_raphf`）通过；`php_74_package` / `php_85_package` /
  `php_86_package` / `php_full_ext_bundles` 通过；`python3 scripts/check-docs.py check`、
  `python3 scripts/check-bundles.py` 通过；
- `php-full-ext@8.6` plan 默认组件 66 个（49 内置 + 17 外部），`plan` 无自动选线告警；
- 删除 8.6 源码工作区（`http` / `raphf`）后重新解压并跑 `SERIES=8.6`，shared / `--static`
  再次 `ALL PASS`，确认 recipe `prepare` 不依赖上一次残留的补丁状态。

没测 / 已知边界：
- 未重新运行完整默认产品构建回归（`tests/ci/php-reset-install.sh` 的 `php@8.5`
  默认 `--reset` 与 `--static`）；只验证了本批最小安装矩阵与默认 plan；
- 未测试 `php-full-ext@8.6` 的完整 `--static` 安装（只在 plan 层确认默认组件）；
- `http` 7.4 不声明支持：上游 4.x 最低 PHP 8.0，7.x 的 3.x 另需 `propro` 组件；
- 未测试 `http` 可选库（libevent / idn2 / icu / idn / idnkit）以及 PHP shared `iconv` /
  `hash` 组合，按 recipe 固定关闭或忽略处理。
