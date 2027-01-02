# RustFS 手册

这篇写 RustFS 1.1 官方 gnu 二进制产品的安装、单节点启动、PHP S3 联动、浏览器直传
与上传清理、systemd 模板和验证。通用的下载、离线、代理、全局安装、输出和 `scheme`
参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install rustfs@1.1
```

当前只有 1.1 线，对应 1.1.0；安装树是 `.phprt/rustfs-1.1.0/`。RustFS 使用官方
Linux x86_64 **gnu** 预编译包
`rustfs-linux-x86_64-gnu-v1.1.0.zip`（不编译源码，不需要 Rust/Cargo），安装树只放：

```text
bin/rustfs    # phprt 安装期 strip 后约 554 MiB
```

zip 里的 `rustfs.cpu-symbol-catalog.json`（约 95 MiB）不安装。二进制动态依赖
只有 `libm`、`libc`、`libpthread`、`libdl`；上游安装脚本要求最低 **glibc 2.31**。
安装树默认没有 LICENSE 文件，许可证（Apache-2.0）来自上游仓库。

```bash
.phprt/rustfs-1.1.0/bin/rustfs --version
ldd .phprt/rustfs-1.1.0/bin/rustfs
```

## 2. 启动和验证

手工运行前台服务（数据目录和日志目录必须在安装树外）：

```bash
T=.phprt/rustfs-1.1.0
RUN=/tmp/rustfs-smoke
mkdir -p "$RUN"/{data,logs,home}
RUSTFS_VOLUMES="$RUN/data" \
RUSTFS_ADDRESS=127.0.0.1:9000 \
RUSTFS_CONSOLE_ADDRESS=127.0.0.1:9001 \
RUSTFS_CONSOLE_ENABLE=true \
RUSTFS_ACCESS_KEY=change-me-access \
RUSTFS_SECRET_KEY=change-me-secret-please \
RUSTFS_OBS_LOG_DIRECTORY="$RUN/logs/" \
RUSTFS_OBS_LOGGER_LEVEL=info \
HOME="$RUN/home" \
  "$T/bin/rustfs" server
```

S3 API 默认只支持 path-style 寻址；需要 virtual-hosted-style 时设置
`RUSTFS_SERVER_DOMAINS`。默认凭证 `rustfsadmin`/`rustfsadmin` 仅适合本地测试，
生产必须替换为足够长的随机值并限制监听地址。

产品 share 按脚本自动完成临时启动、PHP S3 测试和清理：

```bash
PHP_BIN=/path/to/php bash packages/product/rustfs/share/start-test.sh
```

脚本需要 `PHP_BIN` 带 `curl`、`hash`、`json` 扩展。默认使用
`RUSTFS_TREE=<repo>/.phprt/rustfs-1.1.0`、`WORK=/tmp/opencode/rustfs-share-test`、
`S3_PORT=19400`、`CONSOLE_PORT=19401`，可用环境变量覆盖；它在树外临时目录生成随机
凭证并启动 `rustfs server`，检查 Console `/rustfs/console/` 返回 200，
调用 `s3-smoke.php` 完成 bucket/object 创建、读回、列举、删除，再验证错误 secret
返回 403/401，停止进程并比较安装树清单；成功输出 `RUSTFS_SHARE_TEST_OK`。

## 3. PHP S3 联动

RustFS 没有对应的 PHP C 扩展；PHP 侧通过 S3 HTTP API + 用户态 AWS Signature V4
访问。产品 share 提供纯 PHP 的
[`s3-smoke.php`](../../packages/product/rustfs/share/s3-smoke.php)：

```bash
S3_ENDPOINT=http://127.0.0.1:9000 \
S3_ACCESS_KEY=your-access-key \
S3_SECRET_KEY=your-secret-key \
S3_REGION=us-east-1 \
S3_BUCKET_PREFIX=my-smoke \
  /path/to/php packages/product/rustfs/share/s3-smoke.php
