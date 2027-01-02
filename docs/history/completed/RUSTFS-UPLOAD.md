# RustFS 直传上传与清理 share 支持方案

状态：已完成（2027-01-02）。现行行为见 [manual/RUSTFS.md](../../manual/RUSTFS.md) 与
[`packages/product/rustfs/share/NOTES.md`](../../../packages/product/rustfs/share/NOTES.md)；
实测记录见 `tests/ci/history/20270102-1154-rustfs-upload/`。

本文件记录给 `rustfs@1.1` 的产品 `share/` 增加浏览器直传（presigned PUT）、
staging 状态机、取消/删除/替换清理、CORS 和生命周期配置示例，以及可重复联动测试的
方案和落地结果。不改 phprt 安装/构建语义，不新增产品依赖。

## 1. 背景与目标

当前 `packages/product/rustfs/share/` 只验证服务端 S3 基础操作和 PHP 签名请求。
浏览器直传场景需要：

- 浏览器直接 PUT 到 RustFS，文件内容不经过 PHP；
- PHP 只生成短时 presigned URL、校验对象元数据、维护 staging 状态和清理；
- 用户在表单中删除/替换/取消，或表单放弃后，无效 staging 对象能被删除；
- 给出 RustFS 的 CORS、staging 前缀生命周期配置；
- 有可重复的联动测试覆盖直传、拒绝、取消、替换、过期清理和 CORS。

## 2. 范围

### 本次实现

- `s3-presign.php`：纯 PHP（`curl` + `hash_hmac`，不依赖 Composer/AWS SDK）的
  SigV4 签名库和 CLI；支持普通签名请求和 presigned GET/PUT URL，支持可选
  `Content-Type` 签名和有效期。
- `upload-flow.php`：参考后端状态机 CLI（JSON 状态文件），命令：
  - `setup`：创建 bucket，应用 `lifecycle.xml.example` 并读回确认；
  - `init`：校验用户/表单 token/文件名/类型/大小限制，生成服务端 staging/final key
    和短时 presigned PUT URL；
  - `complete`：`HeadObject` 校验对象存在、大小、Content-Type；不合法时删除 staging
    并标记 `rejected`；合法时标记 `uploaded`；
  - `commit`：`CopyObject` 从 staging 复制到 final，确认 final 后删除 staging，
    标记 `committed`；
  - `cancel`：删除未提交的 staging，标记 `deleted`；已提交记录拒绝取消；
  - `cleanup`：按 `expires_at` 清理过期的非提交 staging 对象。
- `lifecycle.xml.example`：`staging/` 前缀 1 天过期 + 未完成分片上传 1 天后中止。
- `upload-test.sh`：隔离启动 RustFS（带 `RUSTFS_CORS_ALLOWED_ORIGINS`），覆盖
  CORS 预检、直传 PUT、presigned 过期/篡改拒绝、元数据校验拒绝、取消、替换、
  过期清理、生命周期配置读回、安装树清单不变。
- `rustfs.env.example` 增加 `RUSTFS_CORS_ALLOWED_ORIGINS=@WEB_ORIGIN@` 占位符和说明。
- 更新 `share/NOTES.md`、`docs/manual/RUSTFS.md`，增加直传流程、状态机、CORS、
  生命周期和安全边界说明。

### 非目标

- 不做浏览器前端页面/JS 应用；share 只提供后端参考 CLI、URL 生成器和测试。
- 不实现 presigned POST policy；本次只做 presigned PUT（以及 GET 下载示例）。
- 不把 JSON 状态文件当生产数据库；它只是可读参考实现。
- 不实现 PDF/Office/图片内容深度校验、杀毒、CDR、VM 沙箱或宏/脚本净化。
  `complete` 只做大小、Content-Type、存在性和归属/状态校验；真实业务应在
  `complete` 与 `commit` 之间接入隔离 worker 的外部扫描/CDR，并把通过结果作为
  转正前置条件。share 文档给出边界和接入位置，不用 PHP 简易扫描冒充安全产品。
