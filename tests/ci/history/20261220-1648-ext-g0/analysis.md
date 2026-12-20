# G0 基线收口分析

2026-12-20 G0：修正声明与默认线、复核 `opentelemetry` 8.0、补齐外部扩展
`static` / `shared` 双模式，并复核现有依赖默认线。

## 1. `php@7.4` 顶层默认线

对照 `packages/components/php/*/package.toml` 的 `[compat]` 与 7.4 bundle，缺少
8 条已有 compat 的默认线：

| 扩展 | 线 | 上游版本 |
| --- | --- | --- |
| `apcu` | 5.1 | 5.1.28 |
| `igbinary` | 3.2 | 3.2.16 |
| `msgpack` | 3.0 | 3.0.1 |
| `yaml` | 2.3 | 2.3.0 |
| `memcached` | 3.4 | 3.4.0 |
| `imagick` | 3.8 | 3.8.1 |
| `redis` | 6.3 | 6.3.0 |
| `rdkafka` | 6.0 | 6.0.5 |

已补进 `bundles/product/php/php@7.4.toml`。新增 plan 回归在
`tests/static_plan.rs::php_default_bundles_declare_every_external_compat_line`，
遍历 7.4～8.6：compat 含该系列的外部组件必须有顶层默认线，且默认线在兼容集合里；
不兼容组件不能写顶层线。

## 2. `opentelemetry` 8.0 复核

- 上游 PECL `opentelemetry-1.5.0.tgz` 的 `package.xml` 写 `php min 8.1.0`，但源码只
  用 `PHP_VERSION_ID < 80600` / `>= 80400` / `>= 80600` 条件，没有 8.1 专属门禁；
  8.0 具有 Zend Observer 和 attributes 头。
- 实测 PHP 8.0.30：`phprt install php@8.0 --component opentelemetry` 编译、安装成功，
  `php -m` 有 `opentelemetry`，`phpversion('opentelemetry')=1.5.0`，`--ri` 正常。
- 结论：保留 compat 8.0～8.6 与 8.0 bundle 顶层线；7.4 没有 attributes/observer，
  不支持。plan 回归 `tests/static_plan.rs::opentelemetry_8_0_plan_and_7_4_rejected`
  固定 8.0 可解、7.4 拒绝。

## 3. 外部扩展 static/shared 复核（29 个）

上游 `config.m4` 都用 `PHP_NEW_EXTENSION(..., $ext_shared, ...)`，因此全部纳入
`modes = ["static", "shared"]`；只有具体版本线或运行条件本身受限的保持原有 compat：

