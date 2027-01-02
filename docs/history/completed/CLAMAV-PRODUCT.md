# ClamAV 产品（clamav）与 API 使用方案

状态：已完成（2027-01-02）。现行行为见 [manual/CLAMAV.md](../../manual/CLAMAV.md) 与
[`packages/product/clamav/share/NOTES.md`](../../../packages/product/clamav/share/NOTES.md)；
实测记录见 `tests/ci/history/20270102-1227-clamav-product/`。

本文件记录给 phprtv3 增加 ClamAV 1.5 服务端产品 `clamav@1.5`（补丁 `1.5.5`）、
官方 Linux x86_64 `.deb` 运行时文件解包与安装、`share/` 配置和纯 PHP `clamd` API
客户端，以及与 RustFS 直传 staging 流式扫描联动的方案和落地结果。

## 1. 背景与目标

RustFS 直传 share 目前只做上传状态机、归属、大小和 Content-Type 元数据校验，不做
恶意文件检测。ClamAV 是常用的自建病毒扫描引擎；本方案要解决：

- 在 phprt 中可靠安装 ClamAV 1.5.5（含 `clamd`、`clamdscan`、`clamscan`、
  `freshclam`、`clamconf` 和运行库），运行期目录全部在安装树外；
- 对比并明确 ClamAV 的 API/调用方式，选择适合 PHP worker 和 RustFS 对象流的方式；
- 提供可直接复用的 socket 流式扫描客户端和配置/systemd 模板；
- 用离线 EICAR 签名库 + 临时 `clamd` 实例做 API 测试，并和 RustFS 直传 staging
  对象做端到端扫描联动测试。

## 2. 上游事实与路线选择（2027-01-02 核查）

- 最新稳定版本：`1.5.5`（另有 1.4.7 LTS 线路；本次只接入 1.5 线）。
- 官方 release 资产：
  - `clamav-1.5.5.linux.x86_64.deb`：107,577,342 字节，sha256
    `fff17fb1f8917d1ea1308c9736dabe376077458aba000a5dadcce7193a8c538c`；
  - 同时有 `.rpm`、源码 tarball（61 MB）等。
- **不源码构建**：源码 `CMakeLists.txt:138` 无条件 `find_package(Rust REQUIRED)`，
  `Cargo.toml` 包含 `libclamav_rust` Rust 静态库及 git 依赖；phprt 目前没有 Rust
  构建工具/离线 crate vendor 体系，不适合为 ClamAV 引入整套 Rust 构建链。
- **选择官方 `.deb`**：`data.tar.gz` 中包含 `/usr/local/{bin,sbin,lib,etc,...}`，
  运行文件自包含：二进制和 `libclamav.so.12` 只动态依赖 `libc`/`libm`/`libdl`/
  `libpthread`/`librt`/`libutil`/`libgcc_s`；`libclamunrar` 额外需要宿主
  `libstdc++.so.6`。安装时只复制运行时文件和证书/示例，不安装 386 MB
  `libclamav_rust.a`、9 MB HTML 文档、头文件、`clamsubmit`/`clambc`/`clamonacc` 等
  非必需工具。
- 官方预编译默认路径是 `/usr/local/etc/...` 和 `/usr/local/lib64`，安装树不在
  `/usr/local`；产品 share 的配置模板必须显式设置 `DatabaseDirectory`、
  `CVDCertsDirectory`、日志/pid/临时目录和 socket；`clamscan` 需要
  `--cvdcertsdir`（或 config 对应配置），`freshclam` 需要 `--config-file`。
- `.deb` 是 `ar` 归档，成员为 `debian-binary`、`control.tar.gz`、`data.tar.gz`。
  phprt 现有 extractor 只支持 tar/zip；需要给 `crates/extract` 增加纯 Rust 的
  `.deb` 解包：解析 ar 头，找到 `data.tar.gz`（兼容 `data.tar.xz`/`.bz2`），复用现有
  `untar`，不走外部 `dpkg-deb`/`ar`。`usr/` 顶层目录会被现有 flatten 提平成
  `local/...`，recipe 从 `local/...` 复制。

## 3. ClamAV API 方式思考

ClamAV **没有官方 HTTP REST API**。可用方式对比：

