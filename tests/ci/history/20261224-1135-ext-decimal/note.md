2026-12-24 C3 第二项：接入 PECL/上游 decimal 2.0.1 与树内 libmpdec 4.0.1。

源码分析与实现：
- `packages/dep/libmpdec/`：mpdecimal 4.0.1（sha256
  `96d33abb4bb0070c7be0fed4246cd38416188325f820468214471938545b1ac8`），autoconf
  构建；shared 传 `--enable-shared --disable-static`，static 传
  `--enable-static --disable-shared`，关闭 libmpdec++ 与文档；安装 `mpdecimal.h`、
  `libmpdec.so`/`libmpdec.a`、`libmpdec.pc`。
- `packages/components/php/decimal/`：ext-decimal 2.0.1（tag v2.0.1，sha256
  `dee6cd0fa9df69f1640556a8b9fe23444d89a84e4f1e40a2ade1df4583b582d3`），
  `modes = ["static", "shared"]`、`needs = ["libmpdec"]`、
  `configure = ["--enable-decimal", "--with-libmpdec-path={dep:libmpdec}"]`、
  ini `20-decimal.ini`；compat 2.0 = PHP 8.2～8.6。
- `prepare`：
  - 静态折叠入口符号：`php_decimal.h` 声明 `phpext_decimal_ptr = &php_decimal_module_entry`，
    源码定义 `decimal_module_entry` 与 `ZEND_GET_MODULE(decimal)`；统一改成
    `php_decimal_module_entry` / `ZEND_GET_MODULE(php_decimal)`，shared/static 均可用；
  - PHP 8.6 删除 `ZEND_PARSE_PARAMS_THROW`：`src/params.h` 改用
    `ZEND_PARSE_PARAMETERS_START(min, max)`；
  - PHP 8.6 删除 `INI_INT`：`php_decimal.c` 改用
    `zend_ini_long_literal("opcache.optimization_level")`。
- 与上游 2.0.2 的差异与版本选择见同目录 `analysis.md`（2.0.2 无 release 且仅测试 /
  Windows 配置变化，按 2.0.1 接入）。
- Bundle：8.2～8.6 `php@` / `php-full-ext@` 顶层加入 `decimal = "2.0"` 与
  `[deps] libmpdec = "4.0"`，full-ext `[default_components]` 加入 `decimal`；
  `php-zts-embed@8.6` 同步顶层线与依赖。

验证结果：
- 最小安装矩阵覆盖 PHP 8.2～8.6 各 shared + `--static`，全部通过：
  - 8.2 shared/static、8.5 shared、8.6 shared：首轮日志
    `/tmp/opencode/decimal-install-*.log` 与 `/tmp/opencode/decimal-logs*`；
  - 8.2 static、8.3 shared/static、8.4 shared/static（以及补跑记录）：
    `/tmp/opencode/decimal-logs2/`；8.4 / 8.6 static 用与当时并行工作区匹配的
    binary/resources 快照补测通过；
  - 8.5 static 另带 `--lto` 验证通过（`ldd bin/php` 仅 libm/libgcc_s/libc，无
    `.gnu.lto` 残留）。
- 每项检查 state 只记录 `component:decimal` 与 `dep:libmpdec` 对应变体；shared
  `decimal.so` 的 `libmpdec.so.4` 解析到树内 `lib/phprt/libmpdec.so.4`，static
  `myphp -n` 加载 decimal 且 `ldd bin/php` 不链接 `libmpdec`。
- PHP 烟测：`Decimal::valueOf`、`Decimal\Decimal::add`/`trim`/`isInteger`、
  `Decimal\Rational::valueOf` / `Decimal\Number` 等通过；`--ri decimal` 显示
  decimal 2.0.1 / libmpdec 4.0.1。
- `audit php@8.5` / `php@8.6`：`component:decimal` 的 `--enable-decimal` 与
  `--with-libmpdec-path` 均为 configure，stale 为空；日志
  `/tmp/opencode/decimal-logs2/decimal-audit-*.json`。

未测 / 边界：
- 未跑 `php-full-ext@8.6` 完整静态安装与 ZTS 变体；`php-full-ext@8.6` / `php@8.2`
  只做 plan / bundle 检查；
- 上游 `v2.0.2` 为无 release 的 tag（package.xml / 头文件版本仍 2.0.1），未采用；
- 以上测试后并行工作区新增了 Clang/compiler 相关改动，后续需要以最终主线重跑一次。
