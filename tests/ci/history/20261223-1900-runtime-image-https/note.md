# 2026-12-23 19:00 最小运行镜像 HTTPS 与 CA 证书读取验证

验证 `phprt build` 产出的最小 PHP 镜像在仅有 bundled CA 文件的情况下可以：
加载 `openssl` / `curl` 扩展、访问 HTTPS、读取并校验证书，且不依赖镜像内系统 CA 路径。

## 构建

临时根 `/home/z/.cache/phprt-net-test`，离线复用下载缓存，编译 PHP 8.5.13 + 静态
`openssl` + 静态 `curl`（依赖 libcurl 8.24.0 / OpenSSL 3.5.10 / nghttp2 / libidn2 /
libunistring / zlib-ng）：

```bash
P=/home/z/.cache/phprt-v3-target/debug/phprt
$P --root /home/z/.cache/phprt-net-test \
  --resources /home/z/testphp/phprtv3 \
  --build-dir /home/z/.cache/phprt-net-test-build \
  --download-dir /home/z/testphp/downloads \
  install php@8.5.13 --disable-default-component all \
  --component 'openssl,curl' --sapi cli --offline --no-refresh --ui plain
$P --root /home/z/.cache/phprt-net-test --resources /home/z/testphp/phprtv3 \
  build php@8.5 --tag php:8.5.13-net
```

结果：

- `php -m` 含 `openssl`、`curl`
- `OpenSSL 3.5.10 1 Dec 2026`，`curl 8.24.0`（`OpenSSL/3.5.10`）
- `image.tar` 10,243,072 字节，清单 18 个文件
- 镜像里带：
  - `opt/php-8.5.13/etc/ssl/cert.pem`（223,752 字节）
  - `opt/php-8.5.13/etc/conf.d/00-ssl.ini`
  - `opt/php-8.5.13/lib/phprt/libcurl.so.4.8.0`
  - `opt/php-8.5.13/lib/phprt/libssl.so.3`
  - `opt/php-8.5.13/lib/phprt/libcrypto.so.3`
  - `libnghttp2` / `libidn2` / `libunistring` / `libz` 等传递依赖
- 镜像内不存在 `/etc/pki/tls/cert.pem`、`/etc/ssl/certs/ca-certificates.crt`，
  证书只来自 `SSL_CERT_FILE=/opt/php-8.5.13/etc/ssl/cert.pem` 与 ini 展开后的
  `openssl.cafile` / `curl.cainfo`

## 运行验证

```bash
podman load -i /home/z/.cache/phprt-net-test/.phprt/images/php-8.5.13-net/image.tar
podman run --rm --security-opt label=disable \
  -v "$PWD/tests/ci/history/20261223-1900-runtime-image-https/net-smoke.php:/net-smoke.php:ro" \
  php:8.5.13-net /net-smoke.php
```

默认 podman bridge 网络和 `--network host` 都通过（全部 `PASS`）：

- CA bundle 含 146 张证书，`openssl_x509_parse` 可解析（第一张 `ACCVRAIZ1`，
  `validTo=301231093737Z`）
- `openssl.cafile` 和 `curl.cainfo` 都解析为
  `/opt/php-8.5.13/etc/ssl/cert.pem`
- `curl` 扩展 + PHP stream wrapper 访问以下站点均返回 HTTP 200：
  - `https://example.com/`（curl certinfo 4 张证书）
  - `https://www.php.net/`（curl certinfo 5 张证书）
  - `https://curl.se/`（curl certinfo 3 张证书）
- `openssl` 扩展直接 `stream_socket_client('ssl://example.com:443', ...)` 握手成功，
  并读取对端证书：`CN=example.com`，`validTo=270222235308Z`，
  sha256 `56986996436e5efd8e9355479c92c97ac3a5c1d25699783239674cb44d0c5220`
- 负向对照：`CURLOPT_CAINFO=/dev/null` 时 curl 报错
  `errno=77 error adding trust anchors from file: /dev/null`；
  `ssl.cafile=/dev/null` 时 TLS 握手失败

脚本和 PHP 烟测在 `test.sh`、`net-smoke.php`。

## 共享模式 openssl.so / curl.so 追加验证（2026-12-23 19:45）

临时根 `/home/z/.cache/phprt-net-shared`，复用静态测试的依赖缓存
（`--opt-dir /home/z/.cache/phprt-net-test/.phprt/opt`）：

```bash
P=/home/z/.cache/phprt-v3-target/debug/phprt
$P --root /home/z/.cache/phprt-net-shared \
  --resources /home/z/testphp/phprtv3 \
  --build-dir /home/z/.cache/phprt-net-test-build \
  --download-dir /home/z/testphp/downloads \
  --opt-dir /home/z/.cache/phprt-net-test/.phprt/opt \
  install php@8.5.13 --disable-default-component all \
  --component 'openssl=mode:shared' --component 'curl=mode:shared' \
  --sapi cli --offline --no-refresh --ui plain
$P --root /home/z/.cache/phprt-net-shared --resources /home/z/testphp/phprtv3 \
  build php@8.5 --tag php:8.5.13-net-shared
```

产物：

- `image.tar` 10,276,352 字节，清单 22 个文件
- 树里生成 `lib/php/extensions/no-debug-non-zts-20250925/openssl.so`（244,912 字节）和
  `curl.so`（142,896 字节）
- 生成 `etc/conf.d/20-openssl.ini`（`extension=openssl.so`）和
  `etc/conf.d/20-curl.ini`（`extension=curl.so`）
- 镜像清单包含两个 `.so`（`needed_by` 指向对应 ini）、`libssl.so.3`、`libcrypto.so.3`、
  `libcurl.so.4.8.0` 及传递依赖；`extension_dir` 为
  `/opt/php-8.5.13/lib/php/extensions/no-debug-non-zts-20250925`
- `php_ini_scanned_files()` 列出 `00-image.ini`、`00-ssl.ini`、`20-curl.ini`、
  `20-openssl.ini`
- 在 `php:8.5.13-net-shared` 上跑同一份 `net-smoke.php`：22 项全部 `PASS`
  （openssl / curl 扩展加载、CA 文件、3 个 HTTPS 站点、openssl 直连握手、负向对照）

共享模式脚本：`test-shared.sh`。

## 说明

- 这次用 `--component 'openssl,curl'` 的默认挂载方式（bundled static）；两个扩展
  被编进 PHP 本体，运行时共享库落在树 `lib/phprt` 并由 `$ORIGIN` rpath 解析。
- 当前镜像没有系统 CA 目录；证书完全依赖安装树 `etc/ssl/cert.pem` 和
  `SSL_CERT_FILE` / ini 配置。以后如果镜像 base 带 `/etc/ssl/certs`，需要再确认
  默认路径与 bundled CA 的优先级。
- 没有测试：代理环境变量、客户端证书、过期/自签名站点（外部 badssl 在宿主环境不可达）。
