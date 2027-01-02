# RustFS 服务端使用与 PHP S3 联动说明

这里放 RustFS 1.1 官方 gnu 二进制包的安装后使用参考、systemd --user 模板、
PHP 纯用户态 AWS SigV4 的 S3 联动测试，以及浏览器直传 presigned URL、staging 状态机、
CORS 和生命周期示例；不修改 phprt 的安装树。

## 安装与运行前提

```bash
phprt install rustfs@1.1
```

安装树默认是 `.phprt/rustfs-1.1.0/`，由官方 release 的
`rustfs-linux-x86_64-gnu-v1.1.0.zip` 安装：

```text
bin/rustfs     # phprt 安装期 strip 后的 ELF（约 554 MiB）
```

官方 zip 约 229 MiB，内部包含未 strip 的 `rustfs`（约 722 MiB）和
`rustfs.cpu-symbol-catalog.json`（约 95 MiB）；phprt 只复制 `bin/rustfs`，不安装
symbol catalog。二进制是 x86_64 GNU/Linux PIE，动态依赖只有 `libm`、`libc`、
`libpthread`、`libdl`；上游安装脚本标出的最低 glibc 版本是 **2.31**。
不编译源码，不需要 Rust/Cargo 工具链。

确认安装：

```bash
.phprt/rustfs-1.1.0/bin/rustfs --version
ldd .phprt/rustfs-1.1.0/bin/rustfs
```

版本输出包含 `rustfs 1.1.0`、build target、rustc 1.100.1、git commit 等信息。
**发行包校验和**（source.toml 已写入）：zip sha256
`09ff3c593fea638645f071605716335203fc10c4fa6ee7b3855dc3be14819068`。

## 启动与环境变量

`rustfs server` 是前台服务端入口，主要环境变量：

| 变量 | 说明 |
| --- | --- |
| `RUSTFS_VOLUMES` | 数据根目录（单节点单盘为本地目录，必须在安装树外） |
| `RUSTFS_ADDRESS` | S3 API 监听地址，默认 `:9000` |
| `RUSTFS_CONSOLE_ADDRESS` | Console 监听地址，默认 `:9001` |
| `RUSTFS_CONSOLE_ENABLE` | `true`/`false`，是否启用 Console |
| `RUSTFS_ACCESS_KEY` / `RUSTFS_SECRET_KEY` | 管理员访问凭证；默认 `rustfsadmin`/`rustfsadmin` 仅适合本地测试，生产必须替换 |
| `RUSTFS_OBS_LOG_DIRECTORY` | 日志目录（模板用 `@LOG_DIR@/`，末尾带 `/`） |
| `RUSTFS_OBS_LOGGER_LEVEL` | `error` / `info` / `debug` / `trace` / `off` |
| `RUSTFS_CORS_ALLOWED_ORIGINS` | S3 endpoint 的全局 CORS 来源列表，逗号分隔的显式来源；默认空，不输出通用 CORS 头。`*` 通配不带凭据；浏览器直传应填实际 Web 来源 |
| `RUSTFS_TLS_PATH` | TLS 证书目录（本次不启用） |

`RUSTFS_CORS_ALLOWED_ORIGINS` 来自 RustFS 1.1.0 源码
`crates/config/src/constants/console.rs:15-17`、`crates/config/README.md:60-63` 和
`rustfs/src/server/layer.rs:1405`；实测设置显式来源后，允许来源的 `OPTIONS` 预检返回
`access-control-allow-origin`，不在列表中的来源不返回该头。Console 默认路径是
`/rustfs/console/`；S3 API 和 Console 都建议只监听回环地址。
`rustfs` 运行时会写数据目录和日志目录（本次测试设置临时 `HOME` 和 `RUSTFS_VOLUMES`、
`RUSTFS_OBS_LOG_DIRECTORY`，安装树不被写入）。S3 请求默认只支持 path-style 寻址；
需要 virtual-hosted-style 时设置 `RUSTFS_SERVER_DOMAINS`。

## 文件

