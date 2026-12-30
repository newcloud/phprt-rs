# PHP 8.6 扩展支持

本文记录 PHP 8.6.0 正式版的扩展支持矩阵、catalog 选择规则和本地验收结果。扩展矩阵来自 2026-11-28 对 `php-8.6.0` 源码的实测；「可编译」只表示 `phpize` + `make` 通过，不代表运行时功能全部验收。

## 1. 正式版与 catalog

PHP 8.6.0 于 2026-11-19 发布：

```text
https://www.php.net/distributions/php-8.6.0.tar.gz
sha256 = 62337dccde3d9fcc39797d4529f42637613036eaf3875353c206874e5813a3c1
```

`packages/**/source.toml` 的 `8.6` 线只有 `8.6.0`，默认补丁取数组内最大版本。

版本比较器把预发布后缀（`alpha` / `beta` / `rc` / `dev` / `pre`）排在无后缀正式版之前，例如 `2.0.0-beta1 < 2.0.0`。`1.1.1w` 这类补丁字母仍按字符串比较，规则见 [CATALOG-UPDATE.md](CATALOG-UPDATE.md) 6.3。

## 2. PHP 8.6 recipe

> 实施说明：PHP 8.6 的 Package 迁移完成后，事实来源位于 `packages/product/php-8.6/`（产品、52 个带独立 Recipe 的内置组件、11 个固定核心组件和 `ext/` Recipe）、`packages/components/php/{ssh2,ast,mailparse,zstd,brotli,parallel,amqp,mongodb,opentelemetry,inotify,dio,ev,excimer,deepclone,xhprof,xattr,lzf,timezonedb,apfd,json_post,uuid,decimal,xlswriter,simdjson,maxminddb,snappy,uv,yac}/`、`packages/dep/` 与 `bundles/product/php/php@8.6.toml`（以及全扩展形态 `bundles/product/php/php-full-ext@8.6.toml`）；旧的迁移前文件已归档到 `old_recipes/`，不进入 Git、不再参与加载。迁移边界见 [PACKAGE-MIGRATION.md](PACKAGE-MIGRATION.md)。


按 `php-8.6.0` 的 `ext/`、`config*.m4` 和 `configure --help` 核对：

- `BUILTIN_EXTS` 正确：`ext/imap` 只剩 `tests`，没有 `config.m4`；`ext/skeleton` 是扩展模板，不参与构建。
- `BUILTIN_DISABLE` 的 `--without-*` / `--disable-*` 开关全部仍然有效。
- `TARGETS` 的 CLI / CGI / FPM 开关全部仍然有效；`--disable-fpm` 仍然不存在。
- 产品 `configure` 的 `--without-pear`、`--enable-filter` 固定保留；`--enable-phar`、`--enable-fileinfo`、`--enable-bcmath`、`--enable-calendar`、`--enable-exif`、`--enable-pdo`、`--enable-session` 由默认选中的 ext Recipe 提供。
- gd 的 `tiff` / `heif` / `imagequant` / `uhdr` 四个 8.6 feature 与正式版 `ext/gd/config.m4` 一致。

recipe 的功能内容不需要按正式版调整，注释与文档中的版本号已同步为 `php-8.6.0`。

## 3. 扩展矩阵

面向用户的扩展状态表在 [../manual/PHP.md](../manual/PHP.md) §4.1；这里只保留判定依据。

实测方法：用 `php-8.6.0` 正式版源码构建最小 CLI，安装头文件和 `phpize`，逐个执行
`phpize`、`configure`、`make`。外部依赖扩展只做到编译阶段。

判定规则：

- 上游源码已不兼容 8.6（`zval_dtor` / `XtOffsetOf` / `php_verror`）的扩展，不写入
  catalog 的 8.6 线，显式选择会在选线阶段失败。
- 只有预发布版本能编过的扩展（redis、xdebug），等稳定版再写线和默认值。
- `opcache` 从 PHP 8.5 起由上游强制静态编入，phprt 只做默认登记和 `php -m` 校验。
- 8.6 bundle 的顶层扩展默认线目前有 `ssh2`、`ast`、`mailparse`、`zstd`、`brotli`、
  `lz4`、`xz`、`fastchart`、`mysqlnd_ed25519`、`mysqlnd_parsec`、`uuid`、`decimal`、`xlswriter`、`simdjson`、`maxminddb`、`snappy`、`uv`、`yac`、`parallel`、
  `amqp`、`mongodb`、`opentelemetry`、`inotify`、`dio`、`ev`、`excimer`、
  `deepclone`、`xhprof`、`xattr`、`lzf`、`timezonedb`、`apfd`、`json_post`、`raphf`、`http`；其余扩展没有写入 `LINES`，显式选择会停在选线阶段，不会产出
  必失败的计划。
- `parallel` 1.2.16 只支持 PHP >= 8.0 且要求 ZTS；组件 recipe 用
  `constraints = [conflicts(fact = {"unit": "parent", "thread_safety": "nts"})]`
  声明限制，NTS 在求解阶段报错，ZTS（含 `php-zts-embed@8.6`）编译、加载和
  `Parallel\Runtime` 执行通过。
- 全扩展形态 `php-full-ext@8.6`（`tag = "full-ext"`）默认 ZTS，入口
  `myphp-full-ext-8.6`，在 `[default_components]` 中启用全部 49 个内置组件（`gd` 打开全部
  8 个 feature，含 `intl`、XML 四件套、`bz2`、`dom`、`ftp`、`gmp`、`ldap`、`pdo_pgsql`、
  `pgsql`、`readline`、`snmp`、`soap`、`tidy`、`xsl`）和 35 个兼容 8.6 的外部扩展；
  默认依赖线补齐 `gd` 全功能、内置扩展与外部扩展的依赖，`plan` 不出现“自动使用唯一可用线”。

### 3.1 内置扩展 intl（ICU）

`intl` 是 PHP 内置扩展，外部依赖 ICU。8.6 已加入组件和依赖：

- `packages/product/php-8.6/ext/intl.star`、`packages/dep/icu/icu.star`、
  `packages/dep/icu/source.toml`；
- bundle 的 `[deps]` 默认 ICU `79.1`，catalog 同时保留 `78.3` 替代线；
- 8.6 的 `BUILTIN_DISABLE` 增加 `--disable-intl`，未选中或 shared 时关闭，
  static 选中时改用组件的 `--enable-intl`；
- 默认 `static`：`add php@8.6 'intl=mode:static'` 编进 `bin/php`；shared 生成
  `intl.so` 和 `etc/conf.d/20-intl.ini`；
- 实测 static / shared、remove → add、ICU `79.1` / `78.3` 都通过，脚本见
  `tests/ci/history/20261129-1830-intl/`。
- 7.4 ~ 8.5 的 ICU 线（7.4 / 8.0 用 73.2，8.1 ~ 8.5 用 77.1）的约束见
  `packages/dep/icu/source.toml` 与各 PHP 系列 Bundle 的 `[deps]`；多版本矩阵脚本在
  `tests/ci/history/20261129-1830-intl/`。

### 3.2 内置扩展 opcache

PHP 8.5 按 RFC「Make OPcache a non-optional part of PHP」把 opcache 改成始终编入
PHP 二进制、始终加载；8.6 延续这一行为：

- `ext/opcache/config.m4` 没有 `--enable-opcache/--disable-opcache`，
  `PHP_NEW_EXTENSION(..., [no])` 强制 static，`phpize` 不产出 `opcache.so`；
- `opcache.enable` / `opcache.enable_cli` 仍然生效，但不能把扩展从二进制里移除；
- phprt 的 `opcache` 组件在 8.6 只做默认登记和 `php -m` 校验，不写 ini；
  `remove opcache` / `--disable-default-component opcache` 不会让 `php -m`
  不再显示 `Zend OPcache`；
- 运行时调优（`enable_cli`、JIT、内存参数）目前仍需直接改 ini；静态组件不写 ini。

参考：PHP 8.5 `UPGRADING` 的 Opcache 段和
https://wiki.php.net/rfc/make_opcache_required 。

### 3.3 内置扩展 gmp / tidy / pgsql / pdo_pgsql / readline（7.4～8.6）

这五个扩展在 PHP 7.4～8.6 都是源码自带（bundled）扩展，PHP 默认关闭，所以没有写进
产品 `BUILTIN_DISABLE`（默认保持不编）；各系列 `ext/` 下新增 recipe，`package.toml`
登记依赖线，bundle 的 `[deps]` 提供默认线：

- `gmp`：依赖 `packages/dep/gmp`（GNU MP 6.3.0，`--with-pic`，configure 退回 gnu17
  兼容 GCC 15 对旧式 K&R 测试的报错），`--with-gmp={dep:gmp}`；
- `tidy`：依赖 `packages/dep/tidy`（tidy-html5 5.8.0，CMake 库，`BUILD_SHARED_LIB`
  控制共享/静态，`CMAKE_POLICY_VERSION_MINIMUM=3.5` 兼容 CMake 4），
  `--with-tidy={dep:tidy}`；
- `pgsql` / `pdo_pgsql`：共用 `packages/dep/libpq`（支持 18 / 19 两条线，默认 18.7，
  19 线为 19.0；只编 `src/interfaces/libpq` 和 `pg_config`；安装 `postgres_ext.h` /
  `pg_config.h` / `libpq/libpq-fs.h`，把 `libpgcommon_shlib.a` / `libpgport_shlib.a`
  合并进 `libpq.a`），`--with-pgsql={dep:libpq}` / `--with-pdo-pgsql={dep:libpq}`；
