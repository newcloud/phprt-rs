2026-12-24 C3 第六项：接入 kjdev/php-ext-snappy 0.2.3 与树内 snappy 1.3.1。

源码分析与实现：
- 扩展来源 `https://github.com/kjdev/php-ext-snappy/archive/refs/tags/0.2.3.tar.gz`，
  sha256 `eec41e0380d2ea2ac91d5d6f972fc0b22efef405cc3b1779a335752f114a21da`；PECL
  无 snappy 包，使用 GitHub tag 归档；缓存
  `/home/z/testphp/downloads/php-snappy/0.2.3.tar.gz`。
- 依赖来源 `https://github.com/google/snappy/archive/refs/tags/1.3.1.tar.gz`，
  sha256 `893f708a0bf4b5529d555ffcee390e940e932fcf90261f682604475a76cd0247`；缓存
  `/home/z/testphp/downloads/snappy/1.3.1.tar.gz`。
- `packages/dep/snappy/`：CMake 构建（关闭 `SNAPPY_BUILD_TESTS` /
  `SNAPPY_BUILD_BENCHMARKS`，`CMAKE_POSITION_INDEPENDENT_CODE=ON`），shared /
  static 各用独立构建目录 `snappy-build-{variant}` 和
  `BUILD_SHARED_LIBS=ON/OFF`；安装 `include/snappy.h`、`include/snappy-c.h`、
  `include/snappy-sinksource.h`、`include/snappy-stubs-public.h` 与
  `lib/libsnappy.so.1` / `lib/libsnappy.a`；上游不提供 pkg-config。
- `packages/components/php/snappy/`：
  `modes = ["static", "shared"]`、`needs = ["snappy"]`、configure
  `--enable-snappy --with-snappy-includedir={dep:snappy}`、ini
  `20-snappy.ini`、compat 0.2 = PHP 7.4～8.6（源码支持 PHP 5.3 起）。
  - 归档的 `snappy/` 子模块为空；显式传 `--with-snappy-includedir` 进入外部库
    分支，只编 `snappy.c` 并链接树内库。
  - 外部库分支不调用 `PHP_REQUIRE_CXX()`；组件 `env = {"LIBS": "-lstdc++"}`
    （沿用 memcached 做法）让 configure 的 `PHP_CHECK_LIBRARY` 探测和 static
    fold 最终链接都能解析 `libsnappy.a` 的 C++ 符号。
  - `php_snappy.h` 在 `ZEND_MODULE_API_NO >= 20190128` 时为空定义
    `TSRMLS_CC` / `TSRMLS_DC`；module entry 符号一致，无需 prepare 补丁。
- Bundle：`snappy = "0.2"` 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线和
  `php-zts-embed@8.6`，各 Bundle `[deps]` 加 `snappy = "1.3"`，full-ext
  `[default_components]` 加入 `snappy`（8.6 默认扩展数 77，外部扩展 28）；
  `scripts/check-bundles.py` 通过。

验证结果：
- 最小矩阵 `test.sh`：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 各 shared + `--static`，
  16/16 通过（日志 `/tmp/opencode/snappy-matrix-logs/`，矩阵输出
  `/tmp/opencode/snappy-logs/matrix-run2.out`）。
  - 烟测 `smoke.php`：`phpversion('snappy') === "0.2.3"`；小字符串压缩输出固定向量
    `1b684120736d616c6c20737472696e6720746f20636f6d70726573730a` 且可解压回原文；
    空串、单字节、二进制串与 240 KB 重复文本往返一致；非字符串参数
    `snappy_compress(123)` / `snappy_uncompress([])` 返回 false 并行 expects
    parameter to be string 警告；非法压缩数据返回 false 并行 data error 警告。
  - 上游 11 个 PHPT（`001` / `001_b` / `002` / `002_b` / `003` / `003_b` / `004` /
    `005` / `005_b` / `apcu_serializer` / `info`）：每个系列、每种模式均 6 PASS /
    5 SKIP / 0 FAIL；跳过项为大端（本机小端）、PHP < 8 分支、缺 APCu。
  - shared：`etc/conf.d/20-snappy.ini` 存在，`snappy.so` 的
    `libsnappy.so.1` 解析到树内 `lib/phprt`。
  - static：无 ini，`php -n -m` 有 snappy，`bin/php` 不动态链接 `libsnappy`；
    `ldd` 仅系统基础库（`libm` / `libstdc++` / `libgcc_s` / `libc`）。
  - `--ri snappy` 显示 `Snappy support => enabled`、`Extension Version => 0.2.3`、
    `Snappy Version => 1.3.1`。
  - 8.5 / 8.6 `audit`：`component:snappy` 的 `--enable-snappy` 与
    `--with-snappy-includedir` 均为 configure，`stale` 为空，`features` 为空。
- 未测 / 边界：未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；没有运行
  `cargo test`，未恢复已删除的集成测试；C2 完整矩阵继续暂停。
