# RustFS 产品（rustfs）接入方案

状态：已完成（2027-01-02）。现行行为见 [manual/RUSTFS.md](../../manual/RUSTFS.md) 与
[`packages/product/rustfs/share/NOTES.md`](../../../packages/product/rustfs/share/NOTES.md)；
实测记录见 `tests/ci/history/20270102-1115-rustfs-product/`。

本文件记录给 phprtv3 增加 S3 兼容对象存储产品 `rustfs@1.1`（补丁 `1.1.0`）的方案和
落地结果：使用官方 Linux x86_64 **gnu** 预编译包，不源码构建，并补产品 `share/`
与 PHP S3 联动测试。落地文件：`docs/manual/RUSTFS.md`、`docs/manual/README.md`、
`docs/README.md`、`packages/product/rustfs/`、`bundles/product/rustfs/` 和测试记录。

## 1. 决策与目标

### 已确认的决策

- **只做 `1.1` 版本线**，当前补丁 `1.1.0`。使用 GitHub Release 的
  `rustfs-linux-x86_64-gnu-v1.1.0.zip`（用户明确选 gnu 包，不用 musl 包）。
- **不编译 RustFS**：RustFS 源码是大型 Rust workspace，要求 Rust 1.100.1+；
  recipe 只解压并复制官方预编译二进制，不引入 Rust/Cargo 工具链和依赖。
- **安装树只放运行所需文件**：从 zip 只复制 `rustfs` 二进制到 `bin/rustfs`；
  zip 里的 `rustfs.cpu-symbol-catalog.json`（约 99 MB）不安装。
- **不包装 MinIO**：RustFS 作为独立 S3 兼容服务端产品；只验证基础 S3 核心 API 与
  PHP 用户态 SigV4 调用，不承诺完整 MinIO 私有行为兼容。
- **PHP 侧没有 C 扩展组件**：RustFS 通过 S3 HTTP API 与 PHP 联动；产品 share 提供
  纯 PHP 的 SigV4 冒烟脚本和 `aws-sdk-php` 使用说明，不新增假的 PHP extension share。

### 目标

- 新增 `rustfs@1.1` 产品，完成 `plan`、`install`、`show`、`update`、离线安装。
- 安装树有 `bin/rustfs`，`verify` 使用 `rustfs --version`。
- 产品 share 提供安装说明、环境文件模板、systemd --user 模板、启动与 S3 冒烟脚本，
  以及 PHP 用户态 SigV4 的 S3 联动测试。
- 运行时数据目录、日志目录、HOME 全部放在安装树外；启动前后安装树清单一致。
- 文档说明 gnu 包的 glibc ≥ 2.31 要求、默认凭证风险、单节点/单盘测试范围和未覆盖项。

### 非目标

- 不源码编译 RustFS，不使用 musl/deb/rpm 包，不提供 Rust 构建工具链。
- 不覆盖分布式多节点、多盘 erasure set、KMS、OIDC/SSO、Swift/SFTP、S3 Tables、
  replication、lifecycle、RDMA 和性能调优。
- 不生成/安装 system design unit，不自动修改宿主机 systemd 或防火墙。
- 不做 MinIO 私有 `xl.meta` / IAM / KMS 迁移兼容测试（仅记录上游事实）。

## 2. 上游事实（2027-01-02 核查）

- 仓库 `https://github.com/rustfs/rustfs`：未归档，活跃；许可证 **Apache-2.0**。
- 最新稳定 release：`1.1.0`（2026-12-18）；main 分支 Cargo workspace 版本
  `1.2.0-rc.1`，`rust-version = "1.100.1"`、edition 2024。
- gnu release 资产：`rustfs-linux-x86_64-gnu-v1.1.0.zip`，大小 239,850,164 字节；
  官方 `release-manifest.json` 中声明的 zip sha256 为
  `09ff3c593fea638645f071605716335203fc10c4fa6ee7b3855dc3be14819068`，实际下载核对一致。
- zip 内容只有 3 个文件：`rustfs`（756,347,224 字节）、
  `rustfs.cpu-symbol-catalog.json`（99,519,673 字节）、
  `rustfs.cpu-symbol-catalog.sha256`；没有 LICENSE/README。
- 二进制是未 strip 的 ELF x86-64 GNU/Linux PIE，动态依赖只有 `libm`、`libc`、
  `libpthread`、`libdl`；上游安装脚本要求最低 glibc 2.31。
- `./rustfs --version` 输出 `rustfs 1.1.0`、build profile/target、rustc 1.100.1、
  git commit 等信息；`./rustfs --help` 有 `server`、`info`、`tls`、`diagnose`、
  `inspect`、`connect` 子命令。