- `readline`：复用已有 `packages/dep/libedit`（提供 `editline` 槽）+ `ncurses`，
  用 `--with-libedit` 而不是 GNU readline，`--with-readline` 记 ignored。

`pdo_pgsql` 8.4+ 的 `pgsql_sql_parser.c` 由 re2c 生成，源码包携带生成文件，但 phpize
Makefile 没有设 `RE2C`；组件 `prepare = ["touch pgsql_sql_parser.c"]` 防止时间戳顺序
触发空命令。`php-full-ext@8.6` 默认启用这五个内置扩展，并提供 `gmp`、`tidy`、`libpq`、
`ncurses`、`editline` 默认依赖线。

### 3.4 内置扩展 bz2 / ldap / ftp / soap / snmp / xsl（7.4～8.6）

这六个扩展在 PHP 7.4～8.6 也由源码自带、默认关闭，同样不写 `BUILTIN_DISABLE`，
默认不加入 `[default_components]`；各系列 `ext/` 新增 recipe，`package.toml` 的 `[component_recipes]` 登记 Recipe 并写依赖线，bundle 的 `[deps]` 提供 `libxslt = "1.1"`、`net-snmp = "5.9"` 默认线
（`bzip2` / `openldap` 沿用 platform bundle 的默认线）：

- `bz2`：复用已有 `packages/dep/bzip2`（1.0.8），`--with-bz2={dep:bzip2}`；
- `ldap`：复用已有 `packages/dep/openldap`（2.6.16，未启用 Cyrus SASL），
  `--with-ldap={dep:openldap}`；openldap 构建产物同时声明 `liblber`，供 PHP
  的 `-lldap -llber` 与运行时复制使用；
- `ftp`：`--enable-ftp`，不引入外部依赖；FTP-SSL 在产品启用 openssl 扩展时由
  上游隐式打开，`--with-openssl-dir`（7.4～8.3）/ `--with-ftp-ssl`（8.4～8.6）
  记为 ignored（`xsl` 的 prepare 说明见下）；
- `soap`：依赖已有 `libxml2` 依赖，`--enable-soap`，运行时依赖 PHP 的 `libxml` 扩展；
- `snmp`：新增 `packages/dep/net-snmp`（Net-SNMP 5.9.5.2，只装客户端库 +
  `netsnmp.pc` + `net-snmp-config`，认证/加密链接树内 OpenSSL，关闭 agent / apps /
  docs / MIBs / Perl / Python 模块），`--with-snmp={dep:net-snmp}`；
- `xsl`：新增 `packages/dep/libxslt`（libxslt 1.1.43，支持 libxml2 2.11 与 2.15，
  1.1.45 要求 libxml2 >= 2.15.1 不能用于 PHP 7.4/8.0），`--with-xsl`；同时新增
  `dom` 组件（`--enable-dom`，依赖 libxml2），因为 `xsl` 在 7.4～8.3 的 configure
  要求 DOM 扩展，运行时也需要 `dom` 类。7.4～8.3 的 `ext/xsl/php_xsl.h` 用相对路径
  `"../dom/xml_common.h"` 引用 DOM 头，standalone 构建时由 xsl recipe 的 `prepare`
  把已安装的 DOM 头复制到 `../dom`；`dom` 在 8.5/8.6 只支持 static：DOM 的 HTML5
  代码引用 PHP 源码树内 `ext/lexbor/lexbor` 头文件，phpize 独立构建找不到。

`php-full-ext@8.6` 默认启用 3.3 与 3.4 的十二个内置扩展，并提供 `libxslt`、`net-snmp`
默认依赖线（`bzip2` / `openldap` 沿用平台 bundle 的默认线）。

### 3.5 内置 XML 四件套与 PIE zstd / brotli（7.4～8.6）

2026-12-20 按 PIE Supported 列表完成第一批：

- 内置 XML：`simplexml`、`xml`、`xmlreader`、`xmlwriter` 在 PHP 7.4～8.6 注册为
  `packages/product/php-<系列>/ext/<名>.star`，`--enable-simplexml` / `--enable-xml` /
  `--enable-xmlreader` / `--enable-xmlwriter`，复用 `libxml2` 依赖线；`xml` 的
  `--with-expat` 记 ignored（统一用 libxml2）。未选中时由既有 `BUILTIN_DISABLE`
  关闭，默认不加入 `php@8.6` 等默认 bundle 的 `[default_components]`；`php-full-ext@8.6`
  作为全扩展形态默认加入这四个内置组件；`xmlreader` 在 `HAVE_DOM` 时还会用到已安装的
  DOM 头。
- 外部扩展：新增 `packages/components/php/zstd/`（0.19.1，`kjdev/zstd`）与
  `packages/components/php/brotli/`（0.21.1，`kjdev/brotli`），shared；显式
  `--with-libzstd` / `--with-libbrotli` 使用树内依赖 `packages/dep/zstd`
  （1.6.0）与 `packages/dep/brotli`（1.2.1），不编译源码包自带拷贝；
  `--enable-apcu`、zstd 的 `--enable-coverage` 记 ignored。组件不手写 `id` / `catalog`，
  内部键与源码段按 `(product, name)` 自动生成 `php-zstd` / `php-brotli`；依赖槽保持
  `zstd` / `brotli`。
- 同名冲突处理：4fa4a25 曾把依赖包改名为 `libzstd` / `libbrotli`；按“组件
  作用域 `(product, name)` 与依赖槽分离”修正后恢复为 `zstd` / `brotli`，
  同步 libcurl / libzip / libtiff / GreatSQL / nginx / FrankenPHP / PHP 产品
  依赖和平台 bundle；组件不手写 `id` / `catalog`，由 `(product, name)` 自动生成内部键
  与源码段 `php-zstd` / `php-brotli`。
- 实测：8 个系列 × 6 个组件 plan 通过；7.4～8.6 每系列一次 PHP 安装完成 6 个组件
  的真实编译/加载/功能烟测（内置 XML static，zstd/brotli shared）；7.4 额外验证
  XML 四件套 shared；验证脚本见 `tests/ci/history/20261220-1241-pie-batch1/`。

### 3.6 static-php-cli 参考 C1 外部扩展（7.4～8.6，按版本边界）

2026-12-20 按原 static-php-cli 扩展接入方案（剩余项见
[static-php-cli 剩余扩展接入方案](../plan/static-php-cli-剩余扩展接入方案.md)）的 C1
完成 7 个无新增依赖的外部扩展，组件在 `packages/components/php/<名>/`，shared 构建；
子版本线只写在 `source.toml`，bundle 顶层按系列选择默认线：

| 扩展 | 版本线 / 补丁 | PHP 系列 | 说明 |
| --- | --- | --- | --- |
| `inotify` | `3.0` / 3.0.1 | 7.4～8.6 | PECL；`--enable-inotify`；仅 Linux，recipe `PLATFORM` 声明 |
| `dio` | `0.2` / 0.2.2（7.4）；`0.3` / 0.3.0（8.0+） | 7.4～8.6 | `--enable-dio`；0.2 使用 `php7/`，0.3 使用 `src/` |
| `ev` | `1.1` / 1.1.5（7.4）；`1.3` / 1.3.1（8.0+） | 7.4～8.6 | `--enable-ev`、`--enable-ev-debug` 记 ignored；自带 libev，复用默认 bundle 的 `sockets` |
| `excimer` | `1.2` / 1.2.8 | 7.4～8.6 | GitHub 归档 `wikimedia/mediawiki-php-excimer`；`--enable-excimer` |
| `deepclone` | `0.8` / 0.8.14 | 8.2～8.6 | GitHub 归档 `symfony/php-ext-deepclone`；上游最低 PHP 8.2，7.4～8.1 不声明 |
| `spx` | `0.4` / 0.4.22 | 7.4～8.5 | GitHub 归档 `NoiseByNorthwest/php-spx`；`--enable-spx` + `--with-zlib-dir={dep:zlib}`，复用 `zlib` 槽（1.3）；`--with-spx-assets-dir` 记 ignored；上游明确 `< 8.6` |
| `xhprof` | `2.3` / 2.3.10 | 7.4～8.6 | PECL；`--enable-xhprof`；源码在 `extension/`，recipe `prepare` 把 `extension/` 复制到根目录，并把 `xhprof.c` 的 `ZEND_TSRMLS_CACHE_DEFINE()` 限制为 `COMPILE_DL_XHPROF`（shared）才定义 |

- static-php-cli 的静态构建补丁（`dio` 根目录头文件、`excimer` 去掉 `-lphp`、
  `spx` 静态 config 等）在 phprt shared 构建实测中都不需要，没有移植；`ev` 不需要
  `--with-ev` 之外的外部库选项。
- `xhprof` 的 `prepare` 命令幂等；C1 时 `spx` 审计因宏名 `SPX-DEV` 跳过
  `--enable-spx-dev`，G0 把宏改成小写后 audit 能解析，已补入 ignored。
- 多版本矩阵实测：7.4～8.6 全部 8 个系列一次 install 编译、加载、功能烟测通过
  （7.4～8.1 每系列 6 个，8.2～8.5 每系列 7 个，8.6 为 6 个不含 `spx`）；
  `deepclone` 在 7.4～8.1、`spx` 在 8.6 选择时报未知组件；8.6 full-ext 默认组件
  加入 6 个 8.6 支持的外部扩展（不含 `spx`）；验证脚本见
  `tests/ci/history/20261220-1333-ext-c1/`。

### 3.7 G0 外部扩展 static/shared 双模式（7.4～8.6，按 compat）

