# PECL uuid 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-uuid.yml` 与
`config/pkg/lib/libuuid.yml`；源码缓存位于 `/home/z/testphp/downloads/php-uuid/` 与
`/home/z/testphp/downloads/libuuid/`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `uuid` 1.3.0（PECL `uuid`，作者 Hartmut Holzgraefe / Remi Collet） |
| 上游地址 | `https://pecl.php.net/get/uuid-1.3.0.tgz` |
| sha256 | `b7af055e2c409622f8c5e6242d1c526c00e011a93c39b10ca28040b908da3f37` |
| 归档内容 | 根 `package.xml` + `uuid-1.3.0/`（`config.m4`、`uuid.c`、`php_uuid.h`、`uuid.stub.php`、`tests/`） |
| PHP 要求 | `package.xml` 最低 PHP 7.0.0；本项目按 7.4～8.6 声明并实测 |
| 依赖 | 新增 `packages/dep/libuuid`，版本线 1.0，补丁 `1.0.3-5f76e50`（fork AC_INIT 版本 1.0.3 + 固定提交） |
| 依赖源码 | `https://github.com/static-php/libuuid/archive/5f76e5009851bcf50b2da39fb957c5bee40160cf.tar.gz` |
| 依赖 sha256 | `41f065b758d23ee718f43b3d81301ddf7fecc74c1c561247553f5616cc8c5390` |

## libuuid：static-php-cli fork 与上游 util-linux 比较

比较对象：

- `static-php/libuuid` 固定提交 `5f76e5009851bcf50b2da39fb957c5bee40160cf`
  （2025-06-23，仓库描述为 libuuid + CMake 支持，`configure.ac` 版本 1.0.3）；
- 上游 util-linux 2.41 `libuuid/src/`（`uuid.h`、`libuuid.sym` 等）。

| 项 | static-php fork | 上游 util-linux 2.41 |
| --- | --- | --- |
| 构建系统 | 独立最小 `CMakeLists.txt`，只需 CMake | 集成在 util-linux 顶层 autotools / meson 中 |
| 源文件 | `clear/compare/copy/gen_uuid/isnull/pack/parse/randutils/unpack/unparse/uuid_time` + 私有 `uuidP.h` / `uuidd.h` | 同左，另含 `predefined.c`、`libuuid.sym`、`Makemodule.am` 等 |
| 基础 API | `uuid_generate*`、`uuid_parse/unparse*`、`uuid_compare/copy/clear/isnull/time`、`uuid_type`、`uuid_variant` | 同左 |
| 高级 API | 不含 `uuid_generate_md5` / `uuid_generate_sha1` / `uuid_time64` / RFC 9562 v6/v7 | 含这些函数与符号版本 `UUID_2.31` / `UUID_2.40` / `UUID_2.41`，`UUID_TYPE_DCE_TIME_V6/V7` 等常量 |
| 库产物 | 无 SOVERSION / install() 规则；static-php-cli 手工复制 `libuuid.a`、`uuid.h` 并生成 `uuid.pc` | `libuuid.so.1`、版本化符号、`uuid.pc`、pkg-config 与安装规则完整 |

选择 fork 的原因：

- PECL `uuid` 的 `config.m4` 把高级函数当成可选能力逐项探测（`PHP_CHECK_FUNC_LIB`），
  `uuid.c` / `uuid.stub.php` / arginfo 都用 `HAVE_UUID_*` 或 `UUID_TYPE_DCE_TIME_V6/V7`
  条件编译；缺少时只少对应函数/常量，基础 API 编译与运行不受影响。
- 上游 util-linux 需要构建整套 util-linux（或至少其顶层 autotools / meson 配置与
  私有头文件生成），依赖和构建面远大于一个扩展；static-php-cli 也使用该 fork。
- 代价：`uuid_generate_md5`、`uuid_generate_sha1`、`uuid_time64`、`UUID_TYPE_TIME_V6/V7`
  等不提供；对应 PECL `.phpt` 用例会 skip，需在验证记录中注明。

## PECL uuid config.m4 与兼容处理

