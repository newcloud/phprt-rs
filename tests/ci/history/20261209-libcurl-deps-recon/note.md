# 2026-12-09 libcurl 依赖开关 / CA 路径核对

为 [docs/history/completed/LIBCURL-DEPS.md](../../../docs/history/completed/LIBCURL-DEPS.md) 做的只读核对，没有改
recipe、没有重装任何东西。

测了什么：

- Fedora 43 `curl-8.15.0-12.fc43.src.rpm` 的 `curl.spec`（`get_and_extract.sh` 按
  `libcurl*.src.rpm` 找文件匹配不上，源包名是 `curl-*`，手工 `rpm2cpio | cpio` 解压到
  `source/curl-8.15.0-12.fc43.src/`）。
- `curl-7.88.1` 和 `curl-8.23.0` 的 `configure --help` / `configure.ac`：确认
  `--with-libpsl` 在 7.88 上路径被忽略、`--with-ldap=PATH` 在 7.88 上不存在（只有
  `WARNING: unrecognized options`，退出码 0）。
- 现有产物：`config.log` 里 `CURL_CA_BUNDLE=/etc/ssl/certs/ca-certificates.crt`、
  `CURL_CA_PATH=/etc/ssl/certs`，`libcurl.so` 的 `strings` 也能看到；`zlib` 是
  `enabled` 但 recipe 的 `needs` 为空，说明是从构建机捡的。
- PHP：ini 里的 `${SSL_CERT_FILE}` 由 PHP 自己展开（`include_path` 同样验证）；走
  `entry.sh` 时 `curl.cainfo` 指向树内 `etc/ssl/cert.pem`，绕过 `entry.sh` 时为空。
- zlib 的 provider：`defaults.toml` 是 `zlib = "zlib-ng-compat@2.3"`；
  `.phprt/php-8.6.0/.phprt-deps.json` 里 key 是槽名 `zlib`、`package` 是
  `zlib-ng-compat`；opt 产物有 `include/zlib.h`、`lib/libz.so`、`lib/pkgconfig/zlib.pc`，
  头里 `ZLIB_VERSION` 是 `"1.3.1.zlib-ng"`。
- 静态链接面：`libcurl.pc` 的 `Libs` 带 `-lz`；`.phprt/php-8.6.0/bin/php` 的
  `NEEDED` 里没有 libcurl（默认 static libcurl），所以 `-lz` 解析到哪份 `.a` 不会
  在 `ldd` 上暴露。
- `src/audit.rs`：`audited` 只对 `Kind::Component` 为真，dep 的 `options` 恒为空，
  `Report::missing()` 也只统计 audited 的组件 —— dep 漏处置不报错。

结果：全部结论写进 plan 文档（§1–§6，含 §2.1 的 zlib 展开）。

没测：

- 6 个新依赖库的实际构建（libpsl 的 `--enable-builtin`、krb5 的 build system 都还没跑过）。
- 7.88 线在 phprt 里真正接上 libpsl / ldap 之后的构建结果，只验证了 configure 选项层面。

可能问题：krb5 是最可能卡住的一环；`build_env` 按节点的 `link_closure` 注前缀，
闭包里可能有非当前 feature 选中、但被别的 feature 带进来的库（如 libpsl 带进
libidn2），上游自动探测会捡到，靠 feature 的 `disable` 兜住。
