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

> 实施说明：PHP 8.6 的 Package 迁移完成后，事实来源位于 `packages/product/php-8.6/`（产品、22 个内置组件和 `ext/` Recipe）、`packages/components/php/ssh2/`、`packages/dep/` 与 `bundles/product/php/php-8.6.toml`；旧的迁移前文件已归档到 `old_recipes/`，不进入 Git、不再参与加载。迁移边界见 [PACKAGE-MIGRATION.md](PACKAGE-MIGRATION.md)。


按 `php-8.6.0` 的 `ext/`、`config*.m4` 和 `configure --help` 核对：

- `BUILTIN_EXTS` 正确：`ext/imap` 只剩 `tests`，没有 `config.m4`；`ext/skeleton` 是扩展模板，不参与构建。
- `BUILTIN_DISABLE` 的 `--without-*` / `--disable-*` 开关全部仍然有效。
- `TARGETS` 的 CLI / CGI / FPM 开关全部仍然有效；`--disable-fpm` 仍然不存在。
- 产品 `configure` 的 `--without-pear`、`--enable-filter`、`--enable-phar`、`--enable-fileinfo`、`--enable-bcmath`、`--enable-calendar`、`--enable-exif` 均有效。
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
- 8.6 bundle 的顶层扩展默认线目前只有 `ssh2 = "1.6"`；其余扩展没有写入 `LINES`，
  显式选择会停在选线阶段，不会产出必失败的计划。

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
- 7.4 ~ 8.5 的 ICU 线（7.4 / 8.0 用 73.2，8.1 ~ 8.5 用 77.1）和选择依据见
  `docs/plan/PHP-EXTENSIONS.md` §5.5；多版本矩阵脚本同样在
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

## 4. 本轮变更

- `crates/upstream/src/version.rs`：预发布后缀排在正式版之前，补丁字母保持不变；单测覆盖 `8.6.0RC3 < 8.6.0`。
- `packages/**/source.toml`：`8.6` 线追加 `8.6.0`；`[ssh2]` 增加 `1.6` 线。
- `packages/components/php/ssh2/package.toml`：`[compat."1.6"]` 产品范围 `8.6`。
- `bundles/product/php/php-8.6.toml`：增加 `ssh2 = "1.6"`。
- `packages/product/php-8.6/php.star`：注释与核对依据改为 `php-8.6.0`。
- 文档同步：`docs/design/ADD-RECIPE.md`、`docs/design/CATALOG-UPDATE.md`、
  `docs/design/TOOLS.md`、`docs/plan/SWOOLE.md`。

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
