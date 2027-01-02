# 2027-01-02 12:27 ClamAV 1.5 产品、clamd API 客户端与 RustFS 流式扫描联动

新增 ClamAV 1.5 服务端产品 `clamav@1.5`（补丁 1.5.5），使用官方 Linux x86_64
`.deb` 的运行时文件；给 phprt extractor 增加 `.deb` 解包支持；补齐 ClamAV share 配置、
systemd 模板、纯 PHP `clamd` socket API 客户端和 RustFS staging 流式扫描联动测试。

## 新增/修改

- `crates/extract/src/archive.rs`、`crates/extract/src/tests.rs`：纯 Rust `.deb` 解包，
  解析 ar 后只解 `data.tar.gz` / `.xz` / `.bz2`，复用 tar 安全解包；新增 deb 测试。
- `src/layout.rs`、`docs/manual/USER.md`：源码目录名和解压格式文档加入 `.deb`。
- `packages/product/clamav/`：`package.toml`、`source.toml`、`clamav.star`、
  `_profile.star`、`share/`：
  - `NOTES.md`、`clamd.conf.example`、`freshclam.conf.example`、
    `clamd.service.example`、`freshclam.service.example`、`freshclam.timer.example`；
  - `clamd-scan.php`：纯 PHP stream socket 的 `PING` / `VERSION` / `INSTREAM` 客户端，
    支持 Unix socket、回环 TCP、文件、stdin，退出码 0/1/2；
  - `start-test.sh`：临时 `clamd` + 本地 EICAR `.ndb`，覆盖 API/CLI、清理、树清单。
- `bundles/product/clamav/clamav@1.5.toml`。
- `docs/manual/CLAMAV.md`，更新 `docs/manual/README.md`、`docs/README.md`、
  `docs/manual/RUSTFS.md`、`packages/product/rustfs/share/NOTES.md`。
- 方案归档 `docs/history/completed/CLAMAV-PRODUCT.md`。
- 本测试记录 `tests/ci/history/20270102-1227-clamav-product/`，其中
  `rustfs-clamav-test.sh` 为 RustFS + ClamAV 直传对象流式扫描联动测试。

## 关键决策：ClamAV API 方式

- ClamAV 没有官方 HTTP REST API；推荐使用 `clamd` socket API 的 `zINSTREAM`：
  4 字节大端块长 + 数据 + 0 结束，返回 `stream: OK` 或 `stream: <签名> FOUND`。
- 优先 Unix `LocalSocket`，必要时回环 `TCPSocket`；协议无认证/无加密，不能暴露公网；
  `EnableShutdownCommand no`，保留 `RELOAD` 供 freshclam 通知。
- 不接入 `libclamav` C API/PHP 扩展：PHP-FPM 每进程重复加载签名库；`clamdscan --stream`
  和 `clamscan` 作为 CLI/调试/兜底；第三方 HTTP 网关非官方，不是产品默认路径。
- RustFS 直传 staging 对象经 presigned GET 流式交给 `clamd-scan.php`，无需临时文件；
  `CLEAN` 才 `commit`，`FOUND` 调用 `cancel` 删除 staging，扫描错误按不可信处理。

## 上游事实

- 官方 release `clamav-1.5.5.linux.x86_64.deb` 大小 107,577,342 字节，sha256
  `fff17fb1f8917d1ea1308c9736dabe376077458aba000a5dadcce7193a8c538c`。
- 源码 `CMakeLists.txt:138` 无条件 `find_package(Rust REQUIRED)`，`Cargo.toml` 包含
  `libclamav_rust`；因此不源码构建。
- `.deb` 运行库自包含 `libclamav.so.12`、`libclammspack.so.0`、`libfreshclam.so.4`，
  仅依赖 glibc 系/libgcc；`libclamunrar` 额外依赖宿主 `libstdc++.so.6`。
- 官方编译默认路径 `/usr/local/etc/certs`、`/usr/local/etc/*.conf`；share 模板/
  命令显式传 `CVDCertsDirectory`、`--cvdcertsdir`、`--database`、`--config-file`。

## 验证结果

- `phprt plan clamav@1.5` 无 Rust/Cargo/CMake；`phprt install clamav@1.5 --offline`
  成功，安装树 `.phprt/clamav-1.5.5/` 约 41 MB；`clamscan --version` 输出
  `ClamAV 1.5.5`；`ldd sbin/clamd` 的 `libclamav.so.12`/`libclammspack.so.0` 解析到
  安装树 `lib/private/`。
- `HTTPS_PROXY=http://127.0.0.1:10808 phprt catalog update --dry-run clamav` 显示
  `1.5 无更新 1.5.5`。
- ClamAV share `start-test.sh` 输出：

```text
CLAMD_API_PING_OK
CLAMD_API_CLEAN_OK
CLAMD_API_FOUND_OK
CLAMD_CLI_OK
port=19460 socket=/tmp/opencode/clamav-share-test/run/clamd.sock
CLAMAV_SHARE_TEST_OK
```

- RustFS + ClamAV 联动测试输出：

```text
RUSTFS_CLAMAV_CLEAN_OK
RUSTFS_CLAMAV_FOUND_OK
RUSTFS_CLAMAV_SCAN_OK
```

- 渲染后的 `clamd.service.example` / `freshclam.service.example` /
  `freshclam.timer.example` 通过 `systemd-analyze verify`。
- `cargo test -p phprt-extract` 18 个测试通过；`python3 scripts/check-bundles.py` 通过。
- 互动测试结束进程/端口/socket/临时目录清理，两个产品安装树清单前后一致。

## 未覆盖项

- 未测试 `freshclam` 联网下载/更新官方 CVD、`NotifyClamd` 重载、RAR 样本扫描
  （`libclamunrar` 需宿主 `libstdc++`）、`clamdtop`、`clamonacc`、milter、性能和
  并发压测；测试只用本地 EICAR `.ndb` 签名和回环/Unix socket。
- 产品 share 只做恶意特征扫描示例，不替代格式白名单、图片重编码、PDF/Office 安全
  净化、沙箱和 RCE 防护。
