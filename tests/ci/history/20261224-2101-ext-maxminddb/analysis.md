# PECL maxminddb 与 libmaxminddb 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-maxminddb.yml`、
`config/pkg/lib/libmaxminddb.yml`、`src/Package/Extension/maxminddb.php` 与
`src/Package/Library/libmaxminddb.php`；源码缓存位于
`/home/z/testphp/downloads/php-maxminddb/maxminddb-1.15.0.tgz` 与
`/home/z/testphp/downloads/libmaxminddb/libmaxminddb-1.14.1.tar.gz`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `maxminddb` 1.15.0（PECL，Apache-2.0，2026-11-17） |
| 扩展地址 | `https://pecl.php.net/get/maxminddb-1.15.0` |
| 扩展 sha256 | `49412f02d31d28861f56c05f043ed21a1e8c444b53ac47292da502a4d1fdaa2b` |
| PHP 要求 | `package.xml` 最低 PHP 7.2.0；按项目系列覆盖 PHP 7.4～8.6 |
| 依赖 | 新增 `packages/dep/libmaxminddb`，版本线 1.14，补丁 1.14.1（Apache-2.0） |
| 依赖地址 | `https://github.com/maxmind/libmaxminddb/releases/download/1.14.1/libmaxminddb-1.14.1.tar.gz` |
| 依赖 sha256 | `ca5c87d41339f8bc4daabb53e8a9356b3c995f2d2419b85d7bff823b2ecc252d` |

## 上游源码与构建分析

- `maxminddb` 1.15.0 的 PECL 归档根目录是包元数据，扩展源码在 `ext/`：
  `ext/config.m4`、`ext/maxminddb.c`、`ext/php_maxminddb.h`、`ext/tests/`
  与 `ext/config.w32`。shared `phpize` 与 static fold 都要求 `config.m4` 位于
  源码根，`prepare` 在 `config.m4` 不在根且 `ext/config.m4` 存在时执行
  `cp -a ext/. . && rm -rf ext` 展平（与 static-php-cli 的 `patchBeforeBuildconf`
  等价；幂等）。
- `ext/config.m4` 提供三个选项：
  - `--with-maxminddb`：启用扩展，默认关闭；系统库分支通过 `pkg-config --exists
    libmaxminddb` 读取 `--cflags` / `--libs`，找不到 pkg-config 时退回
    `PHP_CHECK_LIBRARY(maxminddb, MMDB_open)`。
  - `--with-maxminddb-bundled`：可选把随包 libmaxminddb 源码编译进扩展；但 PECL
    归档不包含 `ext/libmaxminddb` 子模块与 `ext/bundled-include`，该模式不可用；
    配方忽略该选项，统一走树内 `libmaxminddb` 依赖。
  - `--enable-maxminddb-debug`：追加 `-Wall -Wextra -Werror` 调试用途；记 `ignored`。
- `prepare` 不改源码，不设 module entry 补丁：`php_maxminddb.h` 声明
  `phpext_maxminddb_ptr = &maxminddb_module_entry`，`maxminddb.c` 定义同名
  `maxminddb_module_entry` 且 `ZEND_GET_MODULE(maxminddb)`，static fold 一致。
- PHP 兼容：源码用 `#if PHP_VERSION_ID < 80000` 适配旧系列，1.14.0 起已用
  `offsetof()` 替代 PHP 8.6 删除的 `XtOffsetOf()`（changelog 明确修复）；
  `maxminddb.c` 使用 `zend_parse_method_parameters`、`zend_register_internal_class_ex`、
  `zend_declare_class_constant_string` 等 8.6 头文件仍提供的 API。
