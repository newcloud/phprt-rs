# timezonedb 2026.6 源码与接入分析（2026-12-29）

## 来源

| 项 | 值 |
| --- | --- |
| 扩展 | PECL `timezonedb` |
| 版本线 / 补丁 | `2026` / 2026.6（对应 IANA tzdata 2026f） |
| 下载地址 | `https://pecl.php.net/get/timezonedb-2026.6.tgz` |
| sha256 | `17241d407602c04083b27d469b9c3362558bdac5e62b5940ac3dfdc430686d00` |
| 上游索引 | `https://pecl.php.net/rest/r/timezonedb/allreleases.xml`（stable） |
| 许可 | PHP License |
| 本地缓存 | `/home/z/testphp/downloads/php-timezonedb/timezonedb-2026.6.tgz`（另放 `downloads/timezonedb/` 备查） |

上游版本号是 `YYYY.N`（例如 2026.6 对应 tzdata 2026f，发布日期 2026-10-29）；
`source.toml` 以年份 `2026` 为版本线，`belongs_to_line("2026.6", "2026")` 成立，
后续同年 `2026.x` 走同线补丁；跨年再新增线。

## 上游 configure 与源码布局

- `config.m4` 只有 `PHP_ARG_ENABLE(timezonedb, ...)` / `--enable-timezonedb`，编译
  `timezonedb.c`，追加 `-I$prefix/include/php/ext/date/lib`；无外部库、无 `needs`、
  无 `prepare`。
- 源码：`timezonedb.c` 约 129 行 / 3.3 KB，`php_timezonedb.h` 约 1 KB，
  `timezonedb.h` 是约 6.48 MB 的生成文件（598 个时区的索引与打包 tzdata，压缩包约 630 KB）。
- `timezonedb.h` 按 `TIMELIB_SUPPORT_SLIM_FILE` 在新 slim 索引和旧索引之间选择；
  `timezonedb.c` 用宏把 `timezonedb_builtin`、`timezonedb_idx_builtin`、
  `timelib_timezone_db_data_builtin` 改名为 `*_external`，避免静态 fold 时与 PHP
  内置 timelib 数据符号重复。
- 上游 package.xml 最低要求 PHP 5.4.0；`PHP_VERSION_ID >= 70000` 定义
  `TIMELIB_SUPPORTS_V2DATA`，兼容 7.4～8.6。无平台限制（带 `config.w32`）。

## 运行行为要点

- 模块没有对外函数：`timezonedb_functions[]` 是空表；模块依赖 `standard` 和 `date`。
- `MINIT(timezonedb)` 调用 `php_date_set_tzdb(&timezonedb_external)`；PHP 的
  `ext/date/php_date.c` 中该函数只在 `tzdb->version > builtin->version` 时替换
  `php_date_global_timezone_db`（本地 PHP 8.6.1 内置 timelib 为 `2026.03`，2026.6
  更新，所以会替换）。若 PHP 内置版本已更高，扩展仍加载但不覆盖。
- 生效后 `timezone_version_get()`（`date` 扩展函数）返回 `DATE_TIMEZONEDB->version`，
  即 `2026.6`；`phpversion('timezonedb')` 为 `2026.6`；`phpinfo()` / `--ri timezonedb`
  显示 `Alternative Timezone Database => enabled` 与版本 `2026.6`。
- 没有 INI 配置；`timezonedb` 自身无业务 API，验证点是版本替换和 `DateTimeZone` /
  `date` 行为正常。

## 组件与 bundle 落点

- `packages/components/php/timezonedb/`
  - `package.toml`：compat `2026` 覆盖 7.4～8.6。
  - `source.toml`：`2026` 线 artifact 2026.6。
  - `timezonedb.star`：`modes = ["static", "shared"]`、`modules = ["timezonedb"]`、
    `tools = [tool("autoconf", min = "2.68")]`、configure `["--enable-timezonedb"]`、
    ini `20-timezonedb.ini`。
- bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `timezonedb = "2026"`；各 full-ext `[default_components]` 加入 `timezonedb = {}`；
  无新增 `[deps]`。

## 验证方式

- 矩阵：`tests/ci/php-ext-matrix.sh --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" timezonedb`
  在最小安装（`--disable-default-component all`）下跑 shared 与 `STATIC=1`（PHP `--static`
  fold），共 16 个用例。
- 功能烟测：`tests/php-ext/timezonedb.php`（矩阵自动执行）断言扩展加载、
  `phpversion('timezonedb') === '2026.6'`、`timezone_version_get() === '2026.6'`、
  `DateTimeZone::listIdentifiers()` 含 UTC / Asia/Shanghai / Europe/Kyiv、UTC 与
  Asia/Shanghai 偏移、`strtotime` / `date` 行为和 `timezone_abbreviations_list()`。
- 上游包没有 PHPT 测试（`package.xml` contents 只有源码和文档），无上游测试可跑。