```text
share/
├── NOTES.md                  本文件
├── rustfs.env.example        systemd EnvironmentFile / 持久运行模板（含 CORS 占位符）
├── rustfs.service.example    systemd --user 服务模板
├── s3-smoke.php              纯 PHP（curl + hash_hmac）AWS SigV4 S3 联动脚本
├── start-test.sh             临时 RustFS 启动、S3/Console/PHP 测试、清理和树清单校验
├── s3-presign.php            纯 PHP SigV4 签名库 + presigned GET/PUT URL CLI
├── upload-flow.php           浏览器直传参考状态机 CLI（setup/init/complete/commit/cancel/cleanup）
├── lifecycle.xml.example     staging/ 前缀过期和未完成分片清理的生命周期配置
└── upload-test.sh            直传、CORS、presigned 负向、取消/替换/清理联动测试
```

## 启动测试和 PHP 联动

```bash
PHP_BIN=/path/to/php bash start-test.sh
```

`PHP_BIN` 需要 `curl`、`hash`、`json` 扩展（宿主 PHP 8.4.28 已满足；不需要
Composer/AWS SDK，也不需要 PHP S3 C 扩展）。默认值：

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RUSTFS_TREE` | `<repo>/.phprt/rustfs-1.1.0` | 安装树 |
| `PHP_BIN` | `php` | 运行 `s3-smoke.php` 的 PHP |
| `WORK` | `/tmp/opencode/rustfs-share-test` | 临时目录，不能位于安装树内 |
| `S3_PORT` | `19400` | S3 API 监听端口 |
| `CONSOLE_PORT` | `19401` | Console 监听端口 |
| `S3_BUCKET_PREFIX` | `rustfs-share` | 测试桶名前缀 |

脚本流程：

1. 检查 PHP 扩展、安装树二进制、`WORK` 不在树内，以及两个端口空闲；
2. 在 `$WORK/{data,logs,home}` 准备树外目录，生成随机 access/secret key；
3. 以 `rustfs server` 启动临时节点，设置 `RUSTFS_VOLUMES="$WORK/data"`、
   `RUSTFS_ADDRESS=127.0.0.1:$S3_PORT`、`RUSTFS_CONSOLE_ADDRESS=127.0.0.1:$CONSOLE_PORT`、
   `RUSTFS_CONSOLE_ENABLE=true`、`RUSTFS_OBS_LOG_DIRECTORY="$WORK/logs/"` 和
   `HOME="$WORK/home"`；
4. 等待 S3 端口就绪，检查 Console `/rustfs/console/` 返回 200；
5. 运行 `s3-smoke.php`：`PUT` bucket、`PUT` 对象（JSON nonce）、`GET` 比对对象内容、
   `GET` 列举 bucket 确认对象出现、`DELETE` 对象、`GET` 确认 404、`DELETE` bucket；
6. 用错误 secret 运行 `s3-smoke.php`，确认请求被拒绝（HTTP 403/401，输出
   `PHP_S3_AUTH_DENIED_OK`）；
7. 停止节点、确认 S3 端口释放、比较安装树清单、删除临时目录；成功输出
   `RUSTFS_SHARE_TEST_OK`。

`s3-smoke.php` 可以直接连接其他 RustFS/ S3 兼容服务：

```bash
S3_ENDPOINT=http://127.0.0.1:9000 \
S3_ACCESS_KEY=your-access-key \
S3_SECRET_KEY=your-secret-key \
S3_REGION=us-east-1 \
S3_BUCKET_PREFIX=my-smoke \
  /path/to/php packages/product/rustfs/share/s3-smoke.php
