# opcache 默认组件验收（PHP 7.4 ~ 8.6）

日期：2026-11-29。实现见 `recipes/components/php/opcache.star`、`recipes/bundles/php/*.toml`；
现行契约见 `docs/CONTRACT.md`、`docs/FEATURES.md`。

## 上游差异

- 7.4 ~ 8.4：`ext/opcache/config.m4` 启用后写死 `ext_shared=yes`，只能 shared，
  有 `--disable-opcache`；产品用 `--disable-opcache` 关掉内置构建，组件用 phpize
  单独编 `opcache.so`，由 `10-opcache.ini` 的 `zend_extension` 加载。
- 8.5 ~ 8.6：RFC「Make OPcache a non-optional part of PHP」后删除
  `--enable-opcache/--disable-opcache`，`PHP_NEW_EXTENSION(..., [no])` 强制 static、
  总是加载；没有 `opcache.so`，也没有关闭参数。

## 实测矩阵

root 用 `phprtv3` 仓库根，复用 `.phprt` 和 `/home/z/testphp/build`。

| 系列 | 方式 | 结果 |
| --- | --- | --- |
| 7.4 | 最小 install（只留 opcache） | `php -m` 有 `Zend OPcache`；shared 构建 |
| 8.0 | 最小 install | 同上 |
| 8.1 | 最小 install | 同上 |
| 8.2 | `add opcache=mode:shared` | 同上 |
| 8.3 | `add opcache=mode:shared` | 同上 |
| 8.4 | `add opcache=mode:shared` | 同上 |
| 8.5 | `add opcache=mode:static` | 静态加载；没有 `10-opcache.ini` |
| 8.6 | `add opcache=mode:static` | 同上 |

补充验证：

- `phpize` 单独构建 8.2 / 8.4 的 `opcache.so` 成功，可以 `zend_extension` 加载；
- 8.6 的 `phpize` 构建 `modules/` 为空，确认 8.5/8.6 不能 shared；
- `zend_extension=opcache.so` 通过 `extension_dir` 解析；
- `opcache.enable_cli=1` + `opcache.jit=tracing` + `opcache.jit_buffer_size=32M`
  在 8.4 / 8.5 / 8.6 都能让 `opcache_get_status()['jit']['enabled']` 为 true
  （没有默认开启，保持上游 `jit=disable`）；
- 8.4 `remove opcache --force` 会删 `opcache.so` 和 ini，`php -m` 不再有；
  重新 `add` 后恢复；
- 8.5 `remove opcache --force` 只改 state，`php -m` 仍有 `Zend OPcache`，
  这是上游强制静态的预期限制。

## 已知问题

- `audit` 在 7.4 ~ 8.5 仍会因既有 recipe 未处置的选项失败：
  7.4 的 `openssl --with-kerberos`、7.4 ~ 8.4 的 `pdo_mysql --with-zlib-dir`，
  以及未解压的外部组件。opcache 本身的选项在 8 个系列都已处置。
- bundle 默认集只对新项目生效；已有 state 的树要 `add php@<系列> opcache=mode:shared`
  （8.5/8.6 用 `=mode:static`）才会加进来。