2026-12-20 G0 收口：`php@7.4` bundle 补齐 8 条外部扩展默认线；`opentelemetry` 8.0
实测通过（保留 compat 8.0～8.6）；32 个外部组件全部声明
`modes = ["static", "shared"]`，非变体 `php@7.4`～`php@8.6` bundle 的默认 shared 与
`STATIC=1` 两条路径均通过矩阵；`parallel` 在 `php@8.6 --thread-safety zts` 上分别
验证 shared（`parallel.so`）和 static fold（`myphp-8.6 -n -m` 可见）。static fold
框架新增产品 `prepare`、外部组件源码清理/复制/tools 继承与 PHP `buildconf --force`；
`dio/xdebug/pcov/xhprof/spx/imagick/rdkafka/swoole` 的版本线补丁与依赖默认线复核见
`tests/ci/history/20261220-1648-ext-g0/analysis.md`。xhprof 上游 `xhprof.c` 在 `ZTS`
下无条件调用 `ZEND_TSRMLS_CACHE_DEFINE()`，static fold 时与 `Zend/zend.c` 重复定义
`_tsrm_ls_cache`，recipe 的 `prepare` 把该定义收窄为 `defined(ZTS) && defined(COMPILE_DL_XHPROF)`。
swoole 4.8 / 5.1 的 `libbrotli`
默认探测链接通过组件级 `runtime_ignore` 跳过运行时审计未声明闭包告警（只跳过告警，
复制 / ldd / RPATH 检查不变）。

### 3.8 Swoole 按版本线分 Recipe（7.4～8.5，不支持 8.6）

2026-12-20 保留单个组件包 `packages/components/php/swoole/` 和一份 `source.toml`，
把原来在 `swoole.star` 里按 `self["line"]` 分支的构建逻辑拆成 5 份按版本线的 Star：
`swoole-4.8.star` / `swoole-5.1.star` / `swoole-6.0.star` / `swoole-6.2.star` /
`swoole-6.3.star`。`package.toml` 在每条 `[compat.<线>]` 里用 `recipe` 指向对应
Star（顶层 `recipe` 作为默认的既有写法保持不变）；组件名仍是 `swoole`，
`--component swoole`、state key、下载缓存、`27-swoole.ini`、`swoole.so` 和所有
`bundles/product/php/php@<系列>.toml` 的 `swoole = "<线>"` 都不变。拆分后
`swoole` 仍是 external fold 组件，static 默认落到 `ext/swoole`。8.6 仍不提供
swoole。验证脚本和记录见 `tests/ci/history/20261220-1900-swoole-per-line/`。

2026-12-20 6.3 Star 的 feature 化：`swoole-6.3.star` 新增 `nghttp2` / `sockets` / `mysqlnd` /
`sqlite` / `pgsql` / `ssh2` / `ftp` / `brotli` / `zstd` / `iouring` / `uring-socket` /
`thread` / `coro-time`（`thread` 要求 `thread_safety=zts`；`iouring` / `uring-socket`
要求 Linux）。新增 `packages/dep/liburing/`（2.15）供 iouring 使用；`requires` 新增
`thread_safety` 条件。shared 模式下 phpize 的 `php-config --version` 返回数字版本号，
6.3 的 prepare 补丁让 `SW_PHP_VERSION_ID` 同时兼容点分版本与数字版本，pgsql 才找得到
`thirdparty/php85/pdo_pgsql`。验证记录见
`tests/ci/history/20261220-1930-swoole-63-features/`。

### 3.9 PECL http / raphf（raphf 7.4～8.6，http 8.0～8.6）

2026-12-23 接入 PECL 外部扩展 `raphf` 2.0.2 与 `http` 4.3.1：

- `raphf` 写入 7.4～8.6 bundle，`http` 写入 8.0～8.6 bundle，并同步
  `php-full-ext@8.6`（以及 `php-zts-embed@8.6` 顶层线）；`http` 在 7.4 由上游 4.x
  最低 PHP 8.0 拒绝（3.x 另需 `propro`，不纳入本批）。
- `http` 的 `needs` 写 `component("raphf")`，选中 `http` 时自动带入 `raphf`，
  构建顺序与 shared ini（`20-raphf.ini` / `21-http.ini`）按组件依赖拓扑序；
  `needs` 还包含 `libcurl`、`zlib`、`brotli` dep 槽。
- `raphf` 的 `prepare` 对 PHP 8.6 在 `php_raphf_api.h` 插入 `ZEND_RESULT_CODE ->
  zend_result`、`zval_dtor -> zval_ptr_dtor_nogc`、`XtOffsetOf -> offsetof` 兼容宏，
  发布 `php_raphf_api.h`，移除 `Makefile.frag` clean 钩子，并展平 `config0.m4`
  避免 PHP `buildconf` 重复注册。
- `http` 的 `prepare` 将 `config9.m4` 的 autoconf 路径改为绝对路径并展平到
  `config.m4`，发布 `src/*.h`；组件 `env` 设置
  `PECL_cv_HAVE_EXT_raphf=yes`，因为 phprt 在全部组件完成后才写 shared ini，
  configure 的 `php -m` 看不到尚未登记的 raphf。
- `http` 在 PHP 8.6 还需要的最小源码补丁：`php_http_client_curl_user.c` 把
  `ai_user_handler` 转换为 `zend_arg_info`（PHP 8.6 的内部函数 `arg_info` 类型变化）；
  `php_http_filter.c` 给 filter ops 补 NULL seek 槽、`php_stream_filter_alloc` 补
  `PSFS_SEEKABLE_NEVER` 并让工厂回调使用 `bool` persistent；`php_http_message.c` /
  `php_http_message_body.c` 将旧宏展开名 `_php_stream_write` / `_php_stream_read`
  映射到 `php_stream_write` / `php_stream_read`。这些改动都包在
  `#if PHP_VERSION_ID >= 80600` 条件里，不影响 8.0～8.5。
- `libcurl` 默认 make 额外执行 `make install-binSCRIPTS` 安装 `curl-config` 脚本，
  供 `http` configure 探测。
- 最小安装矩阵（`--disable-default-component all --component 'http'` /
  `'raphf'`，shared 与 `--static`）覆盖 7.4～8.6 并通过，记录见
  `tests/ci/history/20261223-1509-ext-http-raphf/`。

### 3.10 PECL lz4（7.4～8.6）

2026-12-23 接入 PECL 外部扩展 `lz4` 0.8.2（`kjdev/php-ext-lz4`）：

- 依赖包保持 `packages/dep/lz4`（`name = "lz4"`，`source.toml` 1.10 线），
  GreatSQL 保持 `need("lz4")`、`{dep:lz4}`、`--dep 'lz4=source:...'`；
  同名 PHP `lz4` 组件不手写 `id` / `catalog`，加载时按 `(php, lz4)` 生成内部键与独立
  源码段 `php-lz4`，不再为绕开同名冲突改依赖包名。
- 组件与依赖逻辑名按作用域隔离：Bundle `[components]` 与 `[deps]` 可同时
  出现 `lz4`；Resolver 的组件选择/依赖选择、`Bindings`、`state.bindings` /
  `component_bindings`、`scheme` 导出和 lock 精确版本表分开保存。
- 组件 `packages/components/php/lz4/`：`modes = ["static", "shared"]`，
  `needs = ["lz4"]`，`tools = [tool("autoconf", min = "2.68")]`，configure
  `--enable-lz4 --with-lz4-includedir={dep:lz4}`；源码包自带 lz4 拷贝不编译；
  `--enable-apcu`、`--enable-coverage` 记为 `ignored`；shared ini 为 `20-lz4.ini`。
- 7.4～8.6 全部 `php@<系列>`、`php-full-ext@<系列>` 顶层写入 `lz4 = "0.8"`、
  `[deps] lz4 = "1.10"`；`php-full-ext@<系列>` 默认组件加入 `lz4`；
  `php-zts-embed@8.6` 同步顶层线和依赖。
- 最小安装矩阵（`--disable-default-component all --component lz4`，shared 与
  `--static`）覆盖 7.4～8.6 全部通过；PHP 烟测覆盖 block / raw / frame 往返；
  shared `lz4.so` 解析到树内 `lib/phprt/liblz4.so.1`，static `bin/php` 不动态链接
  `liblz4`；`audit php@8.5` / `php@8.6` 的本组件选项全部处置。记录见
  `tests/ci/history/20261223-1801-ext-lz4/` 与命名作用域修正的验证记录
  `tests/ci/history/20261223-2130-dep-scope/`。

### 3.11 C2 余下四项（2026-12-23 接入，2026-12-25 完整矩阵）

按《static-php-cli 剩余扩展接入方案》C2 接入四个外部扩展，代码与 bundle 默认线
于 2026-12-23 完成；2026-12-25 补完系列矩阵、feature 组合与 `audit` 验证（记录见
`tests/ci/history/20261225-1812-ext-c2-matrix/`）：

- **`xz` 1.2.2**（`codemasher/php-ext-xz`）：
  - 组件 `packages/components/php/xz/`，`modes = ["static", "shared"]`，
    `needs = ["xz"]`，`configure = ["--with-xz"]`，shared ini `20-xz.ini`；
  - 上游只支持 `--with-xz`，liblzma 由 pkg-config 定位；依赖槽 `xz` 和树内
    `packages/dep/xz` 保持原名（不按旧方案改 `libxz`），组件内部键/源码段自动为
    `php-xz`；compat 7.4～8.6，写入所有 PHP 系列及 full-ext bundle。