- `libmaxminddb` 1.14.1：
  - CMake 工程 `LANGUAGES C`，选项 `BUILD_SHARED_LIBS`（默认 OFF）、
    `BUILD_TESTING`、`MAXMINDDB_BUILD_BINARIES`、`MAXMINDDB_INSTALL`；
  - 配方传 `-DCMAKE_INSTALL_LIBDIR=lib`、`-DBUILD_TESTING=OFF`、
    `-DMAXMINDDB_BUILD_BINARIES=OFF`、`-DCMAKE_POSITION_INDEPENDENT_CODE=ON`，
    分别用独立构建目录 `{build}/libmaxminddb-build-{variant}` 和
    `-DBUILD_SHARED_LIBS=ON/OFF` 生成 `lib/libmaxminddb.so` / `lib/libmaxminddb.a`；
  - 上游 CMake 安装 `include/maxminddb.h`、`include/maxminddb_config.h`、
    `lib/libmaxminddb.so.0.0.7`（SOVERSION `0.0.7`，带 `libmaxminddb.so` 软链）或
    `lib/libmaxminddb.a`、`lib/pkgconfig/libmaxminddb.pc`（`Libs: -L${libdir}
    -lmaxminddb`）；已验证 CMake 实际安装布局。

## 测试数据与功能验证

- 上游 PECL 只带 3 个 PHPT（`001-load.phpt`、`002-final.phpt`、
  `003-open-basedir.phpt`），没有真实 `.mmdb` 数据库文件。
- 功能烟测使用 MaxMind 官方测试库（`maxmind/MaxMind-DB` `test-data/`）：
  - `MaxMind-DB-test-ipv4-24.mmdb`（sha256 `9fd826f2...9bfd2`，1.1 KB）
  - `MaxMind-DB-test-ipv6-24.mmdb`（sha256 `d198586b...6d6`，2.5 KB）
  两者版权 MaxMind，按 Apache-2.0 或 MIT 可选许可；放入
  `tests/ci/history/20261224-2101-ext-maxminddb/data/` 便于离线复现。
- 烟测断言：`new \MaxMind\Db\Reader($file)` 加载 IPv4 / IPv6 测试库；
  `metadata()` 的 `binaryFormatMajorVersion === 2`、`ipVersion`、
  `recordSize`、`nodeCount`、`databaseType` 等属性；`MMDB_LIB_VERSION ===
  "1.14.1"`；IPv4 库 `get("1.1.1.1") === ["ip" => "1.1.1.1"]` 前缀 32、
  `1.1.1.2` 前缀 31、`1.1.1.255` 为 null；IPv6 库 `get("::2:0:0") ===
  ["ip" => "::2:0:0"]` 前缀 122、`::2:0:40` 前缀 124、`::1:ffff:ffff`
  前缀 128、未命中为 null；`close()` 后读取抛 `BadMethodCallException`；不存在
  文件构造抛 `InvalidArgumentException`；非法文件构造抛
  `MaxMind\Db\Reader\InvalidDatabaseException`。
- 上游 PHPT：用安装树 `php -n` + 源码树 `run-tests.php` 跑 `tests/`，预期
  3/3 PASS（001/002 加载与反射、003 open_basedir 限制）。

## 落点

- 新增 `packages/dep/libmaxminddb/{package.toml,source.toml,libmaxminddb.star}`；
- 新增 `packages/components/php/maxminddb/{package.toml,source.toml,maxminddb.star}`：
  `modes = ["static", "shared"]`、`needs = ["libmaxminddb"]`、
  `configure = ["--with-maxminddb"]`、ini `20-maxminddb.ini`；
  compat 1.15 = PHP 7.4～8.6；依赖声明 `libmaxminddb = ["1.14"]`；
- 验证通过后写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线、full-ext
  `[default_components]` 加入 `maxminddb`，并同步 `php-zts-embed@8.6`；
- 文档更新 `docs/manual/PHP.md`、`docs/design/PHP-8.6-EXTENSIONS.md` 与父计划。

## 验证计划

- 先 8.5 shared/static 试构建，再跑 7.4～8.6 shared/static 最小矩阵
  （`--disable-default-component all --component maxminddb --sapi cli`）；
- shared 检查 `maxminddb.so` 的 `libmaxminddb.so` 解析到树内 `lib/phprt`；
  static 检查 `php -n` 加载且不动态链接 `libmaxminddb`；8.5 / 8.6 `audit`；
- 跑 `smoke.php` 与上游 3 个 PHPT，记录日志到同目录 `note.md`。
