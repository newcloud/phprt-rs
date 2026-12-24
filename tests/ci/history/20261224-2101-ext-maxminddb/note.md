2026-12-24 C3 第五项：接入 PECL maxminddb 1.15.0 与树内 libmaxminddb 1.14.1。

源码分析与实现：
- 扩展来源 `https://pecl.php.net/get/maxminddb-1.15.0.tgz`，sha256
  `49412f02d31d28861f56c05f043ed21a1e8c444b53ac47292da502a4d1fdaa2b`；缓存
  `/home/z/testphp/downloads/php-maxminddb/maxminddb-1.15.0.tgz`。
- 依赖来源 `https://github.com/maxmind/libmaxminddb/releases/download/1.14.1/libmaxminddb-1.14.1.tar.gz`，
  sha256 `ca5c87d41339f8bc4daabb53e8a9356b3c995f2d2419b85d7bff823b2ecc252d`；缓存
  `/home/z/testphp/downloads/libmaxminddb/libmaxminddb-1.14.1.tar.gz`。
- `packages/dep/libmaxminddb/`：CMake 构建（`BUILD_TESTING=OFF`、
  `MAXMINDDB_BUILD_BINARIES=OFF`、`CMAKE_POSITION_INDEPENDENT_CODE=ON`），
  shared / static 各用独立构建目录和 `BUILD_SHARED_LIBS=ON/OFF`；产物
  `lib/libmaxminddb.so` / `lib/libmaxminddb.a`，安装
  `include/maxminddb.h`、`include/maxminddb_config.h`、
  `lib/pkgconfig/libmaxminddb.pc`。
- `packages/components/php/maxminddb/`：
  `modes = ["static", "shared"]`、`needs = ["libmaxminddb"]`、configure
  `--with-maxminddb`、ini `20-maxminddb.ini`；compat 1.15 = PHP 7.4～8.6
  （`package.xml` 最低 7.2.0）；依赖声明 `libmaxminddb = ["1.14"]`。
  - `prepare` 展平 1.15.0 PECL 归档的 `ext/` 源码布局（`cp -a ext/. . && rm -rf ext`），
    shared `phpize` 与 static fold 都可找到根 `config.m4`。
  - `--with-maxminddb-bundled` 记 ignored（PECL 归档不含 libmaxminddb 子模块），
    `--enable-maxminddb-debug` 记 ignored；module entry
    `maxminddb_module_entry` 与头文件一致，无 static 改名补丁。
- Bundle：`maxminddb = "1.15"` 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线和
  `php-zts-embed@8.6`，各 Bundle `[deps]` 加 `libmaxminddb = "1.14"`，full-ext
  `[default_components]` 加入 `maxminddb`（8.6 默认扩展数 76，外部扩展 27）；
  `scripts/check-bundles.py` 通过。

测试数据：
- 上游 PECL 只有 3 个加载/反射/open_basedir PHPT，无 `.mmdb` 文件。
- 从 `maxmind/MaxMind-DB` `test-data/` 取官方测试库放入
  `tests/ci/history/20261224-2101-ext-maxminddb/data/`：
  `MaxMind-DB-test-ipv4-24.mmdb`（sha256 `9fd826f2...9bfd2`）与
  `MaxMind-DB-test-ipv6-24.mmdb`（sha256 `d198586b...6d6`），Apache-2.0/MIT
  双许可，详见该目录 `README.md`。

验证结果：
- 最小矩阵 `test.sh`：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 各 shared + `--static`，
  16/16 通过（日志 `/tmp/opencode/maxminddb-matrix-logs/`，矩阵输出
  `/tmp/opencode/maxminddb-logs/matrix-run1.out`）。
  - 烟测 `smoke.php`：IPv4 测试库 metadata（`binaryFormatMajorVersion=2`、
    `ipVersion=4`、`recordSize=24`、`databaseType=Test`、`languages`/`description`
    等）、`MMDB_LIB_VERSION === "1.14.1"`、`get("1.1.1.1")` 前缀 32、
    `1.1.1.2` 前缀 31、未命中 null；IPv6 测试库 metadata `ipVersion=6`、
    `::2:0:0` 前缀 122、`::2:0:40` 前缀 124、`::1:ffff:ffff` 前缀 128；
    IPv6 地址查 IPv4 库抛 `InvalidArgumentException`；`close()` 后读取抛
    `BadMethodCallException`；不存在文件抛 `InvalidArgumentException`；非法文件抛
    `MaxMind\Db\Reader\InvalidDatabaseException`。
  - 上游 3 个 PHPT（`001-load` / `002-final` / `003-open-basedir`）在每个系列、
    每种模式均 3/3 PASS（matrix 脚本逐 case 运行）。
  - shared：`etc/conf.d/20-maxminddb.ini` 存在，`maxminddb.so` 的
    `libmaxminddb.so.0.0.7` 解析到树内 `lib/phprt`。
  - static：无 ini，`php -n -m` 有 maxminddb，`bin/php` 不动态链接
    `libmaxminddb`，`ldd` 无 not found。
  - `--ri maxminddb` 显示 1.15.0 与 `libmaxminddb library version => 1.14.1 (system)`。
  - 8.5 / 8.6 `audit`：`component:maxminddb` 的 `--with-maxminddb`=configure，
    `--with-maxminddb-bundled`=ignored，`--enable-maxminddb-debug`=ignored，
    `stale` 为空。
- 未测 / 边界：未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；没有运行
  `cargo test`，未恢复已删除的集成测试；C2 完整矩阵继续暂停。
