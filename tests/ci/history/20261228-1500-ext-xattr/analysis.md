# xattr 1.4.2 源码与接入分析（2026-12-28）

## 来源

| 项 | 值 |
| --- | --- |
| 扩展 | PECL `xattr` |
| 版本线 / 补丁 | `1.4` / 1.4.2 |
| 下载地址 | `https://pecl.php.net/get/xattr-1.4.2.tgz` |
| sha256 | `b9e3183e362e1a9e7977330b48111f5771b9c1417fd240c01ae22812efd172d1` |
| 上游索引 | `https://pecl.php.net/rest/r/xattr/allreleases.xml` |
| 许可 | PHP License 3.01 |
| 本地缓存 | `/home/z/testphp/downloads/php-xattr/xattr-1.4.2.tgz`（phprt 以 `php-xattr` 作为缓存键） |

## 上游 configure 与源码布局

- `config.m4` 只声明 `PHP_ARG_WITH(xattr, ... --with-xattr)`，进入分支后
  `AC_CHECK_HEADER([sys/xattr.h])`；缺头文件时报
  `You need to install glibc development package`。
- 不调用 `PHP_CHECK_LIBRARY`，不链接 libattr；1.3.0 起改用 glibc 的
  `setxattr` / `getxattr` / `listxattr` / `removexattr`（`CHANGELOG.md`）。
- `PHP_NEW_EXTENSION(xattr, xattr.c, $ext_shared)`，单一源文件，支持 shared 和
  static fold。没有外部库、没有 `needs`、不需要 `prepare`。
- 仅 Linux：头文件为 `<sys/xattr.h>`，直接调用 Linux xattr 系统调用签名；recipe 与
  compat 用 `PLATFORM` / `platform` 限定 `target_os = "linux"`。
- PHP 兼容：1.4.1 起函数与常量从 `xattr.stub.php` 生成；`xattr.c:52-58` 为 PHP 8
  以下补 `ZEND_ARG_TYPE_INFO_WITH_DEFAULT_VALUE` 宏，`xattr_arginfo.h` 对
  `xattr_get` / `xattr_list` 按 `PHP_MAJOR_VERSION` 分别声明返回类型。
  1.4.2 changelog 记录修复 PHP 8.6 测试、修正 composer.json 中的扩展名并加入
  CHANGELOG。上游 `package.xml` 最低要求 PHP 7.2，按 7.4～8.6 声明 compat。

## 组件与 bundle 落点

- `packages/components/php/xattr/`
  - `package.toml`：`compat."1.4".series` = 7.4～8.6，`platform = cfg(target_os = "linux")`。
  - `source.toml`：`1.4` 版本线，artifact 1.4.2；upstream 用 PECL allreleases 的
    stable 规则。
  - `xattr.star`：`PLATFORM = cfg(target_os = "linux")`，`modules = ["xattr"]`，
    `modes = ["static", "shared"]`，`tools = [tool("autoconf", min = "2.68")]`，
    `configure = ["--with-xattr"]`，`ini = "20-xattr.ini"`。
- bundle：7.4～8.6 `php@` 与 `php-full-ext@` 顶层以及 `php-zts-embed@8.6` 加入
  `xattr = "1.4"`；各 full-ext 的 `[default_components]` 加入 `xattr = {}`。
  无新增 `[deps]`。

## 运行行为要点

- 默认命名空间 `user.`：不带命名空间标志时 `xattr_set` / `xattr_get` /
  `xattr_remove` 给属性名补 `user.` 前缀；`XATTR_TRUSTED` / `XATTR_SYSTEM` /
  `XATTR_SECURITY` 切换命名空间；`XATTR_ALL` 在名字带 `.` 时按原名处理。
- `XATTR_DONTFOLLOW` 走 `l*xattr` 系列；`XATTR_CREATE` / `XATTR_REPLACE` 直接作为
  `setxattr` 的 flags 低位传入。
- `xattr_get` 对缺失属性（`ENODATA`）静默返回 `false`，其余错误发 `E_WARNING`；
  `xattr_set` 的 `CREATE` 冲突 / `REPLACE` 缺失会发 `E_WARNING`。
- `xattr_list` 默认只列 `user.` 命名空间并去掉前缀；`XATTR_ALL` 返回带完整命名空间
  的属性名。
- 所有函数先检查 `php_check_open_basedir()`。
- 上游 `xattr_supported` 通过 `getxattr(path, "user.test.is.supported", ..., 0)` 探测：
  `ENODATA` 返回 `true`，`ENOTSUP` 返回 `false`；文件不存在 / 无权限时 warning 后
  `RETURN_NULL()`。

## 验证方式

- 矩阵：`tests/ci/php-ext-matrix.sh --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" xattr`
  在最小安装（`--disable-default-component all`）下各跑 shared 与 `STATIC=1`
  （PHP `--static` fold），共 16 个用例。
- 功能烟测：`tests/php-ext/xattr.php`（矩阵脚本自动执行），覆盖常量、`xattr_supported`、
  `xattr_set/get/list/remove`、`XATTR_USER` / `XATTR_ALL`、`XATTR_CREATE` /
  `XATTR_REPLACE`、二进制值、缺失属性无 warning 与错误路径。
- 未跑上游 PHPT：`003-set-get-link.phpt` 需要 root，且期望输出含 `security.selinux`，
  依赖 SELinux 启用的文件系统。
