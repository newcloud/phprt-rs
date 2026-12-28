2026-12-28 接入 PIE 候选 PECL xattr 1.4.2（仅 Linux，7.4～8.6）。

源码与实现：
- 来源 `https://pecl.php.net/get/xattr-1.4.2.tgz`，sha256
  `b9e3183e362e1a9e7977330b48111f5771b9c1417fd240c01ae22812efd172d1`；
  上游索引 `https://pecl.php.net/rest/r/xattr/allreleases.xml` 取 stable；
  缓存 `/home/z/testphp/downloads/php-xattr/xattr-1.4.2.tgz`。
- `config.m4` 只检查 `sys/xattr.h`，无外部库；configure 只有 `--with-xattr`。
  1.3.0 起改用 glibc xattr 接口，不依赖 libattr；1.4.2 changelog 记录修复 PHP 8.6
  测试。仅 Linux，组件和 compat 都声明 `target_os = "linux"`。
- 新增 `packages/components/php/xattr/`：
  - `package.toml`：compat `1.4` 覆盖 7.4～8.6，`platform = cfg(target_os = "linux")`；
  - `source.toml`：1.4 线 / 1.4.2；
  - `xattr.star`：`modes = ["static", "shared"]`、`modules = ["xattr"]`、
    `tools = [tool("autoconf", min = "2.68")]`、`configure = ["--with-xattr"]`、
    ini `20-xattr.ini`；无 `needs`、无 `prepare`、无 `[deps]`。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加入
  `xattr = "1.4"`；各 full-ext 的 `[default_components]` 加入 `xattr`。
- 烟测：新增 `tests/php-ext/xattr.php`，覆盖常量、`xattr_supported`、
  `xattr_set/get/list/remove`、`XATTR_USER` / `XATTR_ALL`、`XATTR_CREATE` /
  `XATTR_REPLACE`、二进制值含 NUL、缺失属性返回 false 且无 warning、缺失路径错误
  路径；矩阵脚本自动执行。

验证结果：
- 最小矩阵（`--disable-default-component all --component xattr`，离线）：
  - shared：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 全部 PASS，
    日志 `/home/z/testphp/xattr-test-shared/logs/`，总日志
    `/tmp/opencode/xattr-shared.log`；
  - `STATIC=1`（PHP `--static` fold）：同样 8 个系列全部 PASS，
    日志 `/home/z/testphp/xattr-test-static/logs/`，总日志
    `/tmp/opencode/xattr-static.log`；
  - 每个系列 smoke 日志含 `PHP <版本> smoke OK` 与 `xattr smoke ok`，无 warning /
    notice / FAIL。
- `php-full-ext@8.6`、`php-zts-embed@8.6` 的 `plan` 通过并包含 `component:xattr`。
- `audit php@8.5` / `audit php@8.6` 的 `component:xattr`：
  `source` 已解压，`--with-xattr` 处置为 `configure`，`stale` / `features` 为空。
  两次完整 audit 命令退出码为 1，原因是本机隔离 build 目录里其他组件源码未解压
  （8.5 报 44 项、8.6 报 32 项未通过），与 xattr 无关；JSON 中 `component:xattr`
  本身无 missing/stale 项。
- 回归检查：`python3 scripts/check-bundles.py` 通过；`git diff --check` 通过；
  `python3 scripts/check-docs.py check` 仅报预存断链
  `docs/history/completed/PARENT-CONSTRAINTS.md -> ../../plan/STATIC-LTO.md`。
- 未测 / 边界：未跑上游 4 个 PHPT（`003-set-get-link.phpt` 需要 root 且预期输出含
  `security.selinux`，依赖 SELinux 属性）；未跑 `php-full-ext@8.6` 完整安装、
  ZTS 变体和显式 `xattr=mode:static` 独立安装（矩阵已覆盖产品 `--static` fold）；
  仅 Linux 支持；`xattr_supported()` 在文件不存在或无权限时上游 `RETURN_NULL()`
  与声明的 bool 返回类型不一致，属于上游既有行为。