| 扩展 | static fold 结论 | 需要的前置/补丁 |
| --- | --- | --- |
| `amqp` | 支持 | `--with-amqp --with-librabbitmq-dir=...` 对 in-tree 同样生效；rabbitmq-c 有 static 变体 |
| `apcu` | 支持 | 无 |
| `ast` | 支持 | 无 |
| `brotli` | 支持 | 无；libbrotli 有 static 变体；注意 swoole 6.x 不再用 `--disable-brotli` 覆盖它的 `--enable-brotli` |
| `deepclone` | 支持 | 无（仍只声明上游支持的 8.2～8.6） |
| `dio` | 支持 | 0.3 线源码在 `src/`，0.2 线（7.4）在 `php7/`；prepare 按布局复制 `php7/php_dio.h` 或 `src/php_dio.h` 到根目录供 static internal_functions 使用 |
| `ds` | 支持 | 无（仍只声明 8.2～8.5） |
| `ev` | 支持 | 1.1 线（7.4）in-tree configure 的 `#include <php_version.h>` 需补 `-I$abs_srcdir/main`，并复制 `php7/php_ev.h` 到根目录；1.3 线（8.0+）头文件已在根目录 |
| `excimer` | 支持 | 无 |
| `igbinary` | 支持 | 沿用 8.5 删除 `php_smart_string.h` include 的 prepare |
| `imagick` | 支持 | imagemagick 有 static 变体；沿用 `ac_cv_func_omp_pause_resource_all=no`；prepare 把 imagemagick.m4 对 `PKG_CONFIG_PATH` 的覆盖改为前置追加，避免 static in-tree configure 影响后面的 mbstring；另补 `-lsharpyuv`（libwebp.a 1.6 依赖，ImageMagick .la 未列出） |
| `inotify` | 支持 | 无；仅 Linux |
| `mailparse` | 支持 | 无 |
| `memcached` | 支持 | libmemcached / zlib static 变体 |
| `mongodb` | 支持 | 使用 configure 自带 `PHP_VERSION_ID`，无需外部 php-config；openssl / zlib static |
| `msgpack` | 支持 | 无 |
| `opentelemetry` | 支持 | 无 |
| `parallel` | 支持（只允许 ZTS） | shared / static 两种 mode 都加 NTS 冲突约束 |
| `pcov` | 支持（实测确认） | prepare 将 `$PHP_CONFIG --vernum` 改为优先 `$PHP_VERSION_ID`，in-tree configure 无 php-config |
| `protobuf` | 支持 | 无 |
| `rdkafka` | 支持（按需补 configure 链接参数） | prepare 给 config.m4 的链接测试补 `-lssl -lcrypto -lz -ldl -lpthread`，保留原 LDFLAGS 的 `-L` 全局依赖路径；无条件包含 `kafka_error_exception.h` 并去掉其 `HAS_RD_KAFKA_TRANSACTIONS` 守卫（static 下 php_config.h 在 php.h 之后才可见）；librdkafka 依赖关闭外部 lz4（`--disable-lz4-ext`，用内置 lz4），避免静态归档引用未声明的 liblz4 |
| `redis` | 支持 | session/json 为 PHP 核心内置；扩展自带 liblzf |
| `spx` | 支持（0.4 线即 7.4～8.5） | prepare 补 `phpext_spx_ptr` / 根 `php_spx.h`、把 `PHP_ARG_ENABLE(SPX/SPX-DEV)` 改成小写 `spx/spx-dev` 以匹配 `--enable-spx`（变量名仍是 `PHP_SPX`）、调整 `CFLAGS` 与 `Makefile.frag` 的 `srcdir` 路径 |
| `ssh2` | 支持 | libssh2 有 static 变体 |
| `swoole` | 支持（4.8 / 5.1 / 6.x） | 5.1/6.x 声明 `needs += nghttp2` 并传 `--with-nghttp2-dir={dep:nghttp2}` 使用树内 nghttp2，避免和 PHP 已静态链入的 nghttp2 重复定义；4.8 没有外部 nghttp2 选项，prepare 把 bundled nghttp2 源码放到 `PHP_HTTP2=yes` 条件里（recipe 未开 http2，故不编入，避免重复定义）；6.x 不再传 `--disable-brotli`（与 ext/brotli 选项同名，会关掉 PHP brotli 扩展），prepare 把 swoole 的 brotli auto 分支关掉，仅在同时选中 PHP brotli 扩展时共用开关；4.8 / 5.1 默认 `--enable-brotli=yes`，找到 libbrotli 时 swoole.so 会带 `DT_NEEDED libbrotlienc/libbrotlidec`，但库由 PHP 进程加载，recipe 不声明 libbrotli，按版本线在 recipe 的 `runtime_ignore` 里跳过运行时审计告警 |
| `xdebug` | 支持（实测确认） | prepare 改为静态 fold 优先 `PHP_VERSION_ID`、把 `m4/pkg.m4` / `m4/clocks.m4` 的 m4_include 改成绝对路径（buildconf 在 PHP 源码根不认相对路径）、补 `$ext_srcdir` / `$ext_builddir` include（static internal_functions 从 PHP 根编译），在 static（无 `COMPILE_DL_XDEBUG`）的 `PHP_MINIT` 末尾调用 `zend_register_extension`（与 opcache 同机制），并让 `xdebug_zend_startup` 在 static 直接返回 SUCCESS（模块已由 internal_functions 注册，避免重复注册警告），外加显式 `--enable-xdebug`；3.1（无 `xdebug_global_mode`，extern 插在 `zend_xdebug_initialised` 后）/ 3.5 两条线都兼容 |
| `xhprof` | 支持 | prepare 的 pcre 头检查同时接受 `$phpincludedir` 与 `$abs_srcdir` |
| `yaml` | 支持 | libyaml 有 static 变体 |
| `zstd` | 支持 | libzstd 有 static 变体 |

