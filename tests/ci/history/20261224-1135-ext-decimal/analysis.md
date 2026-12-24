# PECL decimal 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-decimal.yml` 与
`config/pkg/lib/libmpdec.yml`；源码缓存位于 `/home/z/testphp/downloads/php-decimal/`
与 `/home/z/testphp/downloads/libmpdec/`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `decimal` 2.0.1（`php-decimal/ext-decimal` tag `v2.0.1`，MIT） |
| 上游地址 | `https://github.com/php-decimal/ext-decimal/archive/refs/tags/v2.0.1.tar.gz` |
| sha256 | `dee6cd0fa9df69f1640556a8b9fe23444d89a84e4f1e40a2ade1df4583b582d3` |
| PHP 要求 | `composer.json` 与 `package.xml` 要求 PHP >= 8.2.0；本项目 compat 写 8.2～8.6 |
| 依赖 | 新增 `packages/dep/libmpdec`，版本线 4.0，补丁 4.0.1（BSD-2-Clause） |
| 依赖地址 | `https://www.bytereef.org/software/mpdecimal/releases/mpdecimal-4.0.1.tar.gz` |
| 依赖 sha256 | `96d33abb4bb0070c7be0fed4246cd38416188325f820468214471938545b1ac8` |

## 上游源码与构建分析

- `ext-decimal` 归档根目录即扩展源码根，`config.m4` 提供两个用户选项：
  - `--enable-decimal`：启用扩展；
  - `--with-libmpdec-path=DIR`：libmpdec 前缀，扫描 `$DIR/$PHP_LIBDIR/libmpdec.*`、
    `$DIR/lib64/libmpdec.*`、`$DIR/lib/libmpdec.*` 并检查 `mpdecimal.h`。
  配方传 `--enable-decimal --with-libmpdec-path={dep:libmpdec}`。
- `config.m4` 用 `PHP_CHECK_LIBRARY(mpdec, mpd_version, ...)` 探测 libmpdec；
  `PHP_ADD_LIBRARY_WITH_PATH(mpdec, $LIBMPDEC_DIR, DECIMAL_SHARED_LIBADD)` 链接，
  并声明对 `standard` / `spl` / `json` 的扩展依赖（均为 PHP 内置）。
- 静态折叠模块入口符号：`php_decimal.h` 声明 `phpext_decimal_ptr` 指向
  `php_decimal_module_entry`，但 `php_decimal.c` 定义的是 `decimal_module_entry`，且
  `ZEND_GET_MODULE(decimal)` 返回 `&decimal_module_entry`。shared 加载走 `get_module`
  可以工作；static fold 时 PHP 生成的模块表引用 `php_decimal_module_entry` 会链接失败
  （对应 static-php-cli 的补丁）。`prepare` 幂等改成
  `zend_module_entry php_decimal_module_entry` 和 `ZEND_GET_MODULE(php_decimal)`，
  两种模式统一可用。
- PHP 8.6 兼容：
  - 上游 `src/params.h` 的 `ZEND_PARSE_PARAMETERS_START_EX(ZEND_PARSE_PARAMS_THROW, min, max)`
    在 PHP 8.6 编译失败，因为 `ZEND_PARSE_PARAMS_THROW` 已被删除；8.6 系列改为
    `ZEND_PARSE_PARAMETERS_START(min, max)`；
  - 上游 `php_decimal.c` 使用 PHP 8.6 删除的 `INI_INT(...)` 宏，8.6 系列改为
    `zend_ini_long_literal("opcache.optimization_level")`。
- `libmpdec`：
  - 4.0.1 顶层 autoconf，选项 `--disable-cxx`、`--disable-doc`、`--enable-pc`、
    `--enable-shared` / `--enable-static`；`--disable-cxx` 不构建 `libmpdec++`；
  - 默认安装头 `include/mpdecimal.h`、静态库 `lib/libmpdec.a` 或共享库
    `lib/libmpdec.so.4.0.1`（SONAME `libmpdec.so.4`，另建 `libmpdec.so` 软链）、
    `lib/pkgconfig/libmpdec.pc`（`Libs: -L${libdir} -lmpdec -lm`）；
  - 配方按变体显式传 `--enable-shared --disable-static` 或
    `--enable-static --disable-shared`，产物声明 `lib/libmpdec.so` / `lib/libmpdec.a`；
    基础 artifacts 包含 `include/mpdecimal.h` 与 `lib/pkgconfig/libmpdec.pc`。
- 版本选择：GitHub 有 `v2.0.2` tag，但其归档内 `package.xml` / `php_decimal.h` 版本仍为
  2.0.1 且无 GitHub release；本项目采用正式 release `v2.0.1`。2.0.2 的差异仅是测试与
  Windows 配置修正，Linux 源码无差异。

## 落点

- 新增 `packages/dep/libmpdec/{package.toml,source.toml,libmpdec.star}`；
- 新增 `packages/components/php/decimal/{package.toml,source.toml,decimal.star}`：
  `modes = ["static", "shared"]`、`needs = ["libmpdec"]`、
  `configure = ["--enable-decimal", "--with-libmpdec-path={dep:libmpdec}"]`、
  ini `20-decimal.ini`，compat 2.0 = PHP 8.2～8.6；
- Bundle：待 8.2～8.6 矩阵完成后写入 `php@` / `php-full-ext@` 的顶层线与 `[deps]`
  `libmpdec = "4.0"`，full-ext `[default_components]` 加入 `decimal`；
  `php-zts-embed@8.6` 顶层线与依赖同步；
- 文档：`docs/manual/PHP.md`、`docs/design/PHP-8.6-EXTENSIONS.md`、
  `docs/plan/static-php-cli-剩余扩展接入方案.md`。

## 日志与记录

- 矩阵脚本：`tests/ci/history/20261224-1135-ext-decimal/test.sh`；
- 日志目录：`/tmp/opencode/decimal-logs/`（首轮 8.2/8.5/8.6）、
  `/tmp/opencode/decimal-logs2/`（补全 8.2/8.3/8.4/8.6 各模式）；
- 首次手工构建日志：`/tmp/opencode/decimal-install-85-static.log`、
  `decimal-install-85-shared.log`、`decimal-install-8.2-shared.log`、
  `decimal-install-8.6-shared.log`；
- 构建根：`/home/z/testphp/build`；共享 opt：`/home/z/testphp/phprtv3/.phprt/opt`。
