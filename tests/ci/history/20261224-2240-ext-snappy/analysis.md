# kjdev/php-ext-snappy 与 snappy 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-snappy.yml`、
`config/pkg/lib/snappy.yml`、`src/Package/Library/snappy.php`；源码缓存位于
`/home/z/testphp/downloads/snappy/`（同时放在 `php-snappy/` 便于旧缓存路径命中）。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `snappy` 0.2.3（`kjdev/php-ext-snappy`，PHP-3.01，2025-04-09） |
| 扩展地址 | `https://github.com/kjdev/php-ext-snappy/archive/refs/tags/0.2.3.tar.gz` |
| 扩展 sha256 | `eec41e0380d2ea2ac91d5d6f972fc0b22efef405cc3b1779a335752f114a21da` |
| PHP 要求 | 源码支持 PHP 5.3 起（config.m4 仅检查 `PHP_MAJOR_VERSION >= 5`）；按项目系列覆盖 PHP 7.4～8.6 |
| 依赖 | 新增 `packages/dep/snappy`，版本线 1.3，补丁 1.3.1（BSD-3-Clause） |
| 依赖地址 | `https://github.com/google/snappy/archive/refs/tags/1.3.1.tar.gz` |
| 依赖 sha256 | `893f708a0bf4b5529d555ffcee390e940e932fcf90261f682604475a76cd0247` |

PECL 没有 `snappy` 包，上游发布在 GitHub；0.2.3 的 GitHub release 只上传了
Windows DLL，源码使用 tag 归档。归档根为 `php-ext-snappy-0.2.3/`，根目录直接含
`config.m4`、`snappy.c`、`php_snappy.h`、`snappy.stub.php` 与 `tests/`；`snappy/`
子模块为空，配方走外部库分支不依赖它。

## 上游源码与构建分析

- 扩展 `config.m4`：
  - `--enable-snappy` 启用扩展；
  - `--with-snappy-includedir=DIR` 指定外部库前缀：检查 `$DIR/include/snappy-c.h`，
    以 `$DIR/$PHP_LIBDIR` 作为库目录，`PHP_CHECK_LIBRARY(snappy, snappy_compress)`
    后 `PHP_ADD_LIBRARY_WITH_PATH(snappy, ...)`，再用 C++ 编译运行小程序读取
    `snappy-stubs-public.h` 的 `SNAPPY_MAJOR/MINOR/PATCHLEVEL` 定义
    `SNAPPY_LIB_VERSION`；
  - 未给 `--with-snappy-includedir` 时进入 bundled 分支，直接编仓库内 `snappy/`
    子模块源码并自动加 `-lstdc++`。归档的子模块目录为空，必须显式传外部库前缀。
- phprt 的组件环境会为 `needs` 里的 dep 在 `CPPFLAGS` 加 `-I<prefix>/include`、
  `LDFLAGS` 加 `-L<prefix>/lib`，因此版本探测的 `AC_RUN_IFELSE` 也能找到树内
  `snappy-stubs-public.h`。`--with-snappy-includedir={dep:snappy}` 是
  `--with-*` 值参数，对应 audit 的 configure 选项规则。
- 外部库分支只编 `snappy.c`（C），没有 `PHP_REQUIRE_CXX`，不会自动带
  `-lstdc++`；而 `libsnappy.a` 是 C++ 静态库。沿用 `memcached` 的做法在组件
  `env = {"LIBS": "-lstdc++"}`：configure 的 `PHP_CHECK_LIBRARY` 探测与 static
  fold 最终链接都能解析 C++ 符号；shared 下 `snappy.so` 仍通过
  `libsnappy.so.1` 传递依赖系统 `libstdc++.so.6`。
