# PECL http / raphf 接入分析

参考 static-php-cli v3 `94b63a7` 的 `config/pkg/ext/ext-http.yml`、
`config/pkg/ext/ext-raphf.yml`、`src/Package/Extension/http.php`、
`src/Package/Extension/raphf.php`，源码缓存位于 `/home/z/testphp/downloads/`。

## 版本与来源

| 扩展 | 版本线 / 版本 | 上游包 | 地址与 sha256 |
| --- | --- | --- | --- |
| `raphf` | `2.0` / `2.0.2` | `raphf` | `https://pecl.php.net/get/raphf-2.0.2.tgz`；`7e782fbe7b7de2b5f1c43f49d9eb8c427649b547573564c78baaf2b8f8160ef4` |
| `http` | `4.3` / `4.3.1` | `pecl_http` | `https://pecl.php.net/get/pecl_http-4.3.1.tgz`；`1512dc02fea2356c4df50113e00943b0b7fc99bb22d34d9f624b4662f1dad263` |

- 两者都是 PECL 外部扩展，放 `packages/components/php/{raphf,http}/`。
- `raphf` 2.0.2 的 `package.xml` 最低 PHP 7.0；Composer/源码覆盖 7.4～8.6，8.6 需要移除了的 Zend API 别名。
- `http` 4.3.1 的 `package.xml` 最低 PHP 8.0（4.x 只支持 PHP 8）；PHP 7.4 对应的 3.x 只到
  PHP 7.x 且额外依赖 `propro` 组件，本次不引入 `propro`，因此 `http` 只声明 8.0～8.6。
  7.4 只支持 `raphf`。

## 源码与 configure 处理

### raphf

- `config.m4` 通过 `sinclude(config0.m4)` 引入实际配置；`config0.m4` 使用
  `PHP_NEW_EXTENSION(raphf, ...)`、`--enable-raphf`。
- `PHP buildconf` 的 `build/config-stubs` 会同时扫描 `config0.m4` 和 `config.m4`，在
  static fold 下会把 raphf 注册两次；`prepare` 在 standalone/fold 前都把 `config0.m4`
  内容展到 `config.m4` 并删掉 `config0.m4`，同时消除相对 `sinclude` 问题。
- `Makefile.frag` 只在 `all_targets` 发布 `src/*.h`，且 `clean` 会删除发布头文件；
  `prepare` 先复制头文件到扩展根目录并去掉 `clean: raphf-clean-headers` 行，保证
  standalone `make install` 和 static fold 时 `http` 都能找到
  `ext/raphf/php_raphf_api.h`。
- PHP 8.6 移除 `ZEND_RESULT_CODE`、`zval_dtor`、`XtOffsetOf`；在 `src/php_raphf_api.h`
  插入 `#if defined(PHP_VERSION_ID) && PHP_VERSION_ID >= 80600` 的兼容宏
  （`ZEND_RESULT_CODE -> zend_result`、`zval_dtor(z) -> zval_ptr_dtor_nogc(z)`、
  `XtOffsetOf -> offsetof`），对 7.4～8.5 不生效；`http` 也包含同一个头文件，自动获得宏。
- 7.4～8.6 均声明 `static` / `shared`。

### http

- 实际配置在 `config9.m4`；`config.m4` 只做 `sinclude(config9.m4)`。`build/config-stubs`
  同样会同时扫描 `config.m4` 和 `config9.m4`，因此 `prepare` 把 `config9.m4` 的
  `m4_foreach(dir, [., ext/http], ...)` 路径改成 prepare 时的绝对源码路径，复制成
  `config.m4` 并删除 `config9.m4`，避免重复注册和 static fold 相对路径失败。
- `Makefile.frag` 只在 `all_targets` 发布 `src/*.h`；`prepare` 自行复制并去掉 clean 钩子。
- 必需依赖：
  - PHP 组件：`component("raphf")`（经 `needs`，自动带入、先构建、先加载，shared ini
    为 `20-raphf.ini` / `21-http.ini`）；
  - dep 槽：`libcurl`、`zlib`、`libbrotli`；
  - configure：`--with-http`、`--with-http-zlib-dir={dep:zlib}`、
    `--with-http-libbrotli-dir={dep:libbrotli}`、`--with-http-libcurl-dir={dep:libcurl}`。
- 可选库 `libevent` / `libidn2` / `libicu` / `libidn` / `libidnkit` /
  `libidnkit2` 不暴露，固定传 `--without-http-*-dir`，避免按 libcurl 目录探测宿主或
  树内库。
- `--with-http-shared-deps` 默认开启，保留对共享加载的 `hash` / `iconv` 扩展的运行时
  依赖声明，记为 `ignored`；`iconv` / `hash` 是否启用由 PHP 产品自身选择决定，不写成
  硬组件依赖。
- `http` 的 configure 用 `curl-config` 探测 libcurl；现有 `libcurl` dep 默认只安装
  库、头文件、pkg-config，不安装 `curl-config`。在 `libcurl` recipe 的基础 make 列表
  增加 `make install-binSCRIPTS`（只安装 `curl-config` 脚本，不构建 curl/wcurl 命令），
  `bin` feature 保持原样。
- 实测补充：PHP 8.0 使用的 libcurl 7.88.1 在 GCC 15 / gnu17 下，其 configure 的 IPv6
  探测因旧的 `main()` 写法编译失败而误判不可用；`CURLOPT_ADDRESS_SCOPE` 被 libcurl
  拒绝，pecl_http 4.3.1 每次 `enqueue` 应用默认 `address_scope` 时失败。`libcurl.star`
  对 `7.88` 线显式传 `--enable-ipv6`；8.23 的探测已正常启用 IPv6，不强制。
- PHP 8.6 额外兼容（`http` prepare 按 `PHP_VERSION_ID >= 80600` 条件应用）：
  - `php_http_client_curl_user.c`：PHP 8.6 的 `zend_internal_function.arg_info` 改为
    `zend_arg_info *`，在 MINIT 用 `zend_convert_internal_arg_info` 转换
    `ai_user_handler`（含返回类型槽），closure 指向转换后的数组；
  - `php_http_filter.c`：`php_stream_filter_ops` 新增 `seek`，ops 初始化补 NULL；
    `php_stream_filter_alloc` 新增 read/write seekable 参数，包一层
    `PHP_HTTP_STREAM_FILTER_ALLOC` 传 `PSFS_SEEKABLE_NEVER`；工厂回调 persistent 参数
    在 8.6 为 `bool`；
  - `php_http_message.c` / `php_http_message_body.c`：`_php_stream_write` /
    `_php_stream_read` 在 8.6 只保留 `php_stream_write` / `php_stream_read`，用
    `#if` 宏映射。
- shared 组件构建时 phprt 要到全部步骤结束后才写 ini，configure 里的
  `PECL_HAVE_PHP_EXT([raphf])` 通过 `php -m` 看不到尚未登记的 raphf；组件
  `env` 设置 `PECL_cv_HAVE_EXT_raphf=yes`，依赖由 `component("raphf")` 保证，头文件
  仍由 `PECL_HAVE_PHP_EXT_HEADER` 正常查找。

## 配置处置与限制

- `raphf`：`--enable-raphf` 固定；无其它上游开关。
- `http`：除必需依赖选项外，可选库全部固定 `--without-*`；`--with-http-shared-deps`
  默认保留并记 `ignored`；`--with-http`、zlib/brotli/libcurl 目录参数固定。
- 7.4 不声明 `http`；8.0～8.6 声明 `4.3`。经实机矩阵后如某系列失败按实测收窄。
