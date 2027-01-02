# ClamAV 手册

这篇写 ClamAV 1.5 官方预编译包的安装、`clamd`/`freshclam` 配置、`clamd` socket API
使用、systemd 模板、和 RustFS 直传 staging 的流式扫描联动。通用的下载、离线、代理、
全局安装和输出参数见 [USER.md](USER.md)。

## 1. 安装

```bash
phprt install clamav@1.5
```

当前只有 1.5 线，补丁 `1.5.5`；安装树是 `.phprt/clamav-1.5.5/`。ClamAV 源码
CMake 无条件要求 Rust/Cargo（`libclamav_rust`），因此使用官方 release 的 Linux
x86_64 `.deb`（`clamav-1.5.5.linux.x86_64.deb`，sha256
`fff17fb1f8917d1ea1308c9736dabe376077458aba000a5dadcce7193a8c538c`），只解包和复制
运行时文件，不构建源码：

```text
bin/clamdscan bin/clamscan bin/freshclam bin/clamconf
sbin/clamd
lib/private/libclamav.so.12* libclammspack.so.0* libfreshclam.so.4* libclamunrar*.so*
etc/clamd.conf.sample etc/freshclam.conf.sample etc/certs/clamav.crt
```

不安装 `.deb` 里的 386 MB `libclamav_rust.a`、文档、头文件、`clamsubmit`、`clambc`、
`clamonacc`。二进制依赖 `libc`/`libm`/`libdl`/`libpthread`/`librt`/`libutil`/
`libgcc_s`，库通过 `$ORIGIN/../lib/private` rpath 从安装树加载；`libclamunrar` 额外
需要宿主 `libstdc++.so.6`（RAR 支持，本次未实测 RAR 样本）。

phprt 的 extractor 已支持 `.deb`：解析 ar 归档，取 `data.tar.gz`（也支持
`data.tar.xz` / `.bz2`），不依赖宿主 `dpkg-deb` 或 `ar`。

```bash
.phprt/clamav-1.5.5/bin/clamscan --version     # ClamAV 1.5.5
ldd .phprt/clamav-1.5.5/sbin/clamd
```

官方二进制默认路径是 `/usr/local/etc/...`，安装树不在 `/usr/local`，所以：
- `clamd`/`clamdscan` 用 `--config-file=<渲染后的 clamd.conf>`；
- `freshclam` 用 `--config-file=<渲染后的 freshclam.conf>`；
- 单独 `clamscan` 用 `--cvdcertsdir <tree>/etc/certs --database <db_dir>`。

## 2. 配置与启动

产品 share 提供：

- [`clamd.conf.example`](../../packages/product/clamav/share/clamd.conf.example)：
  `DatabaseDirectory`、`CVDCertsDirectory`、日志/pid/socket/临时目录，
  `LocalSocket` + 回环 `TCPSocket`，`Foreground yes`，`StreamMaxLength 50M`，
  `EnableShutdownCommand no`、`EnableReloadCommand yes`（供 freshclam 通知重载）；
- [`freshclam.conf.example`](../../packages/product/clamav/share/freshclam.conf.example)：
  签名库/证书/更新日志、`DatabaseMirror`、`NotifyClamd`；
- `clamd.service.example`、`freshclam.service.example`、`freshclam.timer.example`：
  systemd --user 模板；
- [`clamd-scan.php`](../../packages/product/clamav/share/clamd-scan.php)：纯 PHP
  socket API 客户端；
- [`start-test.sh`](../../packages/product/clamav/share/start-test.sh)：临时 clamd、
  API/CLI 扫描测试。

把 `clamd.conf.example` 渲染到安装树外并 `chmod 600`，确保 `@DB_DIR@`、`@LOG_DIR@`、
`@RUN_DIR@`、`@TMP_DIR@` 存在可写，然后前台启动：