```

PHP 侧没有 RustFS 对应的 C 扩展组件；除纯 PHP SigV4 脚本外，应用可以使用用户态
`aws/aws-sdk-php`（Composer 管理，不属于 phprt 安装树）：

```php
$s3 = new Aws\S3\S3Client([
    'version' => 'latest',
    'region' => 'us-east-1',
    'endpoint' => 'http://127.0.0.1:9000',
    'use_path_style_endpoint' => true,
    'credentials' => [
        'key' => getenv('RUSTFS_ACCESS_KEY'),
        'secret' => getenv('RUSTFS_SECRET_KEY'),
    ],
]);
```

需要注意 RustFS 默认只支持 path-style 寻址（SDK 中开启 `use_path_style_endpoint`）；
服务端若配置了 `RUSTFS_SERVER_DOMAINS`，SDK 才可使用 virtual-hosted-style。

## 浏览器直传、CORS 与无效上传清理

核心链路是浏览器直接 PUT 到 RustFS，文件内容不经过 PHP：

```text
浏览器                         PHP 后端（upload-flow.php 参考）              RustFS
  │ POST /upload/init ─────────────→ init：校验参数、生成 staging key        │
  │← presigned PUT URL ────────────┤                                         │
  │ PUT 文件体（无 Authorization）──────────────────────────────────────────→ │
  │ POST /upload/complete ────────→ complete：HeadObject 校验大小/类型       │
  │                                  ├─ 不合法 → DeleteObject + rejected     │
  │                                  └─ 合法 → uploaded                      │
  │ 提交表单 ─────────────────────→ commit：CopyObject staging→final        │
  │                                  + DeleteObject staging + committed      │
  │ 删除/替换/取消 ───────────────→ cancel / cleanup：DeleteObject staging    │
```

### presigned URL

`s3-presign.php` 是只依赖 PHP `curl`、`hash_hmac` 的 SigV4 签名库，也可直接生成 URL：

```bash
S3_ENDPOINT=http://127.0.0.1:9000 \
S3_ACCESS_KEY=your-access-key \
S3_SECRET_KEY=your-secret-key \
S3_REGION=us-east-1 \
  php packages/product/rustfs/share/s3-presign.php \
    PUT my-bucket staging/demo.txt 300 text/plain
```

输出一行 presigned PUT URL；浏览器直接 `PUT` 到该 URL，并发送签名时使用的
`Content-Type`。第 5 个参数省略时不签 `Content-Type`；第 4 个参数省略默认 300 秒，
范围 1..604800 秒。GET 下载同理（`GET bucket key 300`）。PHP 脚本可以
`require_once 's3-presign.php'` 后调用 `rustfs_s3_config_from_env()`、
`rustfs_s3_presign_url()` 和 `rustfs_s3_request()`，不需要 Composer/AWS SDK。

浏览器侧最小调用（不要带 `Authorization`，`Content-Type` 与服务端签名值一致）：

```js
await fetch(presignedPutUrl, {
  method: 'PUT',
  headers: { 'Content-Type': file.type },
  body: file,
});
```

浏览器必须能直接访问 `S3_ENDPOINT`，且 `RUSTFS_CORS_ALLOWED_ORIGINS` 包含当前页面
来源；不要把 access/secret key 发到前端，key 和 staging 路径由服务端生成。

### 状态机参考 CLI

`upload-flow.php` 用 JSON 状态文件演示后端职责（不是生产数据库，状态文件应放安装树外）：

```bash
export S3_ENDPOINT=http://127.0.0.1:9000
export S3_ACCESS_KEY=your-access-key
export S3_SECRET_KEY=your-secret-key
export S3_REGION=us-east-1
export S3_BUCKET=my-uploads
export UPLOAD_STATE_FILE=/tmp/opencode/rustfs-upload-state.json

# 创建 bucket、写入 lifecycle.xml.example 并读回确认
php packages/product/rustfs/share/upload-flow.php setup

# 生成 staging/<user>/<upload_id>/<random>.<ext> 和短时 presigned PUT URL
php packages/product/rustfs/share/upload-flow.php init \
  --user alice --form-token form-token-1 \
  --filename photo.png --content-type image/png --max-bytes 1048576

# 浏览器直传后，HeadObject 校验存在、大小和 Content-Type
php packages/product/rustfs/share/upload-flow.php complete \
  --upload-id <id> --form-token form-token-1