- **`fastchart` 1.9.0**（`iliaal/fastchart`）：
  - 组件 `packages/components/php/fastchart/`，`modes = ["static", "shared"]`，
    `needs = ["freetype"]`，`configure = ["--enable-fastchart"]`，ini `20-fastchart.ini`；
  - 上游 PHP >= 8.1，compat 8.1～8.6；`prepare` 在 `config.m4` 增加
    `--with/--without-fastchart-libpng|libjpeg|libwebp`，把原本自动探测的可选编码库
    做成默认关闭的 feature（选中时分别引入 `libpng` / `jpeg` / `webp` 依赖）；
    `--enable-fastchart-dev`、`--with-fastchart-static-codecs`、`--with-pdfio` 记
    ignored；同时让 static fold 使用 PHP configure 已有的 `PHP_VERSION_ID`；
  - 写入 8.1～8.6 PHP 系列及 full-ext bundle，full-ext 默认组件加入 `fastchart`。
- **`mysqlnd_ed25519` 1.0.2 / `mysqlnd_parsec` 1.0.2**
  （`mariadb-corporation/mysqlnd_*`）：
  - 两个组件 `modes = ["shared"]`（上游 PIE mysqlnd 插件只提供 shared，config.m4
    使用 `$ext_shared` / `PHP_REQUIRE_CXX` / `PHP_ADD_EXTENSION_DEP`，静态折叠不支持）；
  - 复用 PHP `mysqlnd`：通过 `component("mysqli")` 自动带入内置 mysqli，使 PHP
    配置启用 mysqlnd（`mysqlnd` 仍不登记为独立组件）；`needs` 含 `libsodium` /
    `openssl`；configure 分别为 `--with-mysqlnd_ed25519` / `--enable-mysqlnd_parsec`；
  - PHP 8.2～8.5 的 `mysqlnd` auth callback 有 `session_options` 参数，PHP 8.6 已移除；
    `prepare` 按 `PHP_VERSION_ID >= 80600` 条件包住该参数，保持 8.2～8.6 兼容；
  - compat 8.2～8.6，写入 8.2～8.6 PHP 系列及 full-ext bundle，full-ext 默认组件加入
    两个插件；`php@8.2..8.6` 与 `php-zts-embed@8.6` 的 `[deps]` 补 `libsodium = "1.0"`。

验证结果：
- 合并安装矩阵：同系列同模式把兼容组件放入一次安装，`xz` 覆盖 7.4～8.6，
  `fastchart` 覆盖 8.1～8.6，两个 mysqlnd 插件覆盖 8.2～8.6，每系列 shared 与
  `--static` 各一次，共 16 个用例全部通过。状态断言确认组件版本、mode（`--static`
  时 `xz` / `fastchart` 折叠为 static，mysqlnd 插件仍为 shared `.so`）、
  `default_static`、依赖变体；`xz` 烟测覆盖 `xzencode` / `xzdecode` 与
  `xzopen` / `xzwrite` / `xzpassthru` 流式往返，mysqlnd 烟测确认 `mysqli` /
  `mysqlnd` / 两个插件加载且 `mysqli_get_client_info()` 可用。
- `fastchart=feature:[png,jpeg,webp]` 8 个用例通过：shared 8.1～8.6 与 `--static`
  8.5 / 8.6。默认未开 feature 时 `--ri` 的 libpng / libjpeg / libwebp 均为
  `(not compiled in)`，SVG 渲染通过且 `renderPng()` / `renderJpeg()` /
  `renderWebp()` 抛 `\Error`；feature 模式 `--ri` 显示树内 libpng 1.6.59 /
  libjpeg 3.1.4.1 (turbo) / libwebp 1.6.0，并实际产出 PNG / JPEG / WebP 签名正确
  的图像。
- 产物与加载：shared 生成 `20-xz.ini` / `20-fastchart.ini` / `20-mysqlnd_*.ini`；
  `xz.so` 的 liblzma 解析到树内 `lib/phprt` 的 5.8.5；默认 `fastchart.so` 解析到
  树内 freetype 2.13.3，feature `fastchart.so` 另解析到树内 libpng / libjpeg /
  libwebp；两个 mysqlnd 插件 `.so` 解析到树内 libsodium 1.0.23 与 openssl
  3.5.10。`--static` 下 `xz` / `fastchart` 无独立 ini / `.so`，`bin/php -n -m`
  含两者且不动态链接 liblzma / freetype / libpng / libjpeg / libwebp；两个
  mysqlnd 插件仍通过 conf.d 加载 shared `.so`。
- `audit php@8.5` / `php@8.6`：`component:xz` 的 `--with-xz`、`component:fastchart`
  的 `--enable-fastchart`、两个 mysqlnd 组件的配置开关均为 configure；
  `--with-fastchart-libpng|libjpeg|libwebp` 为默认关闭的 feature
  （`available=true`、`default_on=false`）；`--enable-fastchart-dev` /
  `--with-fastchart-static-codecs` / `--with-pdfio` 为 ignored；四个组件
  `stale` 均为空、`note` 为空。
- 观察 / 边界：shared PHP 8.2～8.6 安装存在 `bin/php` 需树内 `libz.so.1` 的
  非致命声明闭包警告（`mysqli` / `mysqlnd` 路径带入，未改 PHP recipe）；
  2026-12-25 后续已在 `mysqli` / `pdo_mysql` recipe 声明 `needs = ["zlib"]`、
  在 `package.toml` 允许 `zlib = ["1.3"]` 修复，见
  `tests/ci/history/20261225-2013-ext-mysqli-zlib/`。
  `mysqlnd_ed25519` 的 `--ri` 显示 `Version => 1.0.1`（上游源码内版本号），
  包 / 组件状态版本为 1.0.2。未跑上游 PHPT（`xz` 上游
  `xzencode_error_php8.phpt` 在 PHP 8.2 因测试自身引用未定义常量 `FORCE_DEFLATE`
  失败；`fastchart` 529 项耗时过大；mysqlnd 插件需真实服务器）；未做真实 MariaDB
  认证联调、ZTS、`php-full-ext@8.6` 完整静态安装和集成回归。

### 3.12 C3 uuid（2026-12-24）

接入 PECL `uuid` 1.3.0（`pecl/uuid`）与树内 `libuuid` 依赖：

- **`libuuid` 1.0 / 1.0.3-5f76e50**
  - 来源 `static-php/libuuid` 固定提交 `5f76e5009851bcf50b2da39fb957c5bee40160cf`
    （fork 自 libuuid + CMake，AC_INIT 版本 1.0.3）；与上游 util-linux 2.41 相比只保留
    基础 libuuid API，不含 `uuid_generate_md5` / `uuid_generate_sha1` / `uuid_time64` /
    RFC 9562 v6/v7；避免构建整套 util-linux，PECL 的可选能力探测会自动跳过缺失项。
  - `packages/dep/libuuid/libuuid.star` 用 `script` flow 调 CMake，分别构建
    shared (`libuuid.so`) / static (`libuuid.a`)，显式安装 `include/uuid/uuid.h`、
    `lib/pkgconfig/uuid.pc`（版本 1.0.3）；dep 没有 `prepare`，fork 也没有 install() 规则。
- **`uuid` 1.3.0**
  - 组件 `packages/components/php/uuid/`，`modes = ["static", "shared"]`，
    `needs = ["libuuid"]`，configure `--with-uuid={dep:libuuid}`，ini `20-uuid.ini`；
  - compat 7.4～8.6；`prepare` 在 `config.m4` 的目录扫描命中显式 `--with-uuid` 后
    `break`，避免被 `/usr` 的系统 libuuid 覆盖；PHP 7.4 的 `PHP_CHECK_FUNC_LIB`
    运行探测用隐式 int 的 `main()`，GCC 15 会判错，故该系列直接定义
    `HAVE_UUID_TYPE` / `HAVE_UUID_VARIANT` / `HAVE_UUID_TIME`；
  - 写入 7.4～8.6 `php@` / `php-full-ext@` bundle 的顶层线与 `[deps]`
    `libuuid = "1.0"`，full-ext `[default_components]` 加入 `uuid`；`php-zts-embed@8.6`
    顶层线与依赖同步。
- 验证：7.4～8.6 最小安装 shared / `--static` 全部通过，PHP 烟测覆盖
  `uuid_create` / `uuid_is_valid` / `uuid_compare` / `uuid_is_null` / `uuid_type` /
  `uuid_variant` / `uuid_parse` / `uuid_unparse` / `uuid_time`；shared `uuid.so`
  解析到树内 `lib/phprt/libuuid.so`，static `bin/php` 不动态链接 `libuuid`；
  `audit php@8.5` / `php@8.6` 的 `component:uuid` 选项全部处置。记录见
  `tests/ci/history/20261224-1105-ext-uuid/`。

### 3.13 C3 decimal（2026-12-24）

接入 PECL/上游 `decimal` 2.0.1（`php-decimal/ext-decimal`）与 `libmpdec` 4.0.1：

- **`libmpdec` 4.0 / 4.0.1**
  - `packages/dep/libmpdec/`，autoconf 构建，按变体传 `--enable-shared --disable-static`
    或 `--enable-static --disable-shared`；关闭 libmpdec++ 与文档，安装
    `include/mpdecimal.h`、`lib/libmpdec.so` / `lib/libmpdec.a`、
    `lib/pkgconfig/libmpdec.pc`。
