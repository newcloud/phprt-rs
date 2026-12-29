2026-12-29 接入 PIE 候选 PECL timezonedb 2026.6（PHP 7.4～8.6）。

源码与实现：
- 来源 `https://pecl.php.net/get/timezonedb-2026.6.tgz`，sha256
  `17241d407602c04083b27d469b9c3362558bdac5e62b5940ac3dfdc430686d00`；上游索引
  `https://pecl.php.net/rest/r/timezonedb/allreleases.xml` 取 stable；缓存
  `/home/z/testphp/downloads/php-timezonedb/timezonedb-2026.6.tgz`。2026.6 对应
  IANA tzdata 2026f，发布日期 2026-10-29。
- `config.m4` 只有 `--enable-timezonedb`；无外部库、无 `needs`、无 `prepare`。
  编译只有 `timezonedb.c`，但包含约 6.48MB 的生成头文件 `timezonedb.h`（598 个时区），
  压缩包约 630 KB。
- 新增 `packages/components/php/timezonedb/`：
  - `package.toml`：compat `2026` 覆盖 7.4～8.6；按年份为版本线，artifact `2026.6`。
  - `source.toml`：`2026` 线 / 2026.6，version 正则匹配 `YYYY.N`，join 拼
    `https://pecl.php.net/get/timezonedb-{link}.tgz`。
  - `timezonedb.star`：`modes = ["static", "shared"]`、`modules = ["timezonedb"]`、
    `tools = [tool("autoconf", min = "2.68")]`、configure `--enable-timezonedb`、
    ini `20-timezonedb.ini`。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加入
  `timezonedb = "2026"`；各 full-ext 的 `[default_components]` 加入 `timezonedb = {}`；
  无新增 `[deps]`。
- 烟测：新增 `tests/php-ext/timezonedb.php`，断言扩展加载、`phpversion('timezonedb')`
  为 `2026.6`、`timezone_version_get()` 为 `2026.6`、`DateTimeZone::listIdentifiers()`
  数量与 UTC / Asia/Shanghai / Europe/Kyiv、UTC 与 Asia/Shanghai 偏移、
  `strtotime` / `date` 与 `timezone_abbreviations_list()`；矩阵脚本自动执行。
- 上游 `timezonedb.c` 没有对外函数，`MINIT` 调用 `php_date_set_tzdb()`；PHP 的
  `php_date_set_tzdb()` 只在扩展数据库版本高于内置 timelib 时替换（如 PHP 8.6.1 内置
  2026.03，2026.6 更高）。

验证结果：
- 最小矩阵（`--disable-default-component all --component timezonedb`，离线，JOBS=3 /
  PARALLEL=6）：
  - shared：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 全部 PASS，
    日志 `/home/z/testphp/tzdb-test-shared/logs/`，总日志 `/tmp/opencode/tzdb-shared.log`；
  - `STATIC=1`（PHP `--static` fold）：同样 8 个系列全部 PASS，
    日志 `/home/z/testphp/tzdb-test-static/logs/`，总日志 `/tmp/opencode/tzdb-static.log`；
  - 各系列 smoke 日志均为 `PHP <版本> smoke OK` + `timezonedb smoke ok`，无 warning /
    notice / deprecated / error。
- 8.5 单独 shared 验证先通过（`/home/z/testphp/tzdb-test-85/logs/`，
  `/tmp/opencode/tzdb-85.log`），随后跑完整 8 系列。
- `php-full-ext@8.6`、`php-zts-embed@8.6 --component timezonedb` 的 `plan` 均通过并包含
  `component:timezonedb`；full-ext 的 timezonedb 来自 `[default_components]`。
- `audit php@8.5` / `audit php@8.6` 的 `component:timezonedb`：`--enable-timezonedb`
  处置为 `configure`，`stale` / `features` 为空。两次完整 audit 退出码为 1，原因是
  隔离 build 目录中其他组件源码未解压（8.5 报 46 项、8.6 报 34 项），与 timezonedb
  无关。
- 回归检查：`python3 scripts/check-bundles.py` 通过；`git diff --check` 通过。

未测 / 边界：
- 上游包没有 PHPT（package.xml 只列源码和文档文件）。
- 未跑 `php-full-ext@8.6` 完整安装、ZTS 变体。
- `php_date_set_tzdb()` 只在扩展版本高于 PHP 内置 tzdb 时生效；若 PHP 后续补丁自带
  更新 tzdata，扩展会加载但不会覆盖内置数据库。
- 生成头文件约 6.5MB，静态 fold 会明显增加 PHP 编译时间和产物体积。
