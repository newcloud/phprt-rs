# 2026-12-23 19:30 Debian 13 OCI 构建 PHP 最小镜像 + HTTPS 验证

验证在 Debian 13 OCI 构建环境中编译 PHP 8.5.13（静态 `openssl` + `curl`），
默认 runtime base 使用同一个 Debian 13 构建镜像 digest 裁 glibc，再用 podman 跑 HTTPS。

## OCI 构建

- 构建镜像：`docker.m.daocloud.io/library/debian:13`
  digest `sha256:bfc36aecdece0387418759dba474aa856c026ca8087da3606b41b90ab0509c99`
- 实例：`debian13-php-net`
- 根/内部目录：
  - `--root /home/z/testphp/phprtv3`
  - `--internal-dir /home/z/.cache/phprt-debian13-net/.phprt`
  - `--download-dir /home/z/testphp/downloads`
  - `--build-dir /home/z/.cache/phprt-debian13-net/build`
- 组件：`--disable-default-component all --component 'openssl,curl' --sapi cli`

首次构建成功，但出现：

```text
注意: 没找到系统 CA，HTTPS 校验会失败
```

原因：Debian 13 基础镜像没有 `ca-certificates`，PHP profile 的 `copy_ca_bundle`
候选路径都不存在，安装树 `etc/ssl/cert.pem` 没有生成。

在实例里补装证书包：

```bash
$P __container-exec --instance phprt-debian13-php-net --workdir / -- \
  /bin/sh -c 'apt-get update && apt-get install -y ca-certificates'
```

然后同一条 `install` 加 `--reinstall --offline` 重跑（旧树改名备份，PHP 重编，
依赖库复用），post_install 成功复制 Debian 的 `/etc/ssl/certs/ca-certificates.crt`：

```text
/home/z/.cache/phprt-debian13-net/.phprt/php-8.5.13/etc/ssl/cert.pem
222073 字节，148 张证书
```

state 的构建环境：

```json
{
  "mode": "oci",
  "image": "sha256:bfc36aecdece0387418759dba474aa856c026ca8087da3606b41b90ab0509c99",
  "image_ref": "docker.m.daocloud.io/library/debian:13",
  "runtime": "youki",
  "instance": "debian13-php-net"
}
```

## 生成最小镜像

```bash
$P --root /home/z/.cache/phprt-debian13-net --resources /home/z/testphp/phprtv3 \
  build php@8.5 --tag php:8.5.13-debian13-net
```

结果：

- `image.tar` 9,878,016 字节，清单 18 个文件
- `manifest.json` 的 `base` 是 Debian 13 digest（不是宿主）
- base 层包含 Debian 文件：
  - `usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2`
  - `usr/lib/x86_64-linux-gnu/libc.so.6`
  - `usr/lib/x86_64-linux-gnu/libm.so.6`
  - `usr/lib/x86_64-linux-gnu/libgcc_s.so.1`
  - 对应 `lib64` / `lib` 符号链接
- tree 层包含 PHP、`lib/phprt` 里的 libcurl / libssl / libcrypto 等依赖、`etc/ssl/cert.pem`
- podman 内动态加载器版本确认：
  ```text
  ld.so (Debian GLIBC 2.41-12+deb13u4) stable release version 2.41.
  ```

## podman HTTPS 验证

```bash
podman load -i /home/z/.cache/phprt-debian13-net/.phprt/images/php-8.5.13-debian13-net/image.tar
podman run --rm --security-opt label=disable \
  -v "$PWD/tests/ci/history/20261223-1900-runtime-image-https/net-smoke.php:/net-smoke.php:ro" \
  php:8.5.13-debian13-net /net-smoke.php
```

结果：22 项全部 `PASS`，`RESULT: ALL PASS`：

- `openssl` / `curl` 扩展已加载（`OpenSSL 3.5.10`、`curl 8.24.0`）
- `SSL_CERT_FILE`、`openssl.cafile`、`curl.cainfo` 都指向
  `/opt/php-8.5.13/etc/ssl/cert.pem`
- 证书包 222,073 字节、148 张证书，`openssl_x509_parse` 正常
- 镜像没有 `/etc/pki/tls/cert.pem`、`/etc/ssl/certs/ca-certificates.crt` 等系统 CA 路径
- `https://example.com/`、`https://www.php.net/`、`https://curl.se/` 的
  curl 和 PHP stream 请求都返回 HTTP 200，`CURLINFO_CERTINFO` 正常
- `openssl` 扩展直连 `example.com:443` 握手并解析对端证书成功
- `/dev/null` 作为 CA 的负向测试按预期失败

## 结论

Debian 13 OCI 构建的 PHP 最小镜像正常工作，且默认 runtime base 确实取自
`state.build.image` 的 Debian 13 镜像（内含 Debian glibc 2.41），不是宿主 Fedora。

注意点：Debian 13 基础镜像默认没有 `ca-certificates`，首次 `install` 只会警告、
不会生成 `etc/ssl/cert.pem`；需要在构建实例里安装 `ca-certificates` 后重跑
`install --reinstall`（或让 recipe/镜像构建流程自动处理 CA）。