```bash
T=.phprt/clamav-1.5.5
RUN=/tmp/clamav-run
mkdir -p "$RUN"/{db,logs,run,tmp,home}
sed \
  -e "s|@DB_DIR@|$RUN/db|g" \
  -e "s|@TREE@|$PWD/$T|g" \
  -e "s|@TMP_DIR@|$RUN/tmp|g" \
  -e "s|@LOG_DIR@|$RUN/logs|g" \
  -e "s|@RUN_DIR@|$RUN/run|g" \
  -e "s|@LOCAL_SOCKET@|$RUN/run/clamd.sock|g" \
  -e "s|@TCP_PORT@|3310|g" \
  packages/product/clamav/share/clamd.conf.example > "$RUN/clamd.conf"
chmod 600 "$RUN/clamd.conf"
HOME="$RUN/home" "$T/sbin/clamd" --config-file="$RUN/clamd.conf"
```

生产签名库由 `freshclam` 更新（需要访问 `database.clamav.net` 或内网镜像）：

```bash
sed \
  -e "s|@DB_DIR@|$RUN/db|g" \
  -e "s|@TREE@|$PWD/$T|g" \
  -e "s|@LOG_DIR@|$RUN/logs|g" \
  -e "s|@CLAMD_CONF@|$RUN/clamd.conf|g" \
  packages/product/clamav/share/freshclam.conf.example > "$RUN/freshclam.conf"
"$T/bin/freshclam" --config-file="$RUN/freshclam.conf"
```

离线/测试环境可以直接把 `.ndb`/`.cvd` 放进 `DatabaseDirectory`；share 的测试脚本
使用本地生成的 EICAR `test.ndb`，不联网下载 CVD。

## 3. clamd API 使用

ClamAV 没有官方 HTTP REST API。主要方式：

| 方式 | 说明 |
| --- | --- |
| `clamd` socket API（Unix/TCP） | **推荐**；常驻进程、`zINSTREAM` 流式扫描，无需临时文件/路径共享 |
| `clamdscan --stream -` | CLI 走同一 `INSTREAM` 协议；适合 shell/cron/兜底，每文件启动进程 |
| `clamdscan FILE` / `zSCAN` | 路径需对 `clamd` 可见；RustFS 对象需先落临时文件 |
| `clamscan` | 独立进程，每次加载签名库；适合调试/离线，不用于高并发服务 |
| `libclamav` C API | 需要 C/C++ 或 FFI；PHP-FPM 每进程加载签名库，不适合，本产品不提供 PHP 扩展 |
| 第三方 HTTP 包装 | 非官方；跨主机场景应自建带鉴权/TLS 的内部服务，不能直接暴露 clamd |

协议以 `z` 开头、`\0` 结尾：`zPING\0` → `PONG\0`，`zVERSION\0` →
`ClamAV 1.5.5\0`；`zINSTREAM\0` 后发送 `4 字节大端长度 + 数据块`，最后发 4 字节 0；
回复 `stream: OK\0` 或 `stream: <签名> FOUND\0`，超限/错误为 `... ERROR\0` 或断开。
协议无认证无加密：TCP 只绑回环或使用 Unix socket（`LocalSocketMode 660`），不要
暴露公网；`StreamMaxLength` 与业务文件大小上限对齐；扫描错误必须按失败处理。

`clamd-scan.php` 用法：

```bash
S=packages/product/clamav/share/clamd-scan.php
php "$S" --socket /tmp/clamav-run/run/clamd.sock --ping    # PONG
php "$S" --host 127.0.0.1 --port 3310 --version            # ClamAV 1.5.5
php "$S" --socket /tmp/clamav-run/run/clamd.sock clean.txt # CLEAN，退出 0
php "$S" --socket /tmp/clamav-run/run/clamd.sock eicar.txt # FOUND ...，退出 1
cat eicar.txt | php "$S" --host 127.0.0.1 --port 3310 -    # stdin
```

退出码：0 干净、1 发现恶意、2 连接/协议/超时/扫描错误。环境变量
`CLAMD_SOCKET`（优先于 TCP）、`CLAMD_HOST`、`CLAMD_PORT`、`CLAMD_TIMEOUT` 可替代
命令行连接选项。PHP worker 也可以 `require_once` 该文件，调用 `clamd_connect()`、
`clamd_command()`、`clamd_scan_reader()`、`clamd_scan_path()`、`clamd_scan_stream()`。