```

脚本只用 `curl`、`hash_hmac` 和 `json_encode`，不依赖 Composer/AWS SDK，依次验证：
CreateBucket、PutObject、GetObject（内容比对）、ListObjects、DeleteObject、删除后再读
返回 404、DeleteBucket；成功输出 `PHP_S3_SMOKE_OK`。设置
`S3_EXPECT_AUTH_DENIED=1` 和错误 secret 时验证服务端返回 401/403 并输出
`PHP_S3_AUTH_DENIED_OK`。

应用侧也可以使用 Composer 的 `aws/aws-sdk-php`（用户态包，不属于 phprt 安装树）：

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

详细文件说明和实测输出见
[`packages/product/rustfs/share/NOTES.md`](../../packages/product/rustfs/share/NOTES.md)。

## 4. 浏览器直传、CORS 与无效上传清理

### 直传流程

浏览器直接 PUT 到 RustFS，文件内容不经过 PHP；PHP 只生成短时 presigned URL、
校验完成后的对象元数据、维护 staging 状态和清理：

```text
浏览器                         PHP 后端（参考 upload-flow.php）            RustFS
  │ 请求上传 ───────────────────→ init：生成 staging key + presigned PUT       │
  │ ← presigned PUT URL ────────┤                                              │
  │ PUT 文件体（无 Authorization）────────────────────────────────────────────→ │
  │ 通知完成 ───────────────────→ complete：HeadObject 校验存在/大小/类型     │
  │                                ├─ 不合法 → DeleteObject + rejected         │
  │                                └─ 合法 → uploaded                          │
  │ 提交表单 ───────────────────→ commit：CopyObject staging→final            │
  │                                + DeleteObject staging + committed          │
  │ 取消/删除/替换 ─────────────→ cancel / cleanup：DeleteObject staging        │
```

产品 share 提供：

- [`s3-presign.php`](../../packages/product/rustfs/share/s3-presign.php)：
  纯 PHP（`curl` + `hash_hmac`）SigV4 签名库 + CLI，支持 presigned GET/PUT URL、
  可选签名 `Content-Type` 和有效期（1..604800 秒）；
- [`upload-flow.php`](../../packages/product/rustfs/share/upload-flow.php)：
  参考后端状态机 CLI（JSON 状态文件，非生产数据库）；
- [`lifecycle.xml.example`](../../packages/product/rustfs/share/lifecycle.xml.example)：
  `staging/` 前缀对象 1 天过期 + 未完成分片上传 1 天后中止；
- [`upload-test.sh`](../../packages/product/rustfs/share/upload-test.sh)：
  直传、CORS、presigned 负向、取消/替换/过期清理联动测试。

生成 presigned URL：

```bash
S3_ENDPOINT=http://127.0.0.1:9000 \
S3_ACCESS_KEY=your-access-key \
S3_SECRET_KEY=your-secret-key \
S3_REGION=us-east-1 \
  php packages/product/rustfs/share/s3-presign.php \
    PUT my-bucket staging/demo.txt 300 text/plain
```

第 4 个参数是有效期秒数（省略默认 300），第 5 个参数是签名并发送的
`Content-Type`（省略则不签该头）。浏览器拿 URL 直接 PUT；不要把 access/secret key
发到前端。应用 PHP 可 `require_once 's3-presign.php'` 使用
`rustfs_s3_presign_url()` / `rustfs_s3_request()`。

参考状态机命令：

```bash
export S3_ENDPOINT=http://127.0.0.1:9000
export S3_ACCESS_KEY=your-access-key S3_SECRET_KEY=your-secret-key
export S3_REGION=us-east-1 S3_BUCKET=my-uploads
export UPLOAD_STATE_FILE=/tmp/opencode/rustfs-upload-state.json

php packages/product/rustfs/share/upload-flow.php setup
php packages/product/rustfs/share/upload-flow.php init \
  --user alice --form-token form-token-1 \
  --filename photo.png --content-type image/png --max-bytes 1048576
php packages/product/rustfs/share/upload-flow.php complete \
  --upload-id <id> --form-token form-token-1
php packages/product/rustfs/share/upload-flow.php commit \
  --upload-id <id> --form-token form-token-1
php packages/product/rustfs/share/upload-flow.php cancel \
  --upload-id <id> --form-token form-token-1