- **`decimal` 2.0.1**
  - 组件 `packages/components/php/decimal/`，`modes = ["static", "shared"]`、
    `needs = ["libmpdec"]`，configure `--enable-decimal --with-libmpdec-path={dep:libmpdec}`，
    ini `20-decimal.ini`；compat 8.2～8.6（上游 composer.json 要求 PHP >= 8.2）；
  - `prepare`：`php_decimal.c` 的 module entry 统一为 `php_decimal_module_entry` /
    `ZEND_GET_MODULE(php_decimal)`，与 `php_decimal.h` 的 `phpext_decimal_ptr` 对齐，
    静态折叠必需；PHP 8.6 替换已删除的 `ZEND_PARSE_PARAMS_THROW`（改用
    `ZEND_PARSE_PARAMETERS_START`）与 `INI_INT`（改用 `zend_ini_long_literal`）。
  - 写入 8.2～8.6 `php@` / `php-full-ext@` 顶层线和 `[deps] libmpdec = "4.0"`；
    full-ext `[default_components]` 加入 `decimal`；`php-zts-embed@8.6` 同步。
- 验证：8.2～8.6 最小安装 shared / `--static` 全部通过；`audit php@8.5` / `php@8.6`
  的 `component:decimal` 选项全部处置；记录见
  `tests/ci/history/20261224-1135-ext-decimal/`。

### 3.14 C3 xlswriter（2026-12-24）

接入 PECL `xlswriter` 3.0.0（`pecl/xlswriter`，sha256
`a17986ad5ac09529513fc59b2871ca2b53eaec1c2c55cf00be60a292e85ade73`）：

- 组件 `packages/components/php/xlswriter/`，`modes = ["static", "shared"]`、
  `needs = ["zlib"]`，configure `--with-xlswriter`，ini `20-xlswriter.ini`；compat
  7.4～8.6（`package.xml` 最低要求 PHP 7.0.0）。源码包自带 libxlsx writer / reader、
  expat 和 minizip，不依赖外部 libxlsxwriter / libxlsxio / expat；3.0.0 已无条件启用
  reader，旧的 `--enable-reader` 与 `--with-libxlsxwriter` 均已移除。
- 上游 `config.m4` 未链接 zlib；`prepare` 在 `PHP_SUBST(XLSWRITER_SHARED_LIBADD)`
  前插入 ``PHP_ADD_LIBRARY_WITH_PATH(z, `pkg-config --variable=libdir zlib 2>/dev/null`, ...)``，
  由构建环境的 `PKG_CONFIG_PATH` 按 shared / static 变体解析树内 zlib 目录。不要在
  `prepare` 里写死 `{dep:zlib}` 路径：组件源码跨变体复用会把某个变体路径固化，
  PHP <= 8.2 的 static 构建不保留环境 `LDFLAGS`，会错误链接系统 libz。
- PHP 8.6 的 `php_idate()` 改为 `bool php_idate(char, time_t, bool, int*)`；
  `prepare` 给 `kernel/common.c` 加 `xlswriter_idate()` 包装（8.6 用新签名，旧系列
  宏回退到原调用），带幂等标记；module entry `xlswriter_module_entry` 与头文件一致，
  static fold 无需改名补丁。
- 可选 `openssl` feature（默认关闭）传递 `--with-openssl={dep:openssl}`，只用于把
  worksheet 内部 MD5 换成 OpenSSL MD5；默认使用随包 `md5.c`。
- 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线，full-ext `[default_components]`
  加入 `xlswriter`；`php-zts-embed@8.6` 同步顶层线。
- 验证：7.4～8.6 最小安装 shared / `--static` 全部通过，PHP 8.5 / 8.6 `audit`
  的 `component:xlswriter` 选项全部处置；烟测覆盖多 sheet、数字 / 字符串、公式缓存
  `=SUM(B2:B3)` 与 reader 读回、`--ri` reader enabled；shared `xlswriter.so` 的
  `libz.so.1` 解析到树内 `lib/phprt`，static `bin/php` 不动态链接 `libz`。记录见
  `tests/ci/history/20261224-1812-ext-xlswriter/`。

### 3.15 C3 simdjson（2026-12-24）

接入 PECL `simdjson` 4.0.0（`pecl/simdjson`，sha256
`1fb48fe579ff0b6b8f991f236c0caed1645f672baa2abf7b3f8c9f21488119c8`）：

- 组件 `packages/components/php/simdjson/`，`modes = ["static", "shared"]`、无外部
  `needs`，configure `--enable-simdjson`，ini `20-simdjson.ini`；compat 7.4～8.6。
  源码包自带 C++17 simdjson（`src/simdjson.cpp` / `src/simdjson.h`）；
  `PHP_REQUIRE_CXX()` 追加 `-lstdc++`，PHP 产品的 `gxx >= 9` toolchain 满足要求。
- `prepare` 修正上游 `config.m4` 只用 `$PHP_CONFIG --vernum` 的问题：static fold 在
  PHP 自身 configure 中运行时不保证有 php-config，改为优先使用 `$PHP_VERSION_ID`，
  否则回退 `$PHP_CONFIG --vernum`。
- 所有系列在 `simdjson_deps[]` 加入 `ZEND_MOD_REQUIRED("spl")` + `ZEND_MOD_END`：
  static fold 下 `simdjson` 的 MINIT 可能早于 `spl`，`spl_ce_RuntimeException` 为空
  会让 `SimdJsonException` 丢失父类（`getMessage()` 不可用并报动态属性弃用）。
- PHP 8.6 移除 `EMPTY_SWITCH_DEFAULT_CASE()` 宏：`src/simdjson_bindings.cpp` 两处调用
  替换为等价的 `default: ZEND_UNREACHABLE(); break;`。
- 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线，full-ext `[default_components]`
  加入 `simdjson`；`php-zts-embed@8.6` 同步顶层线。
- 验证：7.4～8.6 最小安装 shared / `--static` 16/16 通过；烟测覆盖
  `simdjson_is_valid`、`simdjson_decode`（数组/对象/标量）、`simdjson_key_value`、
  `simdjson_key_exists`、`simdjson_key_count`、非法 JSON 的 `SimdJsonException` 与
  非法 depth 的 `SimdJsonValueError`（含父类检查）；8.5 / 8.6 `audit` 的
  `component:simdjson` 选项全部处置；shared `simdjson.so` 只依赖系统基础库
  （`libstdc++` / `libm` / `libc` / `libgcc_s`），static `bin/php` 加载模块无
  not found。记录见 `tests/ci/history/20261224-1914-ext-simdjson/`。

### 3.16 C3 maxminddb（2026-12-24）

接入 PECL `maxminddb` 1.15.0 与树内 `libmaxminddb` 1.14.1：

- **`libmaxminddb` 1.14 / 1.14.1**
  - 组件 `packages/dep/libmaxminddb/`，CMake 构建；关闭
    `BUILD_TESTING` / `MAXMINDDB_BUILD_BINARIES`，按变体独立构建目录和
    `BUILD_SHARED_LIBS=ON/OFF` 产出 `lib/libmaxminddb.so` /
    `lib/libmaxminddb.a`，安装 `include/maxminddb.h`、
    `include/maxminddb_config.h`、`lib/pkgconfig/libmaxminddb.pc`。
- **`maxminddb` 1.15.0**
  - 组件 `packages/components/php/maxminddb/`，`modes = ["static", "shared"]`、
    `needs = ["libmaxminddb"]`、configure `--with-maxminddb`、ini
    `20-maxminddb.ini`；compat 7.4～8.6（`package.xml` 最低 PHP 7.2.0）。
  - PECL 1.15 归档把源码放在 `ext/` 下；`prepare` 在根无 `config.m4` 时执行
    `cp -a ext/. . && rm -rf ext` 展平，shared 与 static fold 均直接找到根
    `config.m4`。`--with-maxminddb-bundled`（PECL 不含子模块）与
    `--enable-maxminddb-debug` 记 ignored。
  - 1.14.0 起已把 `XtOffsetOf()` 换成 `offsetof()`，PHP 8.6 编译兼容；module entry
    `maxminddb_module_entry` 与头文件一致，无需 static 改名补丁。
  - 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线和各 Bundle
    `[deps] libmaxminddb = "1.14"`，full-ext `[default_components]` 加入
    `maxminddb`；`php-zts-embed@8.6` 同步。
- 测试数据：PECL 上游仅 3 个加载/反射/open_basedir PHPT；功能烟测使用
  `maxmind/MaxMind-DB` 官方 IPv4/IPv6 小型测试库，放在
  `tests/ci/history/20261224-2101-ext-maxminddb/data/`（Apache-2.0/MIT）。
- 验证：7.4～8.6 最小安装 shared / `--static` 16/16 通过；烟测覆盖 IPv4/IPv6
  测试库 metadata、`get()` / `getWithPrefixLen()`（如 IPv4 `1.1.1.1` 前缀 32、
  IPv6 `::2:0:0` 前缀 122）、未命中 null、关闭后读取、缺文件/非法文件异常；
  上游 3 个 PHPT 每系列/模式 3/3 PASS；8.5 / 8.6 `audit` 的
  `component:maxminddb` 选项全部处置；shared `maxminddb.so` 的
  `libmaxminddb.so.0.0.7` 解析到树内 `lib/phprt`，static `bin/php` 不动态链接
  `libmaxminddb`；`--ri` 显示 1.15.0 与 1.14.1 (system)。记录见
  `tests/ci/history/20261224-2101-ext-maxminddb/`。

### 3.17 C3 snappy（2026-12-24）

接入 `kjdev/php-ext-snappy` 0.2.3 与树内 `snappy` 1.3.1：

- **`snappy` 1.3 / 1.3.1**
  - 组件 `packages/dep/snappy/`，CMake 构建（C++11）；关闭
    `SNAPPY_BUILD_TESTS` / `SNAPPY_BUILD_BENCHMARKS`，按变体独立构建目录和
    `BUILD_SHARED_LIBS=ON/OFF` 产出 `lib/libsnappy.so`（SONAME
    `libsnappy.so.1`）/ `lib/libsnappy.a`，安装 `include/snappy.h`、
    `include/snappy-c.h`、`include/snappy-sinksource.h`、
    `include/snappy-stubs-public.h`；上游不提供 pkg-config。
