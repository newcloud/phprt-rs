# 2026-12-09 libcurl 依赖开关 / CA 路径核对

为 [docs/plan/LIBCURL-DEPS.md](../../../docs/plan/LIBCURL-DEPS.md) 做的只读核对，没有改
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

结果：全部结论写进 plan 文档第 1–6 节。

没测：

- 6 个新依赖库的实际构建（libpsl 的 `--enable-builtin`、krb5 的 build system 都还没跑过）。
- 7.88 线在 phprt 里真正接上 libpsl / ldap 之后的构建结果，只验证了 configure 选项层面。

可能问题：krb5 是最可能卡住的一环；`build_env` 把全部 deps 前缀注进
`CPPFLAGS`/`LDFLAGS`，上游自动探测可能捡到非预期库，靠 feature 的 `disable` 兜住。