- 不覆盖 TLS、分布式多盘、分片上传客户端流程、生命周期实际按天删除（只验证配置
  写入/读回；过期清理用 `cleanup` 验证）。
- 不修改 `s3-smoke.php` / `start-test.sh` 的既有语义；新测试单独启动节点和临时目录。

## 3. 上游行为核对（RustFS 1.1.0）

- CORS：`RUSTFS_CORS_ALLOWED_ORIGINS` 是 S3 endpoint 的全局 CORS 来源列表，
  逗号分隔；默认空（不输出通用 CORS 头），`*` 为通配但不带凭据。
  源码：`crates/config/src/constants/console.rs:15-17`、
  `crates/config/README.md:60-63`、`rustfs/src/server/layer.rs:1405`。
  实测：设置显式来源后，允许来源的 `OPTIONS` 预检返回 `access-control-allow-origin`
  和 `access-control-allow-methods: GET, POST, PUT, DELETE, OPTIONS, HEAD`；
  不在列表中的来源不回 `access-control-allow-origin`。
- Bucket 级 CORS 与生命周期 API 由 S3 接口实现：`rustfs/src/app/bucket_usecase/cors.rs`、
  `rustfs/src/app/bucket_usecase/lifecycle.rs:175-409`。本次 share 用环境变量配置
  CORS，用 `PutBucketLifecycleConfiguration`/`GetBucketLifecycleConfiguration`
  验证 staging 生命周期。
- 实测 presigned PUT/GET：带签名的 `Content-Type` 可上传，客户端直接请求成功；
  签名被篡改返回 400/403，过期返回 403；后端签名请求可 `HEAD`/`CopyObject`/
  `DELETE`，删除后 presigned GET 返回 404。

## 4. 状态机与 key 规则

```text
initiated --complete(合法)--> uploaded --commit(copy+delete staging)--> committed
    |                            |
    |--complete(非法)------------+--> rejected（staging 删除）
    |                            |
    +--cancel--------------------+--> deleted（staging 删除）
    |                            |
    +--expires_at 到期 + cleanup--+--> deleted（staging 删除）
```

- staging key：`staging/<safe_user>/<upload_id>/<random>.<ext>`；
- final key：`final/<safe_user>/<upload_id>/<random>.<ext>`；
- key 全部由服务端生成；原始文件名只作为记录/展示元数据，不进入对象 key。
- 记录字段：`upload_id`、`user_id`、`form_token`、`state`、`staging_key`、
  `final_key`、`content_type`、`max_bytes`、`created_at`、`expires_at`、`size`、
  `etag`、`reason`。
- 状态文件读写用文件锁 + 临时文件 rename，避免并发写坏。

## 5. 校验与安全边界

- `init` 只做输入校验：合法用户标识、表单 token 非空、扩展名清洗、Content-Type
  格式、`max_bytes > 0`、`ttl > 0`。
- `complete` 通过 `HeadObject` 校验：对象存在、`0 < size <= max_bytes`、
  Content-Type 与预签名时一致；失败立即删除 staging 并标记 `rejected`。
- 不自动把 staging 对象对外提供；`commit` 前必须由业务/外部安全流程决定是否允许。
- 文档明确：直传文件在转正前需要隔离 worker 做格式白名单、图片重编码、PDF/Office
  主动内容检查、ClamAV/CDR 等；不可把上传文件放进可执行路径，不用用户文件名拼命令，
  下载使用安全响应头。

## 6. 测试计划

`upload-test.sh` 使用临时 data/logs/home、随机凭证、独立端口和参数，结束停止进程、
删除临时目录并比较安装树清单。步骤：

1. 启动 RustFS，设置 `RUSTFS_CORS_ALLOWED_ORIGINS=http://web.test:3100`；
2. `upload-flow.php setup`：创建 bucket、写入 lifecycle，读回确认 `staging/` 规则；
3. CORS：允许来源 `OPTIONS` 有 allow-origin，禁止来源没有；实际带 Origin 的直传
   响应带 allow-origin；
