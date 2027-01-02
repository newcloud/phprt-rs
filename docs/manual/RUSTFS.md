# RustFS 手册

这篇写 RustFS 1.1 官方 gnu 二进制产品的安装、单节点启动、PHP S3 联动、systemd
模板和验证。通用的下载、离线、代理、全局安装、输出和 `scheme` 参数见
[USER.md](USER.md)，不在这里重复。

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

## 4. systemd --user 模板

产品 share 提供：

- `rustfs.env.example`：`RUSTFS_VOLUMES`、`RUSTFS_ADDRESS`、`RUSTFS_CONSOLE_ADDRESS`、
  `RUSTFS_CONSOLE_ENABLE`、`RUSTFS_ACCESS_KEY`、`RUSTFS_SECRET_KEY`、
  `RUSTFS_OBS_LOG_DIRECTORY`、`RUSTFS_OBS_LOGGER_LEVEL`、`HOME` 等占位符；
- `rustfs.service.example`：`Type=simple`、`WorkingDirectory=@DATA_DIR@`、
  `EnvironmentFile=@ENV_FILE@`、`ExecStart=@TREE@/bin/rustfs server`、
  `Restart=on-failure`。

把 env 渲染到安装树外并 `chmod 600`，unit 复制到
`~/.config/systemd/user/rustfs.service` 后执行 `systemctl --user daemon-reload` 和
`systemctl --user enable --now rustfs.service`。phprt 安装本身不生成或写入任何
systemd unit；模板通过 `systemd-analyze verify`，本次未实际启动 systemd 服务。

## 5. 版本与更新

`source.toml` 记录 `rustfs-linux-x86_64-gnu-v1.1.0.zip` 地址和 sha256
`09ff3c593fea638645f071605716335203fc10c4fa6ee7b3855dc3be14819068`。`[upstream]`
使用 GitHub Releases Atom feed（`https://github.com/rustfs/rustfs/releases.atom`）
而不是 `api.github.com`，避免匿名 API 限流；它匹配版本 tag，再拼出 Linux x86_64
gnu zip 地址，排除 `latest` 和 `preview`/`rc` 标签。`phprt catalog update rustfs`
发现新的 `x.y.z` 稳定 tag 后写回 `source.toml`，`phprt update rustfs@1.1` 升级安装；
网络受限时可设置 `HTTPS_PROXY`（如 `http://127.0.0.1:10808`）走代理。

## 6. 注意事项与未覆盖项

- gnu 包要求 glibc ≥ 2.31；Fedora 43 满足，AlmaLinux 8 / RHEL 8 不满足，需要另行
  评估上游 musl 包（本次未加入）。
- 已实测单节点单盘、127.0.0.1 回环、HTTP（无 TLS）、PHP 纯用户态 SigV4 的
  bucket/object/list/delete、错误凭证拒绝和 Console 200。
- 未覆盖分布式多节点/多盘、TLS、KMS、OIDC/SSO、IAM/STS、版本控制、复制、生命周期、
  S3 Tables、Swift/SFTP、MinIO 私有格式迁移和性能调优；不承诺与 MinIO 所有私有行为
  兼容。
- 官方二进制未 strip 的原始大小约 722 MiB；phprt 安装期会 strip 到约 554 MiB。
  安装树只安装 `bin/rustfs`，不安装约 95 MiB 的 CPU symbol catalog。
- 默认 `rustfsadmin/rustfsadmin` 只适合本地测试；生产要使用强随机凭证、限制 S3 和
  Console 监听地址并做好数据目录权限。
