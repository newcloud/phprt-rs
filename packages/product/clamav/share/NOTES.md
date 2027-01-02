# ClamAV 服务端与 clamd API 使用说明

这里放 ClamAV 1.5 安装后的使用参考、配置/systemd 模板和纯 PHP `clamd` API 客户端，
不修改安装树。产品使用官方 Linux x86_64 `.deb` 的运行时文件，不从源码构建。

## 安装与运行前提

```bash
phprt install clamav@1.5
```

安装树默认是 `.phprt/clamav-1.5.5/`，由官方 release 的
`clamav-1.5.5.linux.x86_64.deb` 安装（sha256
`fff17fb1f8917d1ea1308c9736dabe376077458aba000a5dadcce7193a8c538c`）：

```text
bin/clamdscan bin/clamscan bin/freshclam bin/clamconf
sbin/clamd
lib/private/libclamav.so.12* libclammspack.so.0* libfreshclam.so.4* libclamunrar*.so*
etc/clamd.conf.sample etc/freshclam.conf.sample etc/certs/clamav.crt
```

- 只安装运行所需文件；`.deb` 里的 386 MB `libclamav_rust.a`、HTML 文档、头文件、
  `clamsubmit` / `clambc` / `clamonacc` / `sigtool` / `clamdtop` 不进入安装树。
- ClamAV 1.5 源码 CMake 无条件要求 Rust/Cargo（`libclamav_rust`），所以不源码构建；
  phprt 的 `.deb` 解包器只解析 ar 并解出 `data.tar.gz`（也支持 `data.tar.xz` /
  `.bz2`），不依赖宿主 `dpkg-deb` / `ar`。
- 预编译二进制动态依赖 `libc`/`libm`/`libdl`/`libpthread`/`librt`/`libutil`/
  `libgcc_s`，共享库由安装树 `lib/private` 提供，rpath 为 `$ORIGIN/../lib/private`；
  `libclamunrar` 额外需要宿主 `libstdc++.so.6`（RAR 支持，本次未实测 RAR 样本）。
- 官方二进制默认编译路径是 `/usr/local/etc/...`；安装树不在 `/usr/local`，所以：
  - `clamd` / `clamdscan` 用 `--config-file=<渲染后的 clamd.conf>`，并在配置里显式写
    `DatabaseDirectory`、`CVDCertsDirectory`、日志/pid/socket/临时目录；
  - `freshclam` 用 `--config-file=<渲染后的 freshclam.conf>`；
  - 单独 `clamscan` 用 `--cvdcertsdir <tree>/etc/certs --database <db_dir>`（否则会按
    编译默认找 `/usr/local/etc/certs` 报错）。

确认版本和运行库：

```bash
.phprt/clamav-1.5.5/bin/clamscan --version     # ClamAV 1.5.5
ldd .phprt/clamav-1.5.5/sbin/clamd
ldd .phprt/clamav-1.5.5/bin/clamscan
```

`freshclam --version` 和 `clamdscan --version` 会读取配置，直接运行会报告默认
`/usr/local/etc/freshclam.conf` / `clamd.conf` 不存在；用下面的模板渲染并传
`--config-file` 后再调用。

## 文件

```text
share/
├── NOTES.md                    本文件
├── clamd.conf.example          clamd 配置模板（Unix socket + 回环 TCP、目录/权限/限制）
├── freshclam.conf.example      freshclam 配置模板（签名库/证书/日志/通知 clamd）
├── clamd.service.example       clamd systemd --user 服务模板
├── freshclam.service.example   freshclam 一次性更新服务模板
├── freshclam.timer.example     freshclam 定时器模板
├── clamd-scan.php              纯 PHP clamd socket API 客户端 + CLI
└── start-test.sh              临时 clamd、API/CLI 扫描测试和清理
```

## 配置和启动

渲染 `clamd.conf.example` 到安装树外（建议 `chmod 600`），先保证
`@DB_DIR@`、`@LOG_DIR@`、`@RUN_DIR@`、`@TMP_DIR@` 存在且可写：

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

模板默认同时开启 `LocalSocket` 和回环 `TCPSocket`；不需要 TCP 时注释 `TCPSocket`
`TCPAddr` 两行。CLI 的 `--socket PATH` / `--host HOST --port PORT` 分别连接两种地址，
也可以用环境变量 `CLAMD_SOCKET`（优先于 TCP）、`CLAMD_HOST`、`CLAMD_PORT`、
`CLAMD_TIMEOUT`。