4. presigned PUT 直传成功，`complete` 后 `uploaded`，`commit` 后 final 可读、
   staging 404；
5. 篡改签名、过期 URL、错误 Content-Type 均被 RustFS 拒绝；
6. 超 max_bytes 的 complete 返回 rejected 且 staging 被删除；
7. `cancel` 删除 uploaded 的 staging；重复 cancel 幂等；committed 记录拒绝 cancel；
8. 替换：旧/新两个 upload，取消旧的，提交新的，旧 staging 不存在、新 final 存在；
9. 过期清理：init + 直传 + complete，等待超过 `ttl` 后 `cleanup` 删除过期 staging，
   不删除活跃 upload 和 committed final；
10. 检查临时文件、进程、端口清理和安装树清单一致。

## 7. 落地结果（2027-01-02）

- 新增 `s3-presign.php`：纯 PHP `curl` + `hash_hmac` SigV4 签名库 + presigned GET/PUT
  CLI，支持可选签名 `Content-Type` 和 1..604800 秒有效期，不需要 Composer/AWS SDK。
- 新增 `upload-flow.php`：`setup`/`init`/`complete`/`commit`/`cancel`/`cleanup`
  参考状态机；JSON 状态文件配合文件锁和临时文件 rename；`complete` 校验对象存在、
  大小、Content-Type，失败删除 staging 并标记 `rejected`；`commit` 用 `CopyObject`
  转正并删除 staging；`cancel` 删除未提交 staging；`cleanup` 按 `expires_at` 清理
  过期非提交对象。
- 新增 `lifecycle.xml.example`：`staging/` 前缀 1 天过期 + 未完成分片 1 天后中止；
  `setup` 写入 `PutBucketLifecycleConfiguration` 并读回确认 `staging/` 规则。
- `rustfs.env.example` 增加 `RUSTFS_CORS_ALLOWED_ORIGINS=@WEB_ORIGIN@`。
- 新增 `upload-test.sh` 并实测通过：

```text
CORS_PREFLIGHT_OK
PRESIGN_DIRECT_PUT_OK
PRESIGN_NEGATIVE_OK
VALIDATION_REJECT_OK
CANCEL_OK
REPLACE_OK
CLEANUP_OK
RUSTFS_UPLOAD_TEST_OK
```

  覆盖 CORS 允许/禁止来源预检、带 Origin 的直传响应头、presigned PUT 成功、篡改
  签名/过期 URL/错误 Content-Type 拒绝、`max_bytes` 拒绝并删除 staging、取消及幂等、
  替换、过期 cleanup 保留活跃 staging 与已提交 final、安装树清单前后一致以及进程、
  端口、临时目录清理。原有 `start-test.sh` 回归通过。
- 渲染后的 `rustfs.env.example`（含 `RUSTFS_CORS_ALLOWED_ORIGINS`）与
  `rustfs.service.example` 通过 `systemd-analyze verify`。
- 安全边界：`complete` 不判断文件内容；深度格式/宏/脚本检查、图片重编码、ClamAV/CDR
  和沙箱不在本次实现内，文档给出隔离 worker 接入位置与安全要求。未等待 lifecycle
  按天实际删除，也未实际测试未完成分片中止。

## 8. 落地文件

```text
packages/product/rustfs/share/
├── s3-presign.php              # 纯 PHP SigV4 签名库 + CLI
├── upload-flow.php             # 直传状态机参考 CLI
├── lifecycle.xml.example       # staging 前缀过期 + 未完成分片清理
├── upload-test.sh              # 联动测试
├── NOTES.md                    # 更新：流程、安全边界、测试输出
├── rustfs.env.example          # 更新：CORS 占位符
├── rustfs.service.example      # 不变
├── s3-smoke.php                # 不变
└── start-test.sh               # 不变

docs/manual/RUSTFS.md           # 更新：直传/清理/CORS/生命周期
docs/README.md                  # 更新：手册索引/已完成方案
docs/history/completed/RUSTFS-UPLOAD.md
tests/ci/history/<时间戳>-rustfs-upload/
```