| 方式 | 协议/入口 | 适用场景 | 结论 |
| --- | --- | --- | --- |
| `clamd` socket API | Unix `LocalSocket` 或 TCP `TCPSocket`；`zINSTREAM\0` + 4 字节大端块 + 0 结束，回复 `stream: OK\0` / `... FOUND\0` | PHP worker 扫描 RustFS/S3 流、文件；常驻进程，热加载签名 | **推荐主方式**：本地 Unix socket 优先；容器/跨进程共享用回环 TCP |
| `clamdscan --stream -` | CLI 客户端，内部同样走 `INSTREAM` | shell/cron/一次性任务；不想写 socket 协议 | 推荐作为运维/兜底方式；每个文件 spawn 进程 |
| `clamdscan FILE` / `zSCAN` | 路径必须在 `clamd` 可见的文件系统 | 同机且共享目录 | 可用于本地文件；RustFS 对象需要先落临时文件，跨容器共享路径麻烦，不优先 |
| `clamscan` | 独立进程加载签名库 | 无 daemon 的一次性扫描、调试 | 每次启动加载慢、内存大，不用于高并发服务 |
| `libclamav` C API | 进程内链接 `libclamav` | C/C++ 守护进程 | 不适合 PHP-FPM 多进程：每进程加载签名库、同步阻塞、需要 FFI/扩展；本次不引入 |
| 第三方 HTTP 包装（clamav-rest 等） | HTTP 转发到 clamd | 多语言/跨主机调用 | 不是 ClamAV 官方 API；如需要网络服务，应自建带鉴权的内部服务，不直接把 clamd 端口暴露公网 |

安全约束：

- `clamd` 协议无认证、无加密，`TCPSocket` 只绑定 `127.0.0.1`/内网，推荐只开
  Unix socket 且 `LocalSocketMode 660`；`EnableShutdownCommand no`，不要暴露公网。
- `StreamMaxLength` 要与业务文件大小上限对齐；超限时返回 `ERROR`/断开连接，客户端
  必须把扫描错误视为失败，不能当 `OK`。
- `INSTREAM` 不依赖临时文件/路径共享，适合 worker 从 RustFS `GetObject` 流式读取后
  直接写入 `clamd`；不需要把恶意样本落到 worker 磁盘。
- `freshclam` 负责更新签名库（需要网络/镜像）；生产用 timer/服务定期更新并通知
  `clamd` 重载。测试不依赖公网下载完整 CVD，使用本地 `.ndb` 签名（EICAR）验证
  引擎和协议。

## 4. 产品形态

```text
packages/product/clamav/
├── package.toml       # kind=product, name=clamav, series=1.5
├── source.toml        # 1.5.5 官方 .deb URL/sha256 + GitHub Releases Atom 更新规则
├── clamav.star        # 从 local/ 复制最小运行时到 bin/sbin/lib/private/etc
├── _profile.star      # tools=["sh"], runtime rpath, verify clamscan --version
└── share/
    ├── NOTES.md
    ├── clamd.conf.example
    ├── freshclam.conf.example
    ├── clamd.service.example
    ├── freshclam.service.example
    ├── freshclam.timer.example
    ├── clamd-scan.php
    └── start-test.sh
bundles/product/clamav/
└── clamav@1.5.toml
```

安装布局：

```text
bin/clamdscan bin/clamscan bin/freshclam bin/clamconf
sbin/clamd
lib/private/libclamav.so.12* libclammspack.so.0* libfreshclam.so.4*
lib/private/libclamunrar*.so*（RAR 支持，需宿主 libstdc++）
etc/clamd.conf.sample etc/freshclam.conf.sample etc/certs/clamav.crt
```

- `_profile.star` 用 `runtime(rpath=...)` 给 `bin/*` / `sbin/*` 写
  `$ORIGIN/../lib/private`，给 `lib/private/*.so*` 写 `$ORIGIN`；不声明 C/Rust/CMake。
- `verify` 运行 `{tree}/bin/clamscan --version` 检查版本 `ClamAV 1.5.5`。

## 5. API 客户端与 RustFS 联动

- `clamd-scan.php`：纯 PHP（stream socket，不依赖扩展/Composer）客户端：
  - 连接：`--socket PATH`（Unix）或 `--host/--port`（TCP），或环境变量
    `CLAMD_SOCKET` / `CLAMD_HOST` / `CLAMD_PORT`；
  - 命令：`--ping`、`--version`、扫描本地文件 `FILE` 或 stdin `-`；
  - `INSTREAM` 按固定块大小发送 `4 字节大端长度 + 数据`，最后发送 0 长度；
  - 解析 `stream: OK` / `stream: <signature> FOUND` / `ERROR`；退出码 0=干净、
    1=发现恶意、2=错误（连接/超时/协议/扫描错误），输出 `CLEAN` / `FOUND <sig>`。
  - 导出可复用函数，便于 worker 把其他输入流（如 RustFS curl 回调）接入同一协议。
- RustFS 联动示例/测试：
  1. RustFS 临时实例 + `upload-flow.php init` 拿到 presigned PUT；
  2. 直传 clean 文件或 EICAR 文件；
  3. 用 RustFS presigned GET（或签名流式读取）把对象流直接通过 stdin 送给
     `clamd-scan.php`；
  4. 干净：可继续 `complete`/`commit`；EICAR：输出 FOUND，退出码 1，业务调用
     `cancel` 删除 staging（标记 `deleted`）或安全 worker 记录并拒绝。
