2026-12-24 C3 第四项：接入 PECL simdjson 4.0.0。

源码分析与实现：
- 来源 `https://pecl.php.net/get/simdjson-4.0.0.tgz`，sha256
  `1fb48fe579ff0b6b8f991f236c0caed1645f672baa2abf7b3f8c9f21488119c8`；缓存在
  `/home/z/testphp/downloads/php-simdjson/simdjson-4.0.0.tgz`。
- 无外部依赖库，随包 `src/simdjson.cpp` / `src/simdjson.h` 自带 C++17 simdjson；
  `config.m4` 通过 `PHP_REQUIRE_CXX()` 链接 `-lstdc++`，只提供 `--enable-simdjson`
  （无 debug/with 选项）。
- 新增 `packages/components/php/simdjson/{package.toml,source.toml,simdjson.star}`：
  `modes = ["static", "shared"]`、无 `needs`、configure `--enable-simdjson`、ini
  `20-simdjson.ini`；compat 4.0 = PHP 7.4～8.6。
- `prepare`：
  - 上游用 `$PHP_CONFIG --vernum` 探测 PHP 版本；static fold 在 PHP 自身 configure
    内运行，不保证有 `$PHP_CONFIG`，改为同时检查 `$PHP_CONFIG` / `$PHP_VERSION_ID`，
    有 `PHP_VERSION_ID` 时直接使用，否则回退 `$PHP_CONFIG --vernum`（幂等 `sed`）。
  - 所有系列在 `simdjson_deps[]` 加入 `ZEND_MOD_REQUIRED("spl")` + `ZEND_MOD_END`：
    static fold 下模块注册顺序会让 `simdjson` 的 MINIT 早于 `spl`，
    `spl_ce_RuntimeException` 为空，`SimdJsonException` 会丢失父类（`getMessage()`
    不可用并报动态属性弃用）；shared 中 SPL 已内置启动，显式依赖同样无副作用。
  - PHP 8.6 移除 `EMPTY_SWITCH_DEFAULT_CASE()` 宏：把
    `src/simdjson_bindings.cpp` 两处调用替换为等价的
    `default: ZEND_UNREACHABLE(); break;`。
- Bundle：`simdjson = "4.0"` 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线与
  `php-zts-embed@8.6`；full-ext `[default_components]` 加入 `simdjson`（8.6 默认扩展
  数 75，外部扩展 26）；`scripts/check-bundles.py` 通过。

验证结果：
- 最小矩阵 `test.sh`：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 各 shared + `--static`，
  16/16 通过（日志 `/tmp/opencode/simdjson-matrix-logs2/`，矩阵输出
  `/tmp/opencode/simdjson-logs/matrix-run2.out`；首轮 `/tmp/opencode/simdjson-logs/matrix-run1.out`
  暴露 spl 依赖问题后修复并重跑）。
  - 烟测（`smoke.php`）：`simdjson_is_valid()`（合法/非法）、`simdjson_decode()`
    关联数组与对象、标量/数组/嵌套对象、`simdjson_key_value()`（含前导 `/` 与关联
    参数）、`simdjson_key_exists()`、`simdjson_key_count()` = 5、非法 JSON 抛
    `SimdJsonException` 且 `getMessage()` 非空、depth=0 抛 `SimdJsonValueError`、
    `SimdJsonException` / `SimdJsonValueError` 父类检查；`--ri simdjson` 显示
    `Version => 4.0.0` 与 `simdjson support => enabled`。
  - shared：`etc/conf.d/20-simdjson.ini` 存在，`simdjson.so` 的 `ldd` 只依赖系统
    基础库（`libstdc++` / `libm` / `libc` / `libgcc_s`，无 not found）。
  - static：无 ini，`php -n -m` 有 simdjson，`bin/php` 的 `ldd` 无 not found
    （C++ 运行库 `libstdc++` / `libgcc_s` 仍为系统基础库）。
  - 8.5 / 8.6 `audit`：`component:simdjson` 的 `--enable-simdjson`=configure，
    `stale` 为空。
- 测试脚本把 PHP 7.4～8.1 产品固定带入的 `libxcrypt` 误断言为多余依赖的问题已修正
  （不是 simdjson 依赖；state 只检查 simdjson 自身字段）。

未测 / 边界：
- 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体（只做 bundle 检查与最小矩阵）；
- 没有运行 `cargo test`，未恢复已删除的集成测试；C2 完整矩阵继续暂停。

补充验证（PHP 8.5 `--lto --static`）：
- 命令：在 `/home/z/testphp/phprtv3` 根执行
  `phprt install php@8.5 --reset --disable-default-component all --component simdjson
  --sapi cli --lto --static --no-refresh --offline --parallel 12`，使用 GCC 15.3.1 +
  `-flto=auto -ffat-lto-objects` 与 liblto_plugin；日志
  `/tmp/opencode/simdjson-logs/php85-lto-static.log`。
- 结果：构建成功；`state.lto.product.enabled = true`、`state.default_static = true`，
  `component:simdjson` 为 static；`php -n -m` 含 `simdjson`；
  `readelf -S bin/php` 无 `.gnu.lto` 残留；`ldd bin/php` 仅 `libstdc++.so.6` /
  `libm` / `libgcc_s` / `libc`；`--ri simdjson` 显示 4.0.0，`smoke.php` 通过
  （含 `SimdJsonException` / `SimdJsonValueError` 父类检查）。
- 按用户要求只测 PHP 8.5，未测其他系列的 LTO。

补充验证（PHP 8.5 LTO static 上游 PHPT）：
- 用安装树 `.phprt/php-8.5.14/bin/php -n` 和 PHP 源码树的 `run-tests.php`
  运行 `ext/simdjson/tests`（48 个用例，日志 `/tmp/opencode/simdjson-logs/php85-lto-phpt.log`）。
- 结果：47 PASS，1 SKIP（`32bit_support.phpt` 仅 32 位平台），0 FAIL / 0 WARN；
  覆盖 `simdjson_decode` 全类型/深度/异常/参数校验、`simdjson_is_valid`、
  `key_value` / `key_exists` / `key_count` 及 `compat/` 下 22 个 JSON 兼容用例。
- 另运行 `tests/ci/history/20261224-1914-ext-simdjson/smoke.php`：通过。