- **`snappy` 0.2.3**
  - 组件 `packages/components/php/snappy/`，`modes = ["static", "shared"]`、
    `needs = ["snappy"]`、configure `--enable-snappy
    --with-snappy-includedir={dep:snappy}`、ini `20-snappy.ini`；compat 0.2 /
    7.4～8.6（PECL 无 snappy 包，使用 GitHub tag 归档）。
  - 上游归档的 `snappy/` 子模块为空；显式传 `--with-snappy-includedir` 进入外部库
    分支，只编 `snappy.c` 并链接树内库。该分支不调用 `PHP_REQUIRE_CXX()`，组件
    `env = {"LIBS": "-lstdc++"}` 让 configure 探测和 static fold 最终链接都能解析
    `libsnappy.a` 的 C++ 符号（沿用 `memcached` 做法）。
  - `php_snappy.h` 在 `ZEND_MODULE_API_NO >= 20190128` 时为空定义
    `TSRMLS_CC` / `TSRMLS_DC`；module entry 符号一致，无需 prepare 补丁。
  - 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线和各 Bundle
    `[deps] snappy = "1.3"`，full-ext `[default_components]` 加入 `snappy`；
    `php-zts-embed@8.6` 同步。
- 验证：7.4～8.6 最小安装 shared / `--static` 16/16 通过；烟测覆盖 fixed
  vector、空/二进制/大文本往返、非字符串和非法压缩数据警告；上游 11 个 PHPT 中
  6 个有效用例全部 PASS（5 个按大端 / PHP < 8 / 缺 APCu 跳过）；8.5 / 8.6
  `audit` 的 `component:snappy` 选项全部处置；shared `snappy.so` 的
  `libsnappy.so.1` 解析到树内 `lib/phprt`，static `bin/php` 不动态链接
  `libsnappy`，`ldd` 仅剩系统基础库（含 `libstdc++` / `libgcc_s`）；`--ri` 显示
  0.2.3 与 1.3.1。记录见 `tests/ci/history/20261224-2240-ext-snappy/`。

### 3.18 C3 uv（2026-12-25）

接入 `amphp/ext-uv` 0.3.1 与树内 `libuv` 1.53.0：

- **`libuv` 1.53 / 1.53.0**
  - 组件 `packages/dep/libuv/`，CMake 构建；关闭 `LIBUV_BUILD_TESTS` /
    `LIBUV_BUILD_BENCH`，`CMAKE_POSITION_INDEPENDENT_CODE=ON`、
    `CMAKE_BUILD_TYPE=Release`、`CMAKE_INSTALL_LIBDIR=lib`；shared / static 各用
    独立构建目录 `libuv-build-{variant}`，分别设 `LIBUV_BUILD_SHARED=ON` 与
    `LIBUV_BUILD_SHARED=OFF`（static 用 `on` 列表显式追加）。
  - shared 运行时 artifacts 只写 `lib/libuv.so`（产品树部署为 `libuv.so.1`），
    不把 `libuv.pc` 等非 ELF 文件放入运行时部署清单；公共 artifacts 包含
    `include/uv.h`、`include/uv/*.h` 与 `lib/pkgconfig/libuv-static.pc`。
- **`uv` 0.3.1**
  - 组件 `packages/components/php/uv/`，`modes = ["static", "shared"]`、
    `needs = ["libuv", component("sockets")]`、configure
    `--with-uv={dep:libuv}`、ini `21-uv.ini`；compat 0.3 / 8.0～8.6，
    依赖约束 `libuv = ["1.53"]`。
  - 上游 `PHP_ADD_EXTENSION_DEP(uv, sockets, true)` 对应硬依赖内置 `sockets`；
    显式传 `--with-uv` 目录进入非 pkg-config 分支，避免共享 / 静态 libuv 的
    pkg-config 文件名差异。
  - `env = {"LIBS": "-lpthread -ldl -lrt -lm"}` 供 static fold 链接 `libuv.a`
    时补齐依赖；Linux / PHP 8.6 下无需 prepare 补丁，`uv_tcp_open` /
    `uv_udp_open` 可直接接收 `sockets` 的 `Socket` 对象；`uv_poll_init` 在 PHP 8
    的 `Z_PARAM_RESOURCE` 只接受 stream 资源，属于上游既有行为。
  - 写入 8.0～8.6 `php@` / `php-full-ext@` 顶层线和各 Bundle
    `[deps] libuv = "1.53"`，full-ext `[default_components]` 加入 `uv`；
    `php-zts-embed@8.6` 同步。
- 验证：8.0～8.6 最小安装 shared / `--static` 14/14 通过；烟测覆盖 `uv_async`、
  `uv_timer`、`Socket` 对象经 `uv_tcp_open` + `uv_read_start` 读写与 stream 资源
  经 `uv_poll_init` 轮询；上游 57 个 PHPT 每系列每模式 54 PASS / 2 SKIP /
  1 无 tty 环境失败（`800-uv_tty.phpt` 在 pty 下单跑 PASS）；8.5 / 8.6 `audit`
  的 `component:uv` 选项全部处置为 configure / ignored；shared `uv.so` 的
  `libuv.so.1` 解析到树内 `lib/phprt`，static `bin/php` 不动态链接 `libuv`；
  `--ri` 显示 0.3.1 与 1.53。记录见
  `tests/ci/history/20261225-0850-ext-uv/`。

### 3.19 C3 yac（2026-12-25）

接入 PECL `yac` 3.0.3：

- **版本与来源**
  - 3.0.3 的 `package.xml` 最低要求 PHP 7.0.0；按项目系列 compat `3.0` 覆盖
    PHP 7.4、8.0～8.6。
  - `source.toml` 使用 `https://pecl.php.net/get/yac-3.0.3.tgz`，sha256
    `6a821950d00b65b9473fd3dfd79d2fc88d21a537f92dcbd4f375867e475bc7a4`；
    upstream 取 `https://pecl.php.net/rest/r/yac/allreleases.xml` 的 stable。
- **上游变化与配置**
  - 3.0.3 默认编译随包 `compressor/lz4/lz4.c`，已移除 FastLZ 与 JSON /
    MsgPack / igbinary serializer；因此旧计划中的 `fastlz` dep 与 `igbinary`
    feature 均不适用，组件没有外部依赖与可选 feature，各 Bundle 不新增
    `[deps]`。
  - `config.m4` 的选项只有 `--enable-yac`、`--enable-debug`、
    `--with-system-lz4`：recipe 固定 `--enable-yac`，后两项记 `ignored`。
  - 默认 `yac.enable_cli=0`；CLI 下未带 `-d yac.enable_cli=1` 时 `new Yac()`
    抛 `Exception: Yac is not enabled`。
- **recipe 与 static fold**
  - 组件 `packages/components/php/yac/`，`modes = ["static", "shared"]`、
    `modules = ["yac"]`、`tools = [tool("autoconf", min = "2.68")]`、
    ini `20-yac.ini`。
  - 静态折叠不定义 `HAVE_CONFIG_H`，也没有 phpize 的 `config.h`；`yac` 的底层
    storage 源码因而看不到 PHP 顶层 `php_config.h` 的 `HAVE_SHM_MMAP_ANON` /
    `HAVE_SSE_CRC32`，报 `#error(no builtin shared memory supported)`。`prepare`
    在 `yac.c`、`serializer/yac_serializer.c`、`storage/yac_storage.c`、
    `storage/yac_storage.h`、`storage/yac_atomic.h`、
    `storage/allocator/yac_allocator.h`、`storage/crc/yac_crc32.c` 的
    `#ifdef HAVE_CONFIG_H` 分支后补 `#else #include "php_config.h" #endif`，
    以 `grep -q 'phprt: php_config.h' storage/yac_storage.c` 保证幂等；shared
    分支不变，工作区残留 shared `config.h` 也不影响静态构建。
  - 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线与
    `php-zts-embed@8.6`，full-ext `[default_components]` 加入 `yac`；
    `php-full-ext@8.6` 默认 79 个扩展、30 个外部扩展。
- 验证：7.4～8.6 最小安装 shared / `--static` 16/16 通过；烟测覆盖版本/常量、
  `set`/`get`/`add`/`delete`、多键/前缀、`has`/`info`/`dump`、数组 / 对象 /
  二进制往返、压缩阈值大文本、替换、`flush` 与超长前缀异常；上游 70 个 PHPT
  每系列每模式 61 PASS / 9 SKIP / 0 FAIL（skip 为缺 `pcntl`、serializer 未启用、
  functional API 未启用与仅 debug 构建）；shared `yac.so` 仅依赖 `libc`，static
  `bin/php` 不链接 `liblz4`；`--ri yac` 显示 3.0.3 与 `mmap`；8.5 / 8.6 `audit`
  的 `component:yac` 选项全部处置；另验证 PHP 8.5.14 NTS + clang 21.1.8 + LTO
  的 shared / `--static` 最小安装与 smoke。记录见
  `tests/ci/history/20261225-1800-ext-yac/`。

### 3.20 内置扩展 dba（2026-12-25，7.4～8.6）

- **组件**：各系列 `ext/dba.star`，`--enable-dba`，`modes = ["static", "shared"]`；
  7.4～8.6 上游 `ext/dba/config.m4` 的选项相同，8 份 recipe 内容一致。不写
  `BUILTIN_DISABLE`（上游默认不编 dba），不进 `[default_components]`。
