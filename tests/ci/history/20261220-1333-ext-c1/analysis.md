# C1 批量扩展源码分析（2026-12-20）

参考 static-php-cli v3 `94b63a7`（`/home/z/testphp/static-php-cli`）的
`config/pkg/ext/ext-*.yml` 和 `src/Package/Extension/*.php`。

源码缓存位于 `/home/z/testphp/downloads/<扩展>/`，以下 sha256 来自完整源码包。

| 扩展 | 版本线 / 补丁 | 来源与 sha256 | configure 选项 | 外部依赖 / 平台 | PHP 系列判断 |
| --- | --- | --- | --- | --- | --- |
| `inotify` | `3.0` / `3.0.1` | `https://pecl.php.net/get/inotify-3.0.1.tgz`；`fbb7240abae502ea8f4b3c68264c6425fb46647402a8f93916482845394ad124` | `--enable-inotify` | 无外部库；Linux 系统接口，recipe `PLATFORM = linux` | package.xml 声明 PHP >= 7.0；按 7.4～8.6 验证 |
| `dio` | `0.2` / `0.2.2`（7.4）；`0.3` / `0.3.0`（8.0+） | `https://pecl.php.net/get/dio-0.2.2.tgz`（`e3b816c2ad3cacfb45969d3bf23f4df814fcf26b6215305d617ae69cf71681bb`）；`https://pecl.php.net/get/dio-0.3.0.tgz`（`632a8b5a26b8463b7114f361e48a19aaa016e8a453a9d04877a94d96b59dcc87`） | `--enable-dio` | 无外部库；0.2 使用 `php7/` 源码，0.3 使用 `src/` 布局 | 0.2.2 支持 PHP 7.x；0.3.0 package.xml 要求 PHP >= 8.0 |
| `ev` | `1.1` / `1.1.5`（7.4）；`1.3` / `1.3.1`（8.0+） | `https://pecl.php.net/get/ev-1.1.5.tgz`（`2590e6b249ba15e7fbc85102643cbbde030a091f69de55fdbf25d10ea28b07db`）；`https://pecl.php.net/get/ev-1.3.1.tgz`（`19447cadd7dc9f180995556c3bbc40000b186f599d5b974bc9a9c36a5df381e9`） | `--enable-ev`；`--enable-ev-debug` ignored | 源码自带 libev；依赖 PHP `sockets`（默认 bundle 已启用）；无外部库 | 1.1.5 支持 PHP 5.4+/7/8；1.3.1 明确要求 PHP >= 8.0 |
| `excimer` | `1.2` / `1.2.8` | `https://github.com/wikimedia/mediawiki-php-excimer/archive/refs/tags/1.2.8.tar.gz`；`ccf60f1940faf9ad1977785ffc46d60c25a467eddb3023b97aa3e54c41e72784` | `--enable-excimer` | 无外部库（Linux timer_create/pthread） | 源码包含 PHP 7.2+ 与 8.6 分支；按 7.4～8.6 验证 |
| `deepclone` | `0.8` / `0.8.14` | `https://github.com/symfony/php-ext-deepclone/archive/refs/tags/v0.8.14.tar.gz`；`9329a6b2774fe61d6b7371a84fd271e2ab705d67e6744713cc06b26e9034defc` | `--enable-deepclone` | 无外部库 | package.xml 与 composer.json 声明 PHP >= 8.2；按 8.2～8.6 验证 |
| `spx` | `0.4` / `0.4.22` | `https://github.com/NoiseByNorthwest/php-spx/archive/refs/tags/v0.4.22.tar.gz`；`6f89addd100d3d71168c094612eb8e1c06fd8062da6ee4d9df5b31bdfc4de160` | `--enable-spx`，`--with-zlib-dir={dep:zlib}`；`--enable-spx-dev`、`--with-spx-assets-dir` ignored | 依赖 `zlib`（php 现有 zlib 依赖槽，允许 1.3） | 上游 `src/php_spx.h` 明确 PHP 5.4～8.5（composer `<8.6.0`）；按 7.4～8.5 验证 |
| `xhprof` | `2.3` / `2.3.10` | `https://pecl.php.net/get/xhprof-2.3.10.tgz`；`251aee99c2726ebc6126e1ff0bb2db6e2d5fd22056aa335e84db9f1055d59d95` | `--enable-xhprof` | 无新增库（源码使用 PHP 内置 ctype/pcre） | composer 要求 PHP >= 7.2；源码含 8.x 分支；按 7.4～8.6 验证 |

## 源码布局与 static-php-cli 参考处理

- `inotify`：源码根目录直接有 `config.m4`；static-php-cli 的 YAML 无额外 configure 参数或补丁。
- `dio`：0.2.2 在 `config.m4` 中按 PHP 主版本选择 `php5/` 或 `php7/`；0.3.0 使用 `src/` 并已添加
  `PHP_ADD_INCLUDE($ext_srcdir/src)`。static-php-cli 在 0.3.0 shared 构建中复制 `src/php_dio.h`
  到扩展根目录；先按上游布局在 shared 构建实测，确认是否确实需要。
- `ev`：源码自带 `libev/`，无外部库；1.1.5 有 `php7/`、`php8/` 分支，1.3.1 为 PHP 8 专用布局。
  static-php-cli 仅对 Windows `config.w32` 打补丁，Linux shared 不需要。
- `excimer`：源码有 `timerlib/`，config.m4 检测 `timer_create`/`kevent` 和 pthread；
  static-php-cli 仅在 shared 环境去掉 `LIBS` 中的 `-lphp`；phprt standalone 流程先按上游构建。
- `deepclone`：源码根目录有 `config.m4`；Zend API 分支覆盖 8.1～8.6，但上游最低支持 8.2。
- `spx`：源码根目录有 `config.m4` 和 `Makefile.frag`，Web UI 资源由 Makefile.frag 安装；
  static-php-cli 删除了 `-Werror -Wall -O3` 并给 static 构建复制 `php_spx.h`；phprt 只构建 shared，
  先按上游配置实测，只有 shared 失败时才移植最小补丁。0.4.22 上游明确拒绝 PHP >= 8.6。
- `xhprof`：PECL 压缩包的 `config.m4` 和 `xhprof.c` 位于 `extension/` 子目录；standalone phpize
  需要根目录 `config.m4`，recipe 用幂等 `prepare = ["test -f config.m4 || cp -R extension/. ."]`
  把 `extension/` 内容放到根目录。static-php-cli 对 static 构建修改 `php_pcre.h` 查找路径，
  shared phpize 先按已安装 PHP 头文件路径验证，必要再移植。

## 版本线选择

- `inotify`、`excimer`、`xhprof` 单线覆盖 7.4～8.6（待多版本矩阵确认）。
- `dio`、`ev` 因新版最低 PHP 8.0，分别保留 0.2 / 1.1 线给 7.4，0.3 / 1.3 线给 8.0～8.6。
- `deepclone` 只声明上游最低支持范围 8.2～8.6；更低系列不伪造兼容。
- `spx` 只声明上游支持范围 7.4～8.5；8.6 由上游明确拒绝，不写入 compat，再单独记录验证结果。