签名库：生产用 `freshclam.conf.example` + `freshclam.service.example` +
`freshclam.timer.example` 定期更新，`freshclam` 更新后按 `NotifyClamd` 通知 `clamd`
重载；离线/测试环境可以把 `.ndb`/`.cvd` 放进 `DatabaseDirectory`。本次测试用本地
`test.ndb` 中的 EICAR 签名，不下载官方 CVD。

`clamd.conf.example` 设置 `EnableShutdownCommand no`，避免通过无认证的 socket 协议
关闭 daemon；systemd 用信号停止服务。保留 `EnableReloadCommand yes` 供 freshclam
更新后通知 clamd 重载。`clamd` 协议没有认证和加密，`TCPSocket` 只能绑定回环或受控
内网，优先 Unix socket 并限制 `LocalSocketMode 660`；`StreamMaxLength` 要与业务上传
上限对齐。

## clamd API 方式

ClamAV 没有官方 HTTP REST API。可用方式对比：

| 方式 | 接口 | 说明 |
| --- | --- | --- |
| `clamd` socket API | Unix `LocalSocket` / TCP `TCPSocket` | **推荐**。常驻进程、签名库热加载；`zINSTREAM` 流式扫描不需要临时文件/路径共享 |
| `clamdscan --stream -` | CLI | 内部走同样的 `INSTREAM`；适合 shell/cron 或兜底，每文件启动进程 |
| `clamdscan FILE` / `zSCAN` | 路径 | 文件必须与 `clamd` 同文件系统可见；RustFS 对象要先落临时文件，不优先 |
| `clamscan` | 独立进程 | 每次加载签名库，适合调试/离线扫描，不用于高并发服务 |
| `libclamav` C API | 进程内链接 | 需要 C/C++ 或 FFI；PHP-FPM 每进程重复加载签名库，本次不接入 |
| 第三方 HTTP 包装 | HTTP→clamd | 非官方 API；如必须跨主机，自己加认证/TLS 的内部服务，不要把 clamd 端口暴露公网 |

协议要点（`z` 前缀命令以 `\0` 结尾，响应也以 `\0` 结尾）：

- `zPING\0` → `PONG\0`；`zVERSION\0` → `ClamAV 1.5.5\0`；
- `zINSTREAM\0` → 依次发送 `4 字节大端长度 + 数据块`，最后发送 4 字节 0；
  干净返回 `stream: OK\0`，命中返回 `stream: <签名> FOUND\0`，错误/超限返回
  `... ERROR\0` 或断开连接；
- 无认证/无 TLS；`StreamMaxLength` 超限必须按失败处理，绝不能当干净。

`clamd-scan.php` 是纯 PHP（`stream_socket_client`，不需要扩展/Composer）客户端：

```bash
S=packages/product/clamav/share/clamd-scan.php
php "$S" --socket /tmp/clamav-run/run/clamd.sock --ping       # PONG
php "$S" --host 127.0.0.1 --port 3310 --version               # ClamAV 1.5.5
php "$S" --socket /tmp/clamav-run/run/clamd.sock clean.txt    # CLEAN，退出 0
php "$S" --socket /tmp/clamav-run/run/clamd.sock eicar.txt    # FOUND ...，退出 1
cat eicar.txt | php "$S" --host 127.0.0.1 --port 3310 -       # stdin 同样支持
```

退出码：`0` 干净、`1` 发现恶意、`2` 连接/超时/协议/扫描错误；调用方不能把非 0
当作可通过。PHP worker 可以 `require_once` 该文件
使用 `clamd_connect()`、`clamd_command()`、`clamd_scan_reader()`、`clamd_scan_path()`、
`clamd_scan_stream()`。

### 与 RustFS 直传流程联动

RustFS 直传把文件放进 staging；在 `complete`（元数据校验）之后、`commit`（转正）之前
用 worker 把 staging 对象流直接送给 `clamd`（不需要下载成临时文件）：