### 与 RustFS 联动

在 RustFS `upload-flow.php complete`（元数据校验）之后、`commit`（转正）之前，worker
用 presigned GET 流式读取 staging 对象，直接通过 stdin 交给 `clamd-scan.php`：

```bash
URL=$(S3_ENDPOINT=http://127.0.0.1:9000 S3_ACCESS_KEY=... S3_SECRET_KEY=... \
  php packages/product/rustfs/share/s3-presign.php GET my-bucket "$STAGING_KEY" 60)
set -o pipefail
curl -fsS "$URL" | php packages/product/clamav/share/clamd-scan.php \
  --socket /path/to/clamd.sock -
```

- 退出 0 + `CLEAN`：继续 `upload-flow.php commit`；
- 退出 1 + `FOUND <sig>`：调用 `upload-flow.php cancel` 删除 staging，绝不转正；
- 退出 2 或 curl 失败：扫描失败按不可信处理，不能放行。

生产 worker 可在 PHP 内用 curl 回调把响应块写入同样的 `INSTREAM` 协议，避免 shell
进程和临时文件，并限制并发、超时和最大对象大小。ClamAV 只做恶意特征扫描，不替代
格式白名单、图片重编码、PDF/Office 净化、沙箱和 RCE 防护。

## 4. systemd --user 模板

渲染 `clamd.conf.example`/`freshclam.conf.example` 到安装树外，再渲染
`clamd.service.example`、`freshclam.service.example`、`freshclam.timer.example` 到
`~/.config/systemd/user/`（替换 `@TREE@`、`@CLAMD_CONF@`、`@FRESHCLAM_CONF@`）：

```bash
systemctl --user daemon-reload
systemctl --user enable --now clamd.service
systemctl --user enable --now freshclam.timer
```

本次只做 `systemd-analyze verify`，未实际在宿主机启用 systemd 单元。

## 5. 测试

```bash
PHP_BIN=/usr/bin/php bash packages/product/clamav/share/start-test.sh
```

脚本在树外临时目录、Unix socket 和 `127.0.0.1:19460` 启动临时 `clamd`，使用本地
EICAR `.ndb`，覆盖 `clamd-scan.php` 的 Unix/TCP、ping/version、文件/stdin、
CLEAN/FOUND、错误退出码，`clamdscan --stream -`、`clamscan`、`clamdscan --version`
和 `freshclam --config-file --version`，并比较安装树清单。实测输出：

```text
CLAMD_API_PING_OK
CLAMD_API_CLEAN_OK
CLAMD_API_FOUND_OK
CLAMD_CLI_OK
port=19460 socket=/tmp/opencode/clamav-share-test/run/clamd.sock
CLAMAV_SHARE_TEST_OK
```

## 6. 版本、注意事项与未覆盖项

`source.toml` 记录官方 `.deb` 地址和 sha256；`[upstream]` 使用 GitHub Releases
Atom feed 提取 `clamav-1.5.x` tag 并拼 `.linux.x86_64.deb` 地址，不使用
`api.github.com`。网络受限时可设置 `HTTPS_PROXY`（如
`http://127.0.0.1:10808`）走代理。

- 未测试 `freshclam` 在线更新官方 CVD 或 `NotifyClamd` 重载；测试只用本地 `.ndb`。
- 未测试 RAR 样本、`clamdtop`、`clamonacc` on-access、milter、`clamsubmit`；
  `libclamunrar` 需要宿主 `libstdc++.so.6`。
- 只验证回环 TCP 和本地 Unix socket、无 TLS/无认证；不要将 `TCPSocket` 暴露公网。
- 未做性能/并发压测和长期运行验证；`MaxThreads`、`StreamMaxLength`、超时和签名库
  内存需按实际负载调整。
- ClamAV 是恶意特征扫描，不替代格式、宏/脚本、压缩炸弹、图片重编码或沙箱防护。