- 启动服务端：`rustfs server`，主要环境变量（来自 `--help` 和官方安装脚本）：
  - `RUSTFS_VOLUMES`：数据根路径（也支持命令行参数）
  - `RUSTFS_ADDRESS`：S3 监听地址，默认 `:9000`
  - `RUSTFS_CONSOLE_ADDRESS`：Console 监听地址，默认 `:9001`
  - `RUSTFS_CONSOLE_ENABLE`：是否启用 Console（安装脚本写 true/false）
  - `RUSTFS_ACCESS_KEY` / `RUSTFS_SECRET_KEY`：访问凭证；默认
    `rustfsadmin` / `rustfsadmin` 仅适合本地测试
  - `RUSTFS_OBS_LOG_DIRECTORY`：日志目录（安装脚本使用，注意尾部 `/`）
  - `RUSTFS_OBS_LOGGER_LEVEL`：`error` / `info` / `debug` / `trace` / `off`
  - `RUSTFS_TLS_PATH`：TLS 证书目录（本次不启用）
- 官方安装脚本的系统服务使用 `ExecStart=/usr/local/bin/rustfs server`、
  `EnvironmentFile=/etc/default/rustfs`，Console 路径为 `/rustfs/console/`。
- phprt 的 extractor 已支持 `.zip`（`crates/extract/src/archive.rs`），不需要新增解压工具。

## 3. 产品形态

```text
packages/product/rustfs/
├── package.toml       # kind = "product"，name = "rustfs"，series = "1.1"
├── source.toml        # 1.1.0 gnu zip 地址、sha256、GitHub Releases 更新规则
├── rustfs.star        # 解压后把 rustfs 复制到 bin/rustfs，不编译
├── _profile.star      # tools = ["sh"]、verify rustfs --version、无 Rust/Cargo
└── share/
    ├── NOTES.md
    ├── rustfs.env.example
    ├── rustfs.service.example
    ├── s3-smoke.php
    └── start-test.sh
bundles/product/rustfs/
└── rustfs@1.1.toml    # LTO false，无依赖、无 feature
```

- `package.toml`：`series = "1.1"`，无外部依赖/friends。
- `rustfs.star`：定义 `RUSTFS_INSTALL` shell 脚本，`mkdir -p "$prefix/bin"`，
  `install -m 0755 rustfs "$prefix/bin/rustfs"`；不复制 99 MB symbol catalog。
- `_profile.star`：
  - `tools = ["sh"]`；不声明 rust/cargo/cc；
  - `verify = ["{tree}/bin/rustfs", "--version"]`；
  - `entry = ""`，`audit = "none"`；
  - 无 runtime libs（动态库只有宿主机 libc 系）。
- `source.toml`：
  - 版本线 `1.1`，artifact `1.1.0`，URL：
    `https://github.com/rustfs/rustfs/releases/download/1.1.0/rustfs-linux-x86_64-gnu-v1.1.0.zip`；
    sha256 `09ff3c593fea638645f071605716335203fc10c4fa6ee7b3855dc3be14819068`。
  - `[upstream]` **不使用 GitHub API**（避免匿名 API 限流）：访问 Releases Atom feed
    `https://github.com/rustfs/rustfs/releases.atom`，从 release tag 提取纯
    `x.y.z` 版本，再用 `join` 拼出
    `https://github.com/rustfs/rustfs/releases/download/{link}/rustfs-linux-x86_64-gnu-v{link}.zip`；
    `preview`/`rc`/`latest` 不匹配。网络受限时用 `HTTPS_PROXY`/`--proxy` 走代理。
- `bundles/product/rustfs/rustfs@1.1.toml`：
  `[product]` product/series/package_name/tag=default；`[product_build.lto] enabled=false`。

## 4. 运行与 share 设计

### 产品 share

- `NOTES.md`：安装、安装树布局与大小（二进制约 722 MiB、未 strip）、gnu 包 glibc ≥ 2.31
  前提、默认/生产凭证、启动命令、S3/Console 地址、数据/日志目录、systemd 使用、
  PHP 联动方式、实测输出和未覆盖项。
- `rustfs.env.example`：安装树外的 `EnvironmentFile` 模板，占位符包括
  `@TREE@`、`@DATA_DIR@`、`@LOG_DIR@`、`@S3_ADDR@`、`@CONSOLE_ADDR@`、
  `@ACCESS_KEY@`、`@SECRET_KEY@`；设置 `RUSTFS_VOLUMES`、`RUSTFS_ADDRESS`、
  `RUSTFS_CONSOLE_ADDRESS`、`RUSTFS_CONSOLE_ENABLE`、`RUSTFS_ACCESS_KEY`、
  `RUSTFS_SECRET_KEY`、`RUSTFS_OBS_LOG_DIRECTORY`、`RUSTFS_OBS_LOGGER_LEVEL`。