- **handler feature**：`cdb` / `inifile` / `flatfile` 随源码附带，未选中时显式传
  `--without-cdb` / `--disable-inifile` / `--disable-flatfile`（上游开启 dba 时这三个默认开）；
  `db4` / `qdbm` / `lmdb` 分别 `needs` `berkeley-db` / `qdbm` / `lmdb`。`php@` bundle
  的 `[component_options.dba."<系列>"]` 默认打开 `cdb` / `inifile` / `flatfile`。
  gdbm、ndbm、dbm、db1～db3、tcadb 记 ignored。
- **新增依赖**
  - `berkeley-db` 5.3（5.3.28，Sleepycat 许可证的最后一条线）：GCC 14+ 把 configure
    探测程序的 `main() {` 当错误，mutex 探测失败会退到已删除的 FCNTL mutex 而报错，
    configure 加 `-std=gnu17 -Wno-error=implicit-int -Wno-error=implicit-function-declaration`；
    `src/dbinc/atomic.h` 的 `__atomic_compare_exchange` 与 GCC 内建同名，按 Fedora
    libdb 补丁用 sed 改名；只编 `libdb-5.3.la` / `libdb.a`。
  - `qdbm` 1.8（1.8.78，上游已停维护；fallabs.com 已失效，改用 dbmx.net）：上游
    Makefile 把 `-L$HOME/lib -L/usr/local/lib` 和 `LD_RUN_PATH` 写进链接命令，构建时
    覆盖 `LIBLDFLAGS` / `LDENV`，只编库。
  - `lmdb` 0.9（0.9.36）/ 1.0（1.0.2）：上游只有 `libraries/liblmdb/Makefile`；0.9 的
    `liblmdb.so` 无 SONAME、不生成 `lmdb.pc`，recipe 手写一份；1.0 的 SONAME 是
    `liblmdb.so.1`。两条线在 7.4～8.6 都通过，bundle 默认 `lmdb = "1.0"`。
- **验证**：36/36 通过、无警告。8 个系列 × 产品 shared / `--static` × lmdb 0.9 / 1.0
  的 32 个六 handler 用例；7.4 / 8.5 / 8.6 的 `dba=mode:shared`（`dba.so`）3 个；8.5
  只用 bundle 默认 feature 1 个。烟测 `tests/php-ext/dba.php` 覆盖每个 handler 的写、读、
  替换、删除、遍历、二进制值（inifile 只测文本值）和重开读取；shared 用例三个库都解析到
  树内 `lib/phprt`，static 用例不动态链接它们；7.4 / 8.5 / 8.6 `audit` 的
  `component:dba` 选项全部处置。记录见 `tests/ci/history/20261225-2300-ext-dba/`。

### 3.21 内置扩展 odbc / pdo_odbc（2026-12-26，7.4～8.6）

- **组件**：各系列 `ext/odbc.star`、`ext/pdo_odbc.star`，`modes = ["static", "shared"]`；不写
  `BUILTIN_DISABLE`（上游默认不编这两个扩展），不进 `[default_components]`，也未加入
  `php-full-ext`。`pdo_odbc` 的 `needs` 还包含组件 `pdo`，选择它会自动带入 `pdo`。
- **依赖 `unixodbc` 2.3（2.3.14）**：上游只提供源码；统一只保留 `libodbc` / `libodbcinst`、
  public 头文件和 `odbc.pc` / `odbcinst.pc`，删除 `isql` / `odbcinst` 等命令、man、
  示例 ini 和 `libodbccr`。`libltdl` 以 convenience 库编进库；configure 生成的 pc 把
  `Libs.private` 写成构建目录的 `$(top_build_prefix)libltdl/libltdlc.la`，安装后改为
  `-lpthread`，静态 `bin/php` 才能链接 `libodbc.a`。shared 的 `libodbc.so.2` /
  `libodbcinst.so.2`、static 的 `libodbc.a` / `libodbcinst.a` 都实测通过。
- **odbc 选项**：7.4～8.4 的 `ext/odbc/config.m4` 还有 Adabas D、SAP DB、Solid、Empress、
  Empress BCS、custom ODBC、Easysoft OOB、DBMaker、`--with-odbcver`；8.5 / 8.6 删除了
  这些旧 flavour，只剩 IBM DB2、custom ODBC、iODBC、unixODBC。固定用
  `--with-unixODBC`（pkg-config `odbc`），其余全部 `ignored`。`odbc` 的 shared 独立构建
  另有 phpize 行为：这些 `PHP_ARG_WITH` 没有显式默认值（第 4/5 参数），phpize 的
  `PHP_ALWAYS_SHARED` 会把它们强制成 `shared/yes`，只传 `--without-*` 也会被改回
  `yes`，于是第一个 IBM DB2 分支报缺 `/home/db2inst1/sqllib/include/sqlcli1.h`。
  `odbc` 的 `prepare` 用幂等的 `perl -0pi` 给非 unixODBC 选项补 `[no], [no]`（带
  `phprt: odbc unixodbc only` 标记），并在 configure 固定传对应 `--without-*`；static
  fold 走产品 configure，不受 phpize 的强制 shared 行为影响。
- **pdo_odbc 选项**：7.4～8.3 的 `config.m4` 没有 pkg-config 分支，`unixODBC` flavour 必须带
  第二个 `DIR` 字段，recipe 传 `--with-pdo-odbc=unixODBC,{dep:unixodbc}`；8.4 起上游改走
  pkg-config `odbc`，传 `--with-pdo-odbc=unixODBC`。两个阶段都声明 `needs` 里的
  `unixodbc` 与 `pdo`。
- **验证**：19/19 通过、无 `警告:`。8 个系列 × 产品 shared / `--static` 运行 `odbc` +
  `pdo_odbc` 16 个最小安装用例；7.4 / 8.4 / 8.6 的 `odbc=mode:shared` +
  `pdo_odbc=mode:shared` 3 个用例（`odbc.so` / `pdo_odbc.so`、对应 ini）。每个用例检查
  `-m`、`--ri`（产品级 `ODBC library => unixODBC`；7.4 / 8.4 shared module 的该字段
  来自 PHP 本体的 `main/build-defs.h`、显示为空，其余检查与烟测正常）、shared 树内
  `libodbc.so.2` 解析、static 不动态链接 `libodbc`，并跑 `tests/php-ext/odbc.php`、
  `tests/php-ext/pdo_odbc.php`：SQLite3 与
  GreatSQL 两条连接串（直连 DSN 与 `odbc.ini` 别名），覆盖建表、增删改查、预编译参数、
  取行方式、元数据、事务回滚 / 提交和错误路径。`audit` 对 7.4～8.6 的 `component:odbc`
  / `component:pdo_odbc` 选项全部处置（`odbc` 7.4～8.4 有 11 项、8.5/8.6 有 3 项 ignored，
  `pdo_odbc` 的 `--with-pdo-odbc` 为 configure）。夹具是 `sqliteodbc` 0.99991（内嵌 SQLite
  3.55.0；GCC 15 下夹具编译传 `-std=gnu17 -Wno-error=incompatible-pointer-types` 等）与
  MariaDB Connector/ODBC 3.2.11（Connector/C 3.4.12），连本脚本启动的临时
  GreatSQL 8.4.4-5 实例（端口 33999）；驱动只是测试夹具，不进产品依赖。记录见
  `tests/ci/history/20261226-1932-ext-odbc/`。
- **未测**：上游 `ext/odbc/tests` / `ext/pdo_odbc/tests` PHPT 的 MySQL 类子集（需要把
  驱动/DSN 环境变量套到全部用例，本次只跑自写烟测与 SQLite3 相关路径）、ZTS、
  `php-full-ext@8.6` 完整静态安装；PHP 本身不带 ODBC 驱动，运行时还需用户安装数据库驱动。

### 3.22 PIE xattr（2026-12-28，7.4～8.6，仅 Linux）

接入 PECL `xattr` 1.4.2：

- **组件**：`packages/components/php/xattr/`，`modes = ["static", "shared"]`、
  `modules = ["xattr"]`、`tools = [tool("autoconf", min = "2.68")]`、configure
  `--with-xattr`、ini `20-xattr.ini`；上游 `config.m4` 只检查 glibc 的
  `sys/xattr.h`，不链接 libattr，也没有其他外部依赖。`PLATFORM` 与 compat 均限定
  Linux；compat `1.4` 覆盖 7.4～8.6。
- **bundle**：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `xattr = "1.4"`；full-ext `[default_components]` 加入 `xattr`；无新增 `[deps]`。
- **验证**：7.4～8.6 最小安装 shared / `--static` 16/16 通过；`tests/php-ext/xattr.php`
  覆盖 `xattr_supported`、`set` / `get` / `list` / `remove`、`XATTR_USER` /
  `XATTR_ALL`、`XATTR_CREATE` / `XATTR_REPLACE`、二进制值、缺失属性不告警与错误路径；
  8.5 / 8.6 `audit` 的 `component:xattr` 选项处置为 configure；记录见
  `tests/ci/history/20261228-1500-ext-xattr/`。
- **未测**：上游 PHPT（`003-set-get-link.phpt` 需要 root 且预期依赖 SELinux 属性）、
  `php-full-ext@8.6` 完整安装与 ZTS 变体。

### 3.23 PIE lzf（2026-12-29，7.4～8.6）

接入 PECL `lzf` 1.7.1：