php packages/product/rustfs/share/upload-flow.php cleanup
```

状态转换：`initiated → uploaded → committed`；`complete` 校验失败（不存在、超过
`max_bytes`、Content-Type 不一致等）立即删除 staging 并标记 `rejected`；未提交的
staging 可被 `cancel` 删除，或超过 `expires_at` 后由 `cleanup` 删除并标记 `deleted`；
已 `committed` 的对象拒绝取消。替换文件时先上传并提交新文件，再取消旧文件。key 由
服务端生成：`staging/<user>/<upload_id>/<random>.<ext>` 和
`final/<user>/<upload_id>/<random>.<ext>`，原始文件名只作展示元数据。

`setup` 创建 bucket 并把 `lifecycle.xml.example` 写入
`PutBucketLifecycleConfiguration` 后读回确认；`RUSTFS_CORS_ALLOWED_ORIGINS` 设置实际
Web 来源（逗号分隔显式来源，见 env 模板的 `@WEB_ORIGIN@`）。浏览器取消时调用
`cancel` 立即删除，客户端崩溃/表单放弃由 `cleanup` 和 lifecycle 兜底。

### 安全边界

`upload-flow.php` 的 `complete` 只做归属/form token、状态、存在性、大小上限和
Content-Type 校验，**不判断文件内容是否安全**。真实业务应在 `complete` 与 `commit`
之间接入隔离 worker：格式白名单和真实 MIME/magic 检查、图片重编码并拒绝 SVG、
PDF/Office 主动内容检查、ClamAV/CDR、低权限无网络沙箱和资源限制；未通过不得转正，
失败对象立即删除。ClamAV 产品可用 `phprt install clamav@1.5` 安装，并按
[CLAMAV.md](CLAMAV.md) 用 `clamd` 的 `zINSTREAM` API 流式扫描 staging 对象
（`packages/product/clamav/share/clamd-scan.php`），`FOUND`/扫描错误都不能放行。
不要用 PHP 简易扩展名/魔数判断冒充 PDF/Office 安全净化，也不要
把上传目录放进可执行路径或用用户文件名拼接命令。

## 5. systemd --user 模板

产品 share 提供：

- `rustfs.env.example`：`RUSTFS_VOLUMES`、`RUSTFS_ADDRESS`、`RUSTFS_CONSOLE_ADDRESS`、
  `RUSTFS_CONSOLE_ENABLE`、`RUSTFS_ACCESS_KEY`、`RUSTFS_SECRET_KEY`、
  `RUSTFS_OBS_LOG_DIRECTORY`、`RUSTFS_OBS_LOGGER_LEVEL`、`RUSTFS_CORS_ALLOWED_ORIGINS`
  （`@WEB_ORIGIN@`）、`HOME` 等占位符；
- `rustfs.service.example`：`Type=simple`、`WorkingDirectory=@DATA_DIR@`、
  `EnvironmentFile=@ENV_FILE@`、`ExecStart=@TREE@/bin/rustfs server`、
  `Restart=on-failure`。

把 env 渲染到安装树外（并替换 `@WEB_ORIGIN@`）且 `chmod 600`，unit 复制到
`~/.config/systemd/user/rustfs.service` 后执行 `systemctl --user daemon-reload` 和
`systemctl --user enable --now rustfs.service`。phprt 安装本身不生成或写入任何
systemd unit；模板通过 `systemd-analyze verify`，本次未实际启动 systemd 服务。

## 6. 版本与更新

`source.toml` 记录 `rustfs-linux-x86_64-gnu-v1.1.0.zip` 地址和 sha256
`09ff3c593fea638645f071605716335203fc10c4fa6ee7b3855dc3be14819068`。`[upstream]`
使用 GitHub Releases Atom feed（`https://github.com/rustfs/rustfs/releases.atom`）
而不是 `api.github.com`，避免匿名 API 限流；它匹配版本 tag，再拼出 Linux x86_64
gnu zip 地址，排除 `latest` 和 `preview`/`rc` 标签。`phprt catalog update rustfs`
发现新的 `x.y.z` 稳定 tag 后写回 `source.toml`，`phprt update rustfs@1.1` 升级安装；
网络受限时可设置 `HTTPS_PROXY`（如 `http://127.0.0.1:10808`）走代理。

## 7. 注意事项与未覆盖项

- gnu 包要求 glibc ≥ 2.31；Fedora 43 满足，AlmaLinux 8 / RHEL 8 不满足，需要另行
  评估上游 musl 包（本次未加入）。
- 已实测单节点单盘、127.0.0.1 回环、HTTP（无 TLS）、PHP 纯用户态 SigV4 的
  bucket/object/list/delete、错误凭证拒绝和 Console 200；也实测了 presigned PUT/GET、
  CORS 预检、staging 生命周期配置写入/读回、元数据拒绝、取消/替换/过期清理。
- 未覆盖分布式多节点/多盘、TLS、KMS、OIDC/SSO、IAM/STS、版本控制、复制、生命周期
  按天实际到期删除、未完成分片上传实际中止、S3 Tables、Swift/SFTP、MinIO 私有格式
  迁移和性能调优；不承诺与 MinIO 所有私有行为兼容。
- 直传 share 不实现文件内容安全扫描、杀毒、CDR 或沙箱；`complete` 只做元数据校验，
  深度校验需接入隔离 worker/外部安全产品。
- 官方二进制未 strip 的原始大小约 722 MiB；phprt 安装期会 strip 到约 554 MiB。
  安装树只安装 `bin/rustfs`，不安装约 95 MiB 的 CPU symbol catalog。
- 默认 `rustfsadmin/rustfsadmin` 只适合本地测试；生产要使用强随机凭证、限制 S3 和
  Console 监听地址并做好数据目录权限。