```bash
# 先用 s3-presign.php 生成 staging 对象的短时 presigned GET URL
URL=$(S3_ENDPOINT=http://127.0.0.1:9000 S3_ACCESS_KEY=... S3_SECRET_KEY=... \
  php packages/product/rustfs/share/s3-presign.php GET my-bucket "$STAGING_KEY" 60)

set -o pipefail
curl -fsS "$URL" | php packages/product/clamav/share/clamd-scan.php \
  --socket /path/to/clamd.sock -
```

- 退出 0 + `CLEAN`：继续 `upload-flow.php commit`；
- 退出 1 + `FOUND <sig>`：调用 `upload-flow.php cancel` 删除 staging（或 worker 标记
  `rejected`），绝不转正；
- 退出 2/curl 失败：扫描失败按不可信处理，保留隔离或删除，不能放行。

生产 worker 建议在 PHP 内用 curl 流式回调把响应块写入同样的 `INSTREAM` 协议（避免
shell 进程和临时文件），并限制并发/超时/最大文件；ClamAV 只做特征扫描，格式白名单、
图片重编码、PDF/Office 净化、沙箱和 RCE 防护仍需另行实现。

## systemd --user 模板

把 `clamd.conf.example` / `freshclam.conf.example` 渲染到安装树外，再渲染
`clamd.service.example`、`freshclam.service.example`、`freshclam.timer.example` 到
`~/.config/systemd/user/`（替换 `@TREE@`、`@CLAMD_CONF@`、`@FRESHCLAM_CONF@`）：

```bash
systemctl --user daemon-reload
systemctl --user enable --now clamd.service
systemctl --user enable --now freshclam.timer
```

本次只验证了 `systemd-analyze verify`，没有实际在宿主机启用 systemd 单元。

## 启动测试

```bash
PHP_BIN=/usr/bin/php bash start-test.sh
```

脚本使用安装树外临时目录、临时 Unix socket 和 `127.0.0.1:19460`，生成临时 EICAR
`.ndb` 签名库，启动 `clamd` 后验证：

- `clamd-scan.php` 的 Unix socket / TCP `PING` 和 `VERSION`；
- clean 文件、stdin 扫描返回 `CLEAN` 且退出 0；
- EICAR 文件、stdin 扫描返回 `FOUND Eicar-Test-Signature.UNOFFICIAL` 且退出 1；
- 不存在的 socket 退出 2；
- `clamdscan --stream -`、`clamscan`（带 `--cvdcertsdir`/`--database`）、
  `clamdscan --version`、`freshclam --config-file --version`；
- 停止后端口/socket 释放、临时目录删除、安装树清单前后一致。

实测输出（2027-01-02，Fedora 43，PHP 8.4.28）：

```text
CLAMD_API_PING_OK
CLAMD_API_CLEAN_OK
CLAMD_API_FOUND_OK
CLAMD_CLI_OK
port=19460 socket=/tmp/opencode/clamav-share-test/run/clamd.sock
CLAMAV_SHARE_TEST_OK
```

RustFS + ClamAV 联动测试先把清理后的直传 staging 对象经 presigned GET 通过管道送入
`clamd-scan.php`（clean→`CLEAN`→commit），再把 EICAR 直传对象扫描为
`FOUND Eicar-Test-Signature.UNOFFICIAL` 后调用 `upload-flow.php cancel` 删除 staging；
输出 `RUSTFS_CLAMAV_CLEAN_OK`、`RUSTFS_CLAMAV_FOUND_OK`、`RUSTFS_CLAMAV_SCAN_OK`，
两个安装树清单启动前后一致，进程/端口/临时目录已清理。

## 未覆盖与注意事项

- 未测试 `freshclam` 联网下载/更新官方 CVD 或 `NotifyClamd` 重载；测试只用本地
  `.ndb` EICAR 签名。
- 未测试 RAR 样本扫描（`libclamunrar` 依赖宿主 `libstdc++`）；`clamdtop`、
  `clamonacc` on-access、milter、`clamsubmit`、`sigtool` 等工具未安装。
- 仅验证回环 TCP 和本地 Unix socket、无 TLS/无认证；生产不得把 `TCPSocket` 暴露到
  不可信网络。
- 未做性能/并发压测、内存占用统计和长期运行验证；`MaxThreads`、`StreamMaxLength`、
  超时和签名库内存需按实际负载调整。
- ClamAV 是恶意特征扫描，不替代格式白名单、图片重编码、PDF/Office 安全净化或沙箱。
