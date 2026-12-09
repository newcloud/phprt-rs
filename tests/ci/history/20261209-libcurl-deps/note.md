# 2026-12-09 libcurl 依赖开关落地验证

对应方案：[docs/history/completed/LIBCURL-DEPS.md](../../../docs/history/completed/LIBCURL-DEPS.md)。

测了什么（`test.sh` 是可重跑的脚本，全部用 `--offline`）：

- php@8.5 默认安装：libcurl 打开 `ssl` / `nghttp2` / `zlib` / `libidn2`，其余
  full 段开关关闭；`libz.so.1` 和 `libcurl.so.4` 都从树内 `lib/phprt` 解析；
  `https://curl.se/` 请求成功。
- zlib 负向：`--component 'curl=dep:libcurl[-zlib]'` 后 `config.log` 是
  `zlib: no (--without-zlib)`，`curl_config.h` 里 `HAVE_LIBZ` 未定义；PHP 的 zlib
  扩展仍在闭包里，但 libcurl 没有回落到它。
- full 段全开：`brotli` / `libpsl` / `libssh` / `ldap` / `gssapi` 全部打开，
  configure 摘要出现 `SSH enabled (libssh)`、`LDAP/LDAPS enabled`、`PSL enabled`、
  `GSS-API enabled`，协议列表多了 `ldap ldaps scp sftp`。
- 静态 + `--disable-default-component zlib`：`bin/php` 的 NEEDED 只剩
  libc / libm / libgcc；`strings` 有 `zlib-ng`，`curl_version()['libz_version']`
  是 `1.3.1.zlib-ng`，说明链接的是树内 zlib-ng 静态库。
- php@7.4（libcurl 7.88.1）的 full 段：7.88 的 configure 摘要同样全开；TLS 请求成功。
- CA：`#undef CURL_CA_BUNDLE` / `#undef CURL_CA_PATH` / `#define CURL_CA_FALLBACK 1`，
  产物 `strings` 里没有 `/etc/ssl` 或 `/etc/pki`。

结果：全部通过。构建日志在 `/home/z/testphp/build/logs/`。

没测：

- `cargo run -- audit php@8.5` 在当前工作区因为 13 个可选组件（swoole / xdebug /
  redis 等）源码没解压而失败，和本次改动无关；没有为它们单独装一遍。
- 用户刚把 bundle 的 linker 改成 mold；本轮构建都在改之前完成，没有用 mold 重编。
- 静态构建只跑了默认集（zlib / libidn2），没有跑 full 段的静态变体
  （brotli / libpsl / libssh / krb5 / openldap）。
- gssapi 只验证了编译和 `curl_version()`，没有真实 KDC 环境跑 SPNEGO。
- LDAP 只验证了编译和协议列表，没有连真实 LDAP 服务器。

可能问题：

- libcurl 的 9 个 feature 目前只在 8.23 和 7.88 上实测；以后新增 libcurl 线要重跑
  `test.sh` 的对照项。
- `--component 'curl=dep:libcurl[...]'` 是合并进 state，不是替换；关默认项必须写
  `-名字`。文档已注明，但用惯了“整份替换”的人容易误用。