说明：`xdebug`、`pcov` 在 static-php-cli 里标为 `build-static: false`，但源码
`config.m4` 实际使用 `$ext_shared`；经分析只是依赖可执行的 `php-config` 检查版本。
phprt 在 prepare 中改为优先使用 PHP 顶层 configure 自带的 `PHP_VERSION_ID`，再按本次
实测结果决定是否保留 static 模式；不能因为参考项目没开 static 就跳过验证。

框架侧前置能力（原 `fold` 外部组件只把 configure 参数交给产品，源码不在产品树里）：

- 产品 profile 声明 `bundled_path` 时，外部 fold 组件先清掉上一次 standalone 构建留下
  的 phpize 产物（`Makefile` + `config.status` 时执行 `make distclean`），再跑组件
  `prepare`，最后复制到产品源码树的 `bundled_path`（`{name}` 替换），不把产品构建
  产物写回组件目录；
- fold 外部组件声明的 `tools` 解析到产品节点（如 `autoconf`）；
- 产品 recipe 新增 `product(prepare = [...])`，在产品源码目录、fold 组件准备之后、
  `./configure` 之前执行；PHP 各系列共用 `EXT_FOLD_PREPARE`：复制外部组件时写入产品源码根 `.phprt-fold-external` 标记；检测到标记时
  执行 `./buildconf --force` 重新扫描 `ext/`。

## 4. 依赖默认线复核（G0.6）

| 依赖 | 候选线 | 各系列默认 | 选择依据 |
| --- | --- | --- | --- |
| `libpq` | 18.7 / 19.0 | 8 系列都用 18 | PHP 7.4～8.6 的 pgsql / pdo_pgsql 都支持两条线；18 是当前主线和已实测组合，19 保留为可显式选择的备选线（`--dep libpq=19`） |
| `openssl` | 1.1.1w / 3.0.17,22 / 3.5.6,8,9,10 / 4.0.0,3,4 | 7.4、8.0 用 1.1.1；8.1～8.6 用 3.5 | PHP 7.4/8.0 源码不支持 OpenSSL 3.x；8.1 起允许 3.0/3.5；3.5 是当前维护主线，4.0 仅作为 8.5/8.6 备选线（组件允许，未改成默认） |
| `libxml2` | 2.11.9 / 2.15.4 | 7.4、8.0 用 2.11；8.1～8.6 用 2.15 | PHP 7.4/8.0 与 libxml2 2.12+ 不兼容；8.1 起使用 2.15，soname 不同，必须按系列分线 |
| `icu` | 73.2 / 77.1 / 78.3 / 79.1 | 7.4、8.0 用 73.2；8.1～8.5 用 77.1；8.6 用 79.1 | PHP 7.4/8.0 的 intl 强制 C++11，ICU 74+ 头文件要求 C++17；8.1 起可用 C++17，77.1 为已实测主线；8.6 允许 78.3/79.1，79.1 为默认、78.3 用于换线验证 |
| `libcurl` | 7.88.0/1 / 8.23.0 | 7.4、8.0 用 7.88；8.1～8.6 用 8.23 | 旧 PHP 系列跟随当时的稳定组合；8.23 需要较新 OpenSSL 3 生态，8.1 起默认独立分线 |

结论：现有默认线均有按 PHP 系列的兼容边界，不把候选版本简单取最新；`libpq` 18/19、
ICU 78.3/79.1、OpenSSL 4.0 等备选线保留在 catalog / 组件约束中，不在 G0 改动默认线。