- 选项：`--with-uuid[=DIR]`（`PHP_ARG_WITH`），配 `needs = ["libuuid"]`，
  configure 传 `--with-uuid={dep:libuuid}`。
- 目录探测：上游 `config.m4` 用 `for dir in $PHP_UUID /usr/local /usr`，后命中的
  存在头文件的目录会覆盖显式目录；如果宿主装了 `libuuid-devel`，共享/静态构建可能
  链到系统库。`prepare` 在显式目录命中后加 `break`（幂等标记
  `phprt: keep explicit uuid dir`），确保用树内库。
- PHP 7.4 + GCC 15 的 `PHP_CHECK_FUNC_LIB`：PHP 7.4 的 `build/php.m4` 运行探测代码
  是 `main() { return (0); }`（隐式 int），GCC 15 把 implicit-int 当错误，导致探测
  全部失败，`config.h` 不定义 `HAVE_UUID_TYPE` / `HAVE_UUID_VARIANT` /
  `HAVE_UUID_TIME`，扩展加载后缺少 `uuid_type()` 等函数。`prepare` 仅对 PHP 7.4
  把六个 `PHP_CHECK_FUNC_LIB` 调用替换为树内 fork 实际提供的三个
  `AC_DEFINE`（type/variant/time）；PHP 8.0+ 的宏已写 `int main()`，不需要补丁。
- 扩展选项审计：上游只有 `--with-uuid`（对外 configure 处置），无 ignored 项。
- 1.3.0 在 PHP < 8.0 使用 `uuid_legacy_arginfo.h`，8.0+ 使用 `uuid_arginfo.h`；
  `config.m4` 的 `PHP_NEW_EXTENSION(uuid, uuid.c, $ext_shared)` 支持 shared 与
  static fold。

## 落点

- 新增 `packages/dep/libuuid/{package.toml,source.toml,libuuid.star}`：
  - dep 不接受 `prepare`；fork 没有 install() 规则，因此用 `script` flow 调用
    CMake，显式安装 `include/uuid/uuid.h`、`lib/libuuid.a` 或 `lib/libuuid.so`，
    并由 `uuid.pc.in` 生成 `lib/pkgconfig/uuid.pc`（版本写 1.0.3）；
  - `shared` / `static` 变体分别传 `-DBUILD_SHARED_LIBS=ON/OFF`，基础 artifacts
    含头文件与 `.pc`，变体 artifacts 分别是 `lib/libuuid.so` / `lib/libuuid.a`；
  - 构建前先删旧的 `libuuid.a` / `libuuid.so`，避免复用目录时误装另一变体。
- 新增 `packages/components/php/uuid/{uuid.star,package.toml,source.toml}`：
  - `modes = ["static", "shared"]`、`needs = ["libuuid"]`、
    `configure = ["--with-uuid={dep:libuuid}"]`、ini `20-uuid.ini`；
  - compat `1.3` 覆盖 7.4～8.6，依赖约束 `libuuid = ["1.0"]`；
  - 源码段默认 `php-uuid`，与 dep `libuuid` 分属组件/依赖作用域。
- Bundle：待验证完成后写入 `php@7.4..8.6`、`php-full-ext@7.4..8.6` 的
  `[components]` / `[deps]` / full-ext `[default_components]`，以及
  `php-zts-embed@8.6` 的顶层线与依赖。
- 文档：`docs/manual/PHP.md`、`docs/design/PHP-8.6-EXTENSIONS.md`、
  `docs/plan/static-php-cli-剩余扩展接入方案.md` 同步。

## 日志与记录

- 矩阵脚本：`tests/ci/history/20261224-1105-ext-uuid/test.sh`；
- 日志目录：`/tmp/opencode/uuid-logs/`（每个系列/模式有 install、smoke、8.5/8.6
  audit JSON）；首次手工构建日志：`/tmp/opencode/uuid-build-85.log`、
  `uuid-build-85-static.log`、`uuid-build-74.log`；
- 构建根：`/home/z/testphp/build`；共享 opt：`/tmp/opencode/scope-opt`；
  临时安装根：`/tmp/opencode/uuid-roots/`。