- `rustfs.service.example`：systemd --user `Type=simple` 模板，`EnvironmentFile` +
  `ExecStart=@TREE@/bin/rustfs server`，`Restart=on-failure`；仅验证语法
  `systemd-analyze verify`，不自动安装/启动。
- `s3-smoke.php`：
  - 纯 PHP（hash/hmac/json/curl 或 stream）实现 AWS SigV4，不依赖 Composer；
  - 环境变量 `S3_ENDPOINT`、`S3_ACCESS_KEY`、`S3_SECRET_KEY`、`S3_REGION`（默认
    `us-east-1`）、`S3_BUCKET` 可覆盖；
  - 步骤：`PUT` bucket、`PUT` 对象（内容带随机 nonce）、`GET` 对象断言完全一致、
    `GET` 列出对象确认出现、`DELETE` 对象、`DELETE` bucket；
  - 同时验证错误凭证/错误签名被拒绝（可选负向断言）；
  - 成功输出 `PHP_S3_SMOKE_OK`。
- `start-test.sh`：
  - 默认 `RUSTFS_TREE=<repo>/.phprt/rustfs-1.1.0`、`WORK=/tmp/opencode/rustfs-share-test`、
    `S3_PORT=19400`、`CONSOLE_PORT=19401`、`PHP_BIN=${PHP_BIN:-php}`；
  - 在 `$WORK/{data,logs,home}` 创建树外目录，生成随机 access/secret key（满足 RustFS
    最小长度要求），启动 `"$TREE/bin/rustfs" server`，设置
    `RUSTFS_VOLUMES="$WORK/data"`、`RUSTFS_ADDRESS=127.0.0.1:$S3_PORT`、
    `RUSTFS_CONSOLE_ADDRESS=127.0.0.1:$CONSOLE_PORT`、
    `RUSTFS_CONSOLE_ENABLE=true`、`RUSTFS_OBS_LOG_DIRECTORY="$WORK/logs/"`、
    `HOME="$WORK/home"`，工作目录为 `$WORK`；
  - 等待 S3 端口就绪（HTTP 探测/日志检查）；可选检查 Console 路径
    `/rustfs/console/` 返回页面/重定向；
  - 运行 `s3-smoke.php`（可传 `PHP_BIN`，若 PHP 缺 curl/hash 扩展则清晰报错）；
  - 记录安装树清单，退出时停止进程、删除临时目录、比较清单，成功输出
    `RUSTFS_SHARE_TEST_OK`。
  - 负向测试可能用错误 secret 调 `s3-smoke.php --expect-denied`，确认服务端拒绝
    错误签名且测试不误报成功。
- `NOTES.md` 提供 `aws/aws-sdk-php` 的 Composer 示例：`endpoint` 指向
  `http://127.0.0.1:9000`、`use_path_style_endpoint => true`、`version => latest`、
  `region => us-east-1`，说明这是用户态 SDK，不是 phprt 管理的 PHP C 扩展。
- **不新增** `packages/components/php/...` 的 RustFS 扩展 share，因为 RustFS 无对应
  PHP 扩展组件；PHP 侧材料全部放产品 share 的 `s3-smoke.php` + `NOTES.md`。

## 5. 分阶段实施

1. **写 plan**：本文件。
2. **产品接入**：新增 `packages/product/rustfs/`、`bundles/product/rustfs/`；
   下载缓存 zip 并核对 sha256；`phprt plan rustfs@1.1` / `phprt install rustfs@1.1
   --offline` / `phprt show`；确认安装树只有 `bin/rustfs`、`rustfs --version`、`ldd`。
3. **产品 share**：编写 `NOTES.md`、`rustfs.env.example`、`rustfs.service.example`、
   `s3-smoke.php`、`start-test.sh`；用宿主 PHP 8.4（curl/hash/json/openssl 已存在）
   验证 PHP SigV4 与 RustFS 联动，验证桶/对象创建、读回、列表、删除、错误凭证拒绝；
   验证安装树未被写入、进程/端口/临时目录清理；systemd 模板做 `systemd-analyze verify`。
4. **文档与索引**：新增 `docs/manual/RUSTFS.md`，更新 `docs/manual/README.md`、
   `docs/README.md`；修正 plan 事实并归档到 `docs/history/completed/RUSTFS-PRODUCT.md`；
   测试记录写 `tests/ci/history/<时间戳>-rustfs-product/`。
