# PECL simdjson 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-simdjson.yml` 与
`src/Package/Extension/simdjson.php`；源码缓存位于
`/home/z/testphp/downloads/php-simdjson/simdjson-4.0.0.tgz`，解压副本在
`/tmp/opencode/simdjson-src/simdjson-4.0.0/`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `simdjson` 4.0.0（PECL，Apache-2.0） |
| 上游地址 | `https://pecl.php.net/get/simdjson-4.0.0` |
| sha256 | `1fb48fe579ff0b6b8f991f236c0caed1645f672baa2abf7b3f8c9f21488119c8` |
| PHP 要求 | `package.xml` 写 PHP >= 7.0.0；按项目系列覆盖 PHP 7.4～8.6 |
| 依赖 | 无外部库；源码包自带 simdjson C++ 单头/实现（`src/simdjson.h`、`src/simdjson.cpp`） |
| 编译器 | README 要求 g++ >= 7 或 clang++ >= 6；`config.m4` 固定 `-std=c++17` |

4.0.0 是 PECL 最新稳定版（2022-10-19），提供 `simdjson_is_valid()`、
`simdjson_decode()`、`simdjson_key_value()`、`simdjson_key_exists()`、
`simdjson_key_count()`，以及 `SimdJsonException` / `SimdJsonValueError`。

## config.m4 与构建机制

- 唯一用户选项是 `--enable-simdjson`（`PHP_ARG_ENABLE`），默认不启用；配方传
  `configure = ["--enable-simdjson"]`。没有 `--with-*` 依赖选项，也没有 `--enable-debug`。
- `PHP_REQUIRE_CXX()` 调用 `AC_PROG_CXX` / `AC_PROG_CXXCPP` 并向链接库追加
  `-lstdc++`；PHP 产品的 toolchain 已声明 `gxx >= 9`，`_profile.star` 设置
  `CXX=g++`（Clang 适配由并行工具链处理）。
- `PHP_NEW_EXTENSION(simdjson, [php_simdjson.cpp src/simdjson_bindings.cpp
  src/simdjson.cpp], $ext_shared, ..., cxx)` 标为 C++ 源；三个文件
  `PHP_ADD_BUILD_DIR(src, 1)`，`PHP_ADD_MAKEFILE_FRAGMENT`，并安装头
  `php_simdjson.h` / `src/simdjson_bindings_defs.h`。
- `AX_CHECK_COMPILE_FLAG([-fvisibility=hidden], ...)` 在支持时追加隐藏符号，PHP 的
  autoconf 宏集提供该宏。
- 上游 `config.m4` 用 `php-config --vernum` 探测 PHP 版本：
  ```m4
  if test -z "$PHP_CONFIG"; then
    AC_MSG_ERROR([php-config not found])
  fi
  php_version=`$PHP_CONFIG --vernum`
  ```
  shared 走 standalone `phpize` 时 `$PHP_CONFIG` 可用；static fold 在 PHP 自身
  configure 内运行，不保证有 `$PHP_CONFIG`，但 `$PHP_VERSION_ID` 已由 PHP configure
  设置。`prepare` 把条件改为同时检查两者，并在 `PHP_VERSION_ID` 非空时直接使用它，
  否则回退到 `$PHP_CONFIG --vernum`（与 static-php-cli 的硬编码版本补丁等价但保持
  可移植），两个 `sed` 针对未修改的原行，重复执行幂等。
- 模块入口：`php_simdjson.h` 声明 `phpext_simdjson_ptr = &simdjson_module_entry`，
  `php_simdjson.cpp` 定义同名 `simdjson_module_entry` 且 `ZEND_GET_MODULE(simdjson)`，
  static fold 不需要 module entry 改名补丁。

## PHP 兼容与可能问题

- 代码按 `PHP_VERSION_ID` 处理 7.0/7.2/7.3/8.0 差异：`RETURN_THROWS` 在旧版本有
  回退定义，对象属性写入在 PHP 8.0+ 使用 `zend_std_write_property()`，
  `register_class_SimdJsonValueError` 在 8.0+ 继承 `zend_ce_value_error`、旧版本
  继承 `zend_ce_error`。
- PHP 8.6 的 `Zend/zend_API.h` 仍提供 `ZEND_BEGIN_ARG_WITH_RETURN_TYPE_INFO_EX`、
  `ZEND_ARG_TYPE_INFO`、`zend_std_write_property`、`zend_throw_error` 和
  `zend_register_internal_class_ex`；没有发现已删除的 `ZEND_PARSE_PARAMS_THROW` /
  `INI_INT` / `zval_dtor` / `XtOffsetOf` / `php_verror` 用法。
- 当前实现用 `zend_parse_parameters(ZEND_NUM_ARGS(), "SS|l", ...)` 而不是
  `ZEND_PARSE_PARAMETERS_START`，兼容旧 PHP。
- 实测追加两处兼容补丁：
  1. PHP 8.6 删除了 `Zend/zend_portability.h` 的 `EMPTY_SWITCH_DEFAULT_CASE()` 宏；
     `src/simdjson_bindings.cpp` 两处调用编译失败，8.6 系列替换为等价
     `default: ZEND_UNREACHABLE(); break;`。
  2. 所有系列的 static fold 下模块注册顺序可能让 `simdjson` 的 MINIT 早于 `spl`，
     导致 `spl_ce_RuntimeException` 仍为空，`SimdJsonException` 注册后丢失父类
     （`getMessage()` 不可用并产生动态属性弃用告警）；shared 模式下 SPL 已内置启动
     所以未暴露。`prepare` 对所有系列在 `simdjson_deps[]` 中加入
     `ZEND_MOD_REQUIRED("spl")` + `ZEND_MOD_END`，shared / static 都显式依赖 SPL。
- 其余 8.6 头文件 API 与 7.4～8.5 编译均通过；无需 module entry 改名或额外补丁。

## 落点

- 新增 `packages/components/php/simdjson/{package.toml,source.toml,simdjson.star}`：
  `modes = ["static", "shared"]`、无外部 `needs`、`configure = ["--enable-simdjson"]`、
  ini `20-simdjson.ini`、compat 4.0 = PHP 7.4～8.6。
- 验证通过后写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线，full-ext
  `[default_components]` 加入 `simdjson`，并同步 `php-zts-embed@8.6`。
- 文档更新 `docs/manual/PHP.md`、`docs/design/PHP-8.6-EXTENSIONS.md` 与父计划。

## 验证计划

- 最小矩阵：PHP 7.4～8.6 各 shared 和 `--static`，`--disable-default-component all
  --component simdjson --sapi cli`，复用 `.phprt/opt`。
- 共享库/静态产物检查：shared `simdjson.so` 依赖系统基础库（含 libstdc++，无树内
  依赖库），static `bin/php` 加载模块且不残留未满足动态依赖（C++ 运行库
  libstdc++ / libgcc_s 为系统基础库）；8.5 / 8.6 `audit`。
- 烟测：`simdjson_decode`（关联数组/对象）、`simdjson_is_valid`、
  `simdjson_key_value` / `simdjson_key_exists` / `simdjson_key_count`、
  非法 JSON 抛 `SimdJsonException`、深度非法抛 `SimdJsonValueError`。
- 结果与日志摘要写入同目录 `note.md`。