- **组件**：`packages/components/php/lzf/`，`modes = ["static", "shared"]`、
  `modules = ["lzf"]`、`tools = [tool("autoconf", min = "2.68")]`、configure
  `--enable-lzf`、ini `20-lzf.ini`；默认编译随包 `lib/` 里的 liblzf，不新增 dep；
  `--enable-lzf-better-compression`（压缩率优先）和 `--with-liblzf`（系统库）记
  `ignored`。compat `1.7` 覆盖 7.4～8.6（1.7.0 起要求 PHP >= 7.2）；1.7.1 修复
  PHP 8.6 的 `php_stream_filter_ops` seek 方法。上游归档下载名为大写的
  `LZF-1.7.1.tgz`。
- **bundle**：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `lzf = "1.7"`；full-ext `[default_components]` 加入 `lzf`；无新增 `[deps]`。
- **验证**：7.4～8.6 最小安装 shared / `--static` 16/16 通过；`tests/php-ext/lzf.php`
  覆盖 `lzf_compress` / `lzf_decompress` 往返、固定向量、二进制与空串、`lzf_optimized_for`、
  `lzf.compress` 流过滤器的 `ZV` 分块 framing（小输入未压缩块、大输入压缩块）与损坏数据
  warning；8.5 / 8.6 `audit` 的 `component:lzf` 选项处置为 configure / ignored；记录见
  `tests/ci/history/20261229-2200-ext-lzf/`。
- **未测**：上游 PHPT（`005.phpt` 的 `lzf.decompress` 流过滤器自 1.x 起未实现，上游标
  XFAIL；`lzf.compress` 过滤器已验证）、`php-full-ext@8.6` 完整安装与 ZTS 变体；
  `--enable-lzf-better-compression` 与 `--with-liblzf` 未启用。

### 3.24 PIE timezonedb（2026-12-29，7.4～8.6）

接入 PECL `timezonedb` 2026.6（对应 IANA tzdata 2026f）：

- **组件**：`packages/components/php/timezonedb/`，`modes = ["static", "shared"]`、
  `modules = ["timezonedb"]`、`tools = [tool("autoconf", min = "2.68")]`、configure
  `--enable-timezonedb`、ini `20-timezonedb.ini`；无外部依赖、无 `prepare`，只依赖
  PHP 的 `date` 扩展头文件和 `timelib`。版本线 `2026` 按年份，artifact `2026.6`；
  compat 覆盖 7.4～8.6。生成的 `timezonedb.h` 约 6.5MB、598 个时区；扩展没有对外函数，
  MINIT 调用 `php_date_set_tzdb()` 注册替换数据库（`php_date_set_tzdb()` 只在扩展
  版本高于 PHP 内置 tzdb 时生效，本矩阵各 PHP 版本内置版本更旧）。
- **bundle**：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `timezonedb = "2026"`；full-ext `[default_components]` 加入 `timezonedb`；无新增 `[deps]`。
- **验证**：7.4～8.6 最小安装 shared / `--static` 16/16 通过；`tests/php-ext/timezonedb.php`
  断言扩展加载、`phpversion('timezonedb')` 与 `timezone_version_get()` 为 `2026.6`、
  `DateTimeZone::listIdentifiers()`、UTC / Asia/Shanghai 偏移以及 `strtotime` / `date`
  行为；8.5 / 8.6 `audit` 的 `component:timezonedb` 选项处置为 configure；记录见
  `tests/ci/history/20261229-2250-ext-timezonedb/`。
- **未测**：上游无 PHPT；`php-full-ext@8.6` 完整安装与 ZTS 变体未跑。

### 3.25 PIE apfd（2026-12-30，7.4～8.6）

接入 PECL `apfd` 1.0.3：

- **组件**：`packages/components/php/apfd/`，`modes = ["static", "shared"]`、
  `modules = ["apfd"]`、`tools = [tool("autoconf", min = "2.68")]`、configure
  `--enable-apfd`、ini `20-apfd.ini`；无外部依赖、无 `prepare`、无 INI / 函数 / 常量。
  RINIT 在非 POST 请求上查找 `SG(known_post_content_types)`，调用已注册的
  `post_reader` / `default_post_reader` / `sapi_handle_post()`，把结果写回 `$_POST` /
  `$_FILES`；只在 Web SAPI（含 `cli-server`）生效。compat 覆盖 7.4～8.6。
- **bundle**：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `apfd = "1.0"`；full-ext `[default_components]` 加入 `apfd`；无新增 `[deps]`。
- **验证**：7.4～8.6 最小安装 shared / `--static` 与 `json_post` 合并安装 16/16 通过；
  `tests/php-ext/apfd.php` 启动当前 PHP 的 `cli-server`，覆盖 PUT URL-encoded（含
  charset）、PUT multipart 字段与文件上传、PATCH、POST 原生解析、空请求体，以及加载
  `json_post` 时的 PUT/PATCH JSON 联合解析；8.5 / 8.6 `audit` 的 `component:apfd`
  选项处置为 configure；记录见 `tests/ci/history/20261230-1540-ext-apfd-json-post/`。
- **未测**：上游 PHPT 未跑（`001`～`003` 需 `--PUT--` SAPI 测试环境，
  `json_post001` 需 `json_post`）；`php-full-ext@8.6` 完整安装与 ZTS 变体未跑。

### 3.26 PIE json_post（2026-12-30，7.4～8.6）

接入 PECL `json_post` 1.1.0：

- **组件**：`packages/components/php/json_post/`，`modes = ["static", "shared"]`、
  `modules = ["json_post"]`、`tools = [tool("autoconf", min = "2.68")]`、configure
  `--enable-json-post`、ini `20-json_post.ini`；无外部库，硬依赖 PHP 内置 `json`
  （`ZEND_MOD_REQUIRED("json")`）。MINIT 注册 `text/json` 与 `application/json` 的
  SAPI POST 处理器；INI 为 `json_post.flags`、`json_post.onerror.{response,exit,warning}`；
  解析 JSON 请求体，在结果是非空数组/对象时替换 `$_POST`，并注册运行期常量
  `JSON_POST_ERROR`。
- **PHP 8.6 补丁**：`prepare` 仅在 8.6 做两处兼容：`JSON_G(error_code)` →
  `JSON_G(error_details).code`（PHP 8.6 `ext/json` 全局错误结构变化）；`zval_dtor(arg)`
  → `zval_ptr_dtor_nogc(arg)`（PHP 8.6 删除 `zval_dtor` 宏，底层函数相同）。
- **bundle**：7.4～8.6 `php@` / `php-full-ext@` 顶层及 `php-zts-embed@8.6` 加入
  `json_post = "1.1"`；full-ext `[default_components]` 加入 `json_post`；无新增 `[deps]`。
- **验证**：7.4～8.6 最小安装 shared / `--static` 与 `apfd` 合并安装 16/16 通过；
  `tests/php-ext/json_post.php` 启动 `cli-server`，覆盖 POST `application/json` /
  `text/json` / 带 charset、嵌套对象、空对象、根数组、标量忽略、畸形 JSON 默认行为、
  `flags=0` 解析为 `stdClass`、`onerror.response` + warning、`onerror.exit`，以及加载
  `apfd` 时的 PUT/PATCH JSON 联合解析；8.5 / 8.6 `audit` 的 `component:json_post`
  选项处置为 configure；记录见 `tests/ci/history/20261230-1540-ext-apfd-json-post/`。
- **未测**：上游 12 个 PHPT 未跑（依赖 `--POST_RAW--` CGI 环境）；`php-full-ext@8.6`
  完整安装与 ZTS 变体未跑；`json_post.flags` 的 32 位大整数场景未单独验证（本地 64 位）。

## 4. 本轮变更

- `crates/upstream/src/version.rs`：预发布后缀排在正式版之前，补丁字母保持不变；单测覆盖 `8.6.0RC3 < 8.6.0`。
- `packages/**/source.toml`：`8.6` 线追加 `8.6.0`；`[ssh2]` 增加 `1.6` 线。
- `packages/components/php/ssh2/package.toml`：`[compat."1.6"]` 产品范围 `8.6`。
- `bundles/product/php/php@8.6.toml`：增加 `ssh2 = "1.6"`。
- `packages/product/php-8.6/php.star`：注释与核对依据改为 `php-8.6.0`。
- 文档同步：`docs/design/ADD-RECIPE.md`、`docs/design/CATALOG-UPDATE.md`、
  `docs/design/TOOLS.md`。

## 5. 不在本轮范围

- redis 6.4.0 稳定版发布后再加 `6.4` 线；当前 6.4.0RC1 不写入 catalog。
- xdebug 3.6.0 稳定版发布后再加 `3.6` 线；当前 3.6.0alpha1 不写入 catalog。
- swoole 需要等上游在正式源码里解除 PHP 8.6 的版本上限。
- apcu、msgpack、igbinary、protobuf、imagick、memcached、yaml、amqp、rdkafka 需要等上游适配 PHP 8.6 的新版本。

## 6. 验收

本地已执行：

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

cargo run -- catalog update php --dry-run
cargo run -- plan php@8.6
cargo run -- install php@8.6
cargo run -- add php@8.6 ssh2
```

结果：

- `catalog update php --dry-run` 的 8.6 线显示「无更新 8.6.0」。
- `plan php@8.6` 的 tree 是 `.phprt/php-8.6.0`。
- `install php@8.6` 成功，`./myphp-8.6 -v` 输出 `PHP 8.6.0`。
- `add php@8.6 ssh2` 成功，`./myphp-8.6 -m` 包含 `ssh2`，`ssh2_connect()` 存在。
- 默认模块包含 `curl`、`mbstring`、`mysqli`、`openssl`、`pcntl`、`pdo_mysql`、`pdo_sqlite`、`shmop`、`sockets`、`sodium`、`sqlite3`、`sysvmsg`、`sysvsem`、`sysvshm`、`zip`。