# 提交表单：CopyObject 到 final/<user>/<upload_id>/...，删除 staging，标记 committed
php packages/product/rustfs/share/upload-flow.php commit \
  --upload-id <id> --form-token form-token-1

# 删除/替换/取消：删除未提交 staging，标记 deleted（已 committed 拒绝取消）
php packages/product/rustfs/share/upload-flow.php cancel \
  --upload-id <id> --form-token form-token-1

# 清理过期未提交对象（initiated/uploaded/rejected 且 expires_at 已到）
php packages/product/rustfs/share/upload-flow.php cleanup
```

状态转换：`initiated → uploaded → committed`；元数据校验失败转 `rejected` 并立即删除
staging；`cancel` 或过期 `cleanup` 转 `deleted`。最终对象不覆盖旧正式文件，替换时先
上传新文件、提交成功后再取消旧文件。key 全部由服务端生成，原始文件名只作为展示
元数据，不进入 key。

### CORS 与生命周期

- `rustfs.env.example` 新增 `RUSTFS_CORS_ALLOWED_ORIGINS=@WEB_ORIGIN@`；把
  `@WEB_ORIGIN@` 替换为实际 Web 来源（逗号分隔多个显式来源，不要用 `*` 搭配凭据）。
- `lifecycle.xml.example` 配置 `staging/` 前缀 1 天过期和未完成分片上传 1 天后中止；
  `upload-flow.php setup` 用 `PutBucketLifecycleConfiguration` 写入并读回确认。
- 清理是双保险：客户端取消时调用 `cancel` 立即删除；浏览器崩溃/断网/表单放弃时由
  `cleanup` 按 `expires_at` 清理，RustFS lifecycle 再兜底删除长期遗留对象/分片。

### 安全边界

`upload-flow.php` 的 `complete` 只做归属/form token、状态、对象存在性、大小上限和
Content-Type 校验；**不做文件内容安全判断**。真实业务应在 `complete` 与 `commit` 之间
接入隔离 worker：

- 按业务限制格式白名单；检查真实 magic/MIME 与扩展名一致；
- 图片完整解码并重编码，拒绝 SVG；
- PDF/Office 的脚本、宏、嵌入对象、外部链接、压缩炸弹等由专用工具/沙箱处理；
- 需要恶意文件检测时可用 `phprt install clamav@1.5`，把 staging 对象经 presigned GET
  流式送入 ClamAV `clamd` 的 `zINSTREAM` socket API（`packages/product/clamav/share/clamd-scan.php`），
  或接商业扫描/CDR 网关；
- 校验失败的对象立即 `DeleteObject` 并记录拒绝原因，未通过校验不得转正；
- 不要把上传目录放进可执行路径，不要用用户文件名拼 shell 命令，下载使用安全响应头。

## systemd --user 模板

先将 `rustfs.env.example` 渲染到安装树外（建议 `~/.config/rustfs/rustfs.env` 或
`~/.local/share/rustfs/rustfs.env`，`chmod 600`），确保 `@DATA_DIR@`、`@LOG_DIR@`、
`@HOME_DIR@` 已存在且可写，并把 `@WEB_ORIGIN@` 替换为实际 Web 来源；再渲染
`rustfs.service.example` 到
`~/.config/systemd/user/rustfs.service`：

```bash
systemctl --user daemon-reload
systemctl --user enable --now rustfs.service
systemctl --user status rustfs.service
```

模板使用 `Type=simple`、`WorkingDirectory=@DATA_DIR@`、`EnvironmentFile=@ENV_FILE@`、
`ExecStart=@TREE@/bin/rustfs server`、`Restart=on-failure`，不修改安装树；只做了
`systemd-analyze verify` 验证，本次没有在宿主机实际启动 systemd 服务。

## 实测结果

测试日期：2027-01-02。宿主 Fedora 43、PHP 8.4.28（curl/hash/json/openssl）、
`phprt install rustfs@1.1 --offline` 成功；安装树 `.phprt/rustfs-1.1.0/` 只有
`bin/rustfs`（580,352,128 字节，phprt 安装期 strip 后，约 554 MiB），没有 symbol
catalog。`rustfs --version` 输出 `rustfs 1.1.0`，`ldd` 只依赖 `libm`/`libc`/
`libpthread`/`libdl`。

运行 `PHP_BIN=/usr/bin/php bash start-test.sh` 输出：

```text
endpoint=http://127.0.0.1:19400
bucket=rustfs-share-1318012-cde2e0d9 object=obj-56aa39fc.txt bytes=52
create/put/get/list/delete=ok
PHP_S3_SMOKE_OK
auth_denied=HTTP 403
PHP_S3_AUTH_DENIED_OK
s3=http://127.0.0.1:19400 console=http://127.0.0.1:19401/rustfs/console/
RUSTFS_SHARE_TEST_OK
```

测试结束 RustFS 进程已停止，19400/19401 无监听，临时目录已删除；安装树清单启动前后
一致。`systemd-analyze verify` 对渲染后的 `rustfs.service.example` 退出码 0。
`phprt catalog update --dry-run rustfs`（使用 Releases Atom feed 而非 API）显示
`1.1 无更新 1.1.0`。

运行 `PHP_BIN=/usr/bin/php bash upload-test.sh` 输出：

```text
CORS_PREFLIGHT_OK
PRESIGN_DIRECT_PUT_OK
PRESIGN_NEGATIVE_OK
VALIDATION_REJECT_OK
CANCEL_OK
REPLACE_OK
CLEANUP_OK
s3=http://127.0.0.1:19400 bucket=rustfs-upload-1798861977-10895 cors_origin=http://web.test:3100
RUSTFS_UPLOAD_TEST_OK
```

该测试使用临时数据/日志/home 和随机凭证启动 RustFS，设置
`RUSTFS_CORS_ALLOWED_ORIGINS=http://web.test:3100`；`setup` 创建 bucket 并把
`lifecycle.xml.example` 写入 `PutBucketLifecycleConfiguration` 后读回确认。
直传 PUT 带 `Origin` 完成且响应带 `access-control-allow-origin`；篡改签名/过期 URL/
错误 Content-Type 被 RustFS 拒绝；超过 `max_bytes` 时 `complete` 输出 `rejected` 并删除
staging；`cancel`、替换流程和过期 `cleanup` 后 staging 均为 404，活跃 staging 和
已提交 final 保留；安装树清单前后一致，进程/端口/临时目录清理。