5. **提交**：只暂存 RustFS 相关文件，不混入工作区其它产品改动。

## 6. 验收标准

- `phprt plan rustfs@1.1` 不含 Rust/Cargo/编译器依赖；`phprt install rustfs@1.1 --offline`
  成功，安装树 `.phprt/rustfs-1.1.0/`，`bin/rustfs --version` 输出 1.1.0，
  `ldd` 仅依赖宿主 libc 系库。
- 安装树不包含 `rustfs.cpu-symbol-catalog.*`；`rustfs.star` 只复制二进制。
- 产品 `start-test.sh` 成功输出 `RUSTFS_SHARE_TEST_OK`，`s3-smoke.php` 输出
  `PHP_S3_SMOKE_OK`，错误凭证负向测试被拒绝；测试后无残留进程/监听端口/临时目录，
  安装树清单启动前后一致。
- `systemd-analyze verify` 通过；`phprt catalog update --dry-run rustfs` 显示
  `1.1 无更新 1.1.0`；`cargo test -p phprt-upstream`、`python3 scripts/check-bundles.py`
  和新增文档链接检查通过。
- `docs/manual/RUSTFS.md` 明确 gnu 包 glibc ≥2.31、722 MiB 未 strip、默认凭证风险、
  单节点范围和未覆盖项。

## 7. 风险与待确认

- **二进制很大**：官方 zip 内未 strip 的 `rustfs` 约 722 MiB；phprt 安装期 strip 后
  安装树单文件约 554 MiB（580,352,128 字节）；`build/` 解压目录仍占约 856 MiB，
  recipe 只复制 `rustfs`，不安装 symbol catalog。
- **glibc 要求**：gnu 包要求 glibc ≥2.31，宿主 Fedora 43 满足；AlmaLinux 8/RHEL 8
  (glibc 2.28) 不满足，文档要明确，不自动回退 musl。
- **二进制未 strip**：保留官方原始二进制，不自行 strip（避免改变签名/上游行为）；
  体积问题通过文档说明，不默改。
- **凭证安全**：默认 `rustfsadmin` 只适合开发；share 使用随机凭证且只监听回环，
  服务模板要求用户自备强凭证并限制 Console 监听。
- **功能边界**：RustFS 1.1.0 很新，S3 兼容性矩阵覆盖需要按实际测试；本次只测
  PHP SigV4 的 bucket/object/list/delete 和错误凭证拒绝，不承诺分布式、KMS、
  IAM/STS、版本控制、迁移等。
- **日志与数据路径**：需实际确认除 `RUSTFS_VOLUMES`、`RUSTFS_OBS_LOG_DIRECTORY`、
  `HOME` 外没有写入安装树或当前工作目录；用启动前后清单和文件搜索验证。
- **无官方 LICENSE 文件在 zip 中**：产品安装树只装二进制；文档/advisory 保留
  Apache-2.0 来源说明（如需再评估是否附带 LICENSE 文本）。

## 8. 落地结果（2027-01-02）

- `phprt plan rustfs@1.1` 不含 Rust/Cargo/编译器构建工具；`phprt install rustfs@1.1
  --offline` 成功，安装树 `.phprt/rustfs-1.1.0/` 只有 `bin/rustfs`（580,352,128
  字节，strip 后），`rustfs --version` 输出 `rustfs 1.1.0`，`ldd` 只依赖
  `libm`/`libc`/`libpthread`/`libdl`。
- `[upstream]` 改为 Releases Atom feed + tag 拼 URL，不使用 `api.github.com`；
  `HTTPS_PROXY=http://127.0.0.1:10808 phprt catalog update --dry-run rustfs` 显示
  `1.1 无更新 1.1.0`。
- 产品 share：`s3-smoke.php` 用纯 PHP `curl` + `hash_hmac` 实现 AWS SigV4，
  `start-test.sh` 临时启动 RustFS（随机凭证、树外 data/log/home、回环 S3 19400/
  Console 19401），验证 Console 200 和 bucket/object 创建/读回/列举/删除、
  错误 secret 返回 403；输出 `PHP_S3_SMOKE_OK`、`PHP_S3_AUTH_DENIED_OK`、
  `RUSTFS_SHARE_TEST_OK`。测试后进程/端口/临时目录清理，安装树清单前后一致。
- `rustfs.service.example` 渲染后通过 `systemd-analyze verify`。
- 未覆盖：分布式/多盘、TLS、KMS、OIDC/SSO、IAM/STS、版本控制、复制、生命周期、
  S3 Tables、Swift/SFTP、MinIO 私有格式迁移、性能和实际 systemd 启动。