- PHP 兼容：`php_snappy.h` 在 `ZEND_MODULE_API_NO >= 20190128` 时为空定义
  `TSRMLS_CC` / `TSRMLS_DC`；module entry 使用 `snappy_module_entry` 与
  `ZEND_GET_MODULE(snappy)`，static fold 符号一致；`snappy.c` 用
  `ZEND_BEGIN_ARG_INFO_EX`、`zend_parse_parameters`、`RETVAL_STRINGL`、
  `smart_str`（仅 APCu 集成）等 PHP 7/8 仍可用的 API。上游在 0.2.3 后加了
  PHP 8.6 CI（tag 源码未改）。APCu 序列化器只在 PHP 头文件存在
  `ext/apcu/apc_serializer.h` 时启用，最小安装不启用。
- `snappy` 1.3.1：
  - CMake 工程 `LANGUAGES C CXX`，要求 C++11，默认 `BUILD_SHARED_LIBS=OFF`；
    选项 `SNAPPY_BUILD_TESTS`、`SNAPPY_BUILD_BENCHMARKS`、`SNAPPY_INSTALL`；
  - 配方传 `-DCMAKE_INSTALL_LIBDIR=lib`、`-DCMAKE_BUILD_TYPE=Release`、
    `-DCMAKE_POSITION_INDEPENDENT_CODE=ON`、`-DSNAPPY_BUILD_TESTS=OFF`、
    `-DSNAPPY_BUILD_BENCHMARKS=OFF`，共享 / 静态各用独立构建目录
    `{build}/snappy-build-{variant}` 和 `-DBUILD_SHARED_LIBS=ON/OFF`；
  - 安装 `lib/libsnappy.so.1.3.1`（SONAME `libsnappy.so.1`，带
    `libsnappy.so` 软链）或 `lib/libsnappy.a`，头文件 `snappy.h`、`snappy-c.h`、
    `snappy-sinksource.h` 与生成的 `snappy-stubs-public.h`；不提供 pkg-config；
  - phprt 的 shared 依赖会安装运行时库到产品树 `lib/phprt/libsnappy.so.1`，
    `snappy.so` 的 `libsnappy.so.1` 解析到该目录；static 依赖不产生运行时 `.so`。

## 功能验证

- 上游 PHPT（11 个）：`001` / `002_b` / `003` / `004` / `005_b` / `info`
  在 PHP >= 8 每个系列均 PASS，共 6 个；`001_b` / `003_b` 因小端跳过，
  `002` / `005` 为 PHP < 8 分支跳过，`apcu_serializer` 因未启用 APCu 跳过；
  预期每个系列、每种模式 **0 failed / 6 passed / 5 skipped**。
- 烟测 `smoke.php`：扩展与两个函数存在；`phpversion('snappy') === "0.2.3"`；
  小字符串压缩结果为上游固定向量
  `1b684120736d616c6c20737472696e6720746f20636f6d70726573730a` 且可解压回原文；
  空串、单字节、二进制串与 240 KB 重复文本压缩 / 解压往返一致；非字符串参数
  `snappy_compress(123)` / `snappy_uncompress([])` 返回 false 并发出 expects
  parameter to be string 警告；非法压缩数据返回 false 并发出 data error 警告。
- `--ri snappy`：`Snappy support => enabled`、`Extension Version => 0.2.3`、
  `Snappy Version => 1.3.1`。

## 落点

- 新增 `packages/dep/snappy/{package.toml,source.toml,snappy.star}`；
- 新增 `packages/components/php/snappy/{package.toml,source.toml,snappy.star}`：
  compat 0.2 / 7.4～8.6、依赖约束 `snappy = ["1.3"]`、`--enable-snappy
  --with-snappy-includedir={dep:snappy}`、`env = {"LIBS": "-lstdc++"}`、
  ini `20-snappy.ini`；
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加
  `snappy = "0.2"`，各 Bundle `[deps]` 加 `snappy = "1.3"`，full-ext
  `[default_components]` 加入 `snappy = {}`；`php-full-ext@8.6` 默认 77 个扩展、
  28 个外部扩展；外部组件共 42 个；
- 测试记录 `tests/ci/history/20261224-2240-ext-snappy/`。