## 未覆盖与注意事项

- gnu 预编译包要求 glibc ≥ 2.31；Fedora 43 满足，AlmaLinux 8 / RHEL 8 等 glibc 2.28
  环境不满足，需要另行选择上游 musl 变体（本次未接入）。
- 只验证单节点单盘、回环地址、HTTP（无 TLS）、默认基础 SigV4，以及 PHP 用户态
  bucket/object/list/delete、presigned PUT/GET、CORS 预检、staging 生命周期配置
  写入/读回、取消/替换/过期清理和错误凭证拒绝；未覆盖分布式多节点/多盘、KMS、
  OIDC/SSO、IAM/STS、版本控制、复制、生命周期按天实际到期删除、未完成分片上传
  实际中止、S3 Tables、Swift/SFTP、TLS、MinIO 私有格式迁移和性能调优。
- 未实现 PDF/Office/图片内容深度校验、杀毒、CDR 或沙箱；`upload-flow.php` 只做
  元数据校验语义，安全校验需按上面“安全边界”接入隔离 worker/外部安全产品。
- 官方原始二进制未 strip（约 722 MiB），phprt 安装期会 strip 到约 554 MiB；如果需要
  保留官方未 strip 二进制，需要 `--no-strip` 并承担约 722 MiB 体积。
- 默认 `rustfsadmin/rustfsadmin` 只用于本地开发；share 使用随机凭证且只监听回环，
  生产环境必须改强凭证并限制 Console/S3 监听地址。
- 官方 zip 中没有 LICENSE/README 文件；Apache-2.0 来源见上游仓库。产品安装树只安装
  二进制。
