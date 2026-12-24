2026-12-24 C3 首项：接入 PECL uuid 1.3.0 与树内 libuuid 1.0.3（static-php fork）。

源码分析与实现：
- `packages/dep/libuuid/`：来源 `static-php/libuuid` 固定提交
  `5f76e5009851bcf50b2da39fb957c5bee40160cf`（AC_INIT 1.0.3，CMake），sha256
  `41f065b758d23ee718f43b3d81301ddf7fecc74c1c561247553f5616cc8c5390`；
  script flow 调 CMake 构建 shared/static，安装 `include/uuid/uuid.h`、
  `lib/libuuid.a|so` 与 `lib/pkgconfig/uuid.pc`（版本 1.0.3）。
- `packages/components/php/uuid/`：PECL `uuid` 1.3.0（sha256
  `b7af055e2c409622f8c5e6242d1c526c00e011a93c39b10ca28040b908da3f37`），
  `modes = ["static", "shared"]`、`needs = ["libuuid"]`、
  `configure = ["--with-uuid={dep:libuuid}"]`、ini `20-uuid.ini`；compat 7.4～8.6。
- `prepare`：
  - `config.m4` 的目录扫描在显式 `--with-uuid` 命中后 `break`，避免宿主 `/usr`
    下 libuuid 覆盖树内前缀；
  - PHP 7.4 的 `PHP_CHECK_FUNC_LIB` 运行探测代码为隐式 int 的 `main()`，GCC 15
    会判错，导致 `HAVE_UUID_TYPE/VARIANT/TIME` 未定义；7.4 直接写这三个
    `AC_DEFINE`（树内 fork 只提供这些基础函数）。
- 与上游 util-linux 2.41 的比较、缺失可选 API 的说明见同目录 `analysis.md`。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层加入 `uuid = "1.3"` 与
  `[deps] libuuid = "1.0"`，full-ext `[default_components]` 加入 `uuid`；
  `php-zts-embed@8.6` 同步顶层线与依赖。

验证结果：
- 最小安装矩阵（`tests/ci/history/20261224-1105-ext-uuid/test.sh`，
  `--disable-default-component all --component uuid`，PHP 7.4～8.6 各 shared + `--static`）：
  16/16 PASS。每项校验 `uuid` 模块加载、`uuid_create` / `uuid_is_valid` /
  `uuid_compare` / `uuid_is_null` / `uuid_type` / `uuid_variant` / `uuid_parse` /
  `uuid_unparse` / `uuid_time`，state 记录组件与依赖，8.5/8.6 另跑 `audit`；
  shared `uuid.so` 的 `libuuid.so` 解析到树内 `lib/phprt/libuuid.so`，static
  `myphp -n` 加载且 `ldd bin/php` 不链接 `libuuid`。
  日志：`/tmp/opencode/uuid-logs/*.log` 与 `*-audit.json`。
- PHP 8.5 `--static --lto` 最小验证：在 `phprtv3` 根复用 `.phprt/opt` 执行
  `--disable-default-component all --component uuid --static --lto --sapi cli` 成功；
  `ldd bin/php` 仅 libm/libgcc_s/libc，`readelf -S` 无 `.gnu.lto`，`-n` 下 uuid 全部
  函数可用并跑通 smoke。此验证同时发现并修复了 PHP 7.4～8.5 LTO profile 的
  `LDFLAGS` 覆盖构建环境依赖 `-L` 的问题，记录见
  `tests/ci/history/20261224-1120-php85-lto-static/note.md`。
- `audit php@8.5` / `php@8.6`：`component:uuid` 的 `--with-uuid` 为 configure，
  stale 为空（整体 audit 仍受其它未解压组件影响，与本次无关）。
  日志：`/tmp/opencode/uuid-logs/uuid-8.5-*-audit.json`、`uuid-8.6-*-audit.json`。

未测 / 边界：
- libuuid fork 不含可选 `uuid_generate_md5` / `uuid_generate_sha1` / `uuid_time64` /
  RFC 9562 v6/v7；PECL 对应 `.phpt` 用例会 skip（基础 API 已实测）。
- 未跑 `php-full-ext@8.6` 完整静态安装与 ZTS 变体；C2 四项保持待验证状态。