- 测试：
  - `clamav/share/start-test.sh`：临时目录/端口，生成自定义 EICAR `.ndb` 签名库，
    启动临时 `clamd`（Unix socket + 回环 TCP），验证 `clamd`/`clamdscan`/`clamscan`/
    `freshclam --version`、`clamd-scan.php` 的 Unix/TCP、ping/version、文件/stdin、
    clean/FOUND、错误路径、端口和 socket 清理、安装树清单不变；
  - `tests/ci/history/20270102-1227-clamav-product/`：产品安装、share 测试、
    RustFS+ClamAV 流式扫描联动测试、systemd 模板 verify、catalog/文档/bundle 检查。

## 6. 落地结果（2027-01-02）

- `crates/extract` 支持 `.deb`：校验 ar 魔数/成员大小，找到 `data.tar.gz`
  （也支持 `.tar.xz`/`.tar.bz2`）后复用现有 `untar`；不依赖外部 `dpkg-deb`/`ar`。
  `src/layout.rs` 的 `archive_stem` 和 `docs/manual/USER.md` 同步支持 `.deb`。
  `cargo test -p phprt-extract` 18 个测试通过（含新增 deb 解包测试）。
- 产品 `clamav@1.5`：
  - `phprt plan clamav@1.5` 无 C/Rust/CMake 构建工具；`phprt install clamav@1.5
    --offline` 成功，安装树 `.phprt/clamav-1.5.5/` 约 41 MB 运行时文件 + 证书/配置示例；
  - `clamscan --version` 输出 `ClamAV 1.5.5`；`ldd sbin/clamd` 的 `libclamav.so.12`、
    `libclammspack.so.0` 解析到安装树 `lib/private/`，不需要 `LD_LIBRARY_PATH`；
  - `[upstream]` 使用 GitHub Releases Atom feed（`clamav-1.5.x` tag 拼 `.deb` 地址），
    `HTTPS_PROXY=http://127.0.0.1:10808 phprt catalog update --dry-run clamav` 显示
    `1.5 无更新 1.5.5`；
  - 完整安装包下载使用已校验 sha256 的本地下载缓存；官方 `.deb` 中的
    `libclamav_rust.a`/文档/头文件/非必需工具不安装。
- share：
  - `clamd.conf.example`、`freshclam.conf.example`、`clamd.service.example`、
    `freshclam.service.example`、`freshclam.timer.example`；
  - `clamd-scan.php` 实现纯 PHP `stream_socket_client` 的 `PING`/`VERSION`/`INSTREAM`
    客户端，支持 Unix socket、回环 TCP、文件与 stdin，退出码 0/1/2；
  - `start-test.sh` 使用本地 EICAR `.ndb` 启动临时 `clamd`，验证 API/CLI、清理和
    安装树清单，输出 `CLAMD_API_PING_OK`、`CLAMD_API_CLEAN_OK`、
    `CLAMD_API_FOUND_OK`、`CLAMD_CLI_OK`、`CLAMAV_SHARE_TEST_OK`；
  - 渲染后的 systemd 模板通过 `systemd-analyze verify`。
- RustFS 联动：
  - `tests/ci/history/20270102-1227-clamav-product/rustfs-clamav-test.sh` 同时启动
    临时 RustFS 与 `clamd`，通过 presigned PUT 直传 clean/EICAR 对象，再用
    presigned GET 经 `clamd-scan.php` 的 `INSTREAM` 流式扫描；
  - clean 输出 `CLEAN` 后 `commit` 转正，EICAR 输出
    `FOUND Eicar-Test-Signature.UNOFFICIAL`（退出码 1）后 `cancel` 删除 staging；
    输出 `RUSTFS_CLAMAV_CLEAN_OK`、`RUSTFS_CLAMAV_FOUND_OK`、
    `RUSTFS_CLAMAV_SCAN_OK`，两个安装树清单前后一致。
- 安全/限制：`freshclam` 在线更新官方 CVD、`NotifyClamd` 重载、RAR 样本、`clamdtop`/
  `clamonacc`/milter、性能和长期运行未覆盖；测试只用本地 EICAR 签名和回环/Unix
  socket。

## 7. 非目标

- 不源码构建 ClamAV，不引入 Rust/Cargo/CMake 构建依赖。
- 不实现官方不存在的 HTTP REST API；不写第三方 HTTP gateway；不把 `clamd` 端口暴露公网。
- 不测试 `freshclam` 在线下载官方 CVD（需要网络和大文件）；只验证配置/版本和本地
  `.ndb` 测试签名库，文档说明生产需运行 freshclam/timer。
- 不实现 on-access (`clamonacc`)、milter、云提交 (`clamsubmit`)、字节码工具 (`clambc`)；
  不安装文档/头文件/静态库。
- 不把 ClamAV 当唯一安全措施：仍需格式白名单、图片重编码、PDF/Office 净化、隔离子进程/
  沙箱、大小限制和安全下载响应头；本次只补恶意特征扫描能力。
