# RustFS 服务端使用与 PHP S3 联动说明

这里放 RustFS 1.1 官方 gnu 二进制包的安装后使用参考、systemd --user 模板和
PHP 纯用户态 AWS SigV4 的 S3 联动测试，不修改 phprt 的安装树。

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
| `RUSTFS_TLS_PATH` | TLS 证书目录（本次不启用） |

Console 默认路径是 `/rustfs/console/`；S3 API 和 Console 都建议只监听回环地址。
`rustfs` 运行时会写数据目录和日志目录（本次测试设置临时 `HOME` 和 `RUSTFS_VOLUMES`、
`RUSTFS_OBS_LOG_DIRECTORY`，安装树不被写入）。S3 请求默认只支持 path-style 寻址；
需要 virtual-hosted-style 时设置 `RUSTFS_SERVER_DOMAINS`。

## 文件

```text
share/
├── NOTES.md                  本文件
├── rustfs.env.example        systemd EnvironmentFile / 持久运行模板
├── rustfs.service.example    systemd --user 服务模板
├── s3-smoke.php              纯 PHP（curl + hash_hmac）AWS SigV4 S3 联动脚本
└── start-test.sh             临时 RustFS 启动、S3/Console/PHP 测试、清理和树清单校验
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

## systemd --user 模板

先将 `rustfs.env.example` 渲染到安装树外（建议 `~/.config/rustfs/rustfs.env` 或
`~/.local/share/rustfs/rustfs.env`，`chmod 600`），确保 `@DATA_DIR@`、`@LOG_DIR@`、
`@HOME_DIR@` 已存在且可写，再渲染 `rustfs.service.example` 到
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
`phprt catalog update --dry-run rustfs`（使用 Releases HTML 页面而非 API）显示
`1.1 无更新 1.1.0`。

## 未覆盖与注意事项

- gnu 预编译包要求 glibc ≥ 2.31；Fedora 43 满足，AlmaLinux 8 / RHEL 8 等 glibc 2.28
  环境不满足，需要另行选择上游 musl 变体（本次未接入）。
- 只验证单节点单盘、回环地址、HTTP（无 TLS）、默认基础 SigV4，以及 PHP 用户态
  bucket/object/list/delete 和错误凭证拒绝；未覆盖分布式多节点/多盘、KMS、
  OIDC/SSO、IAM/STS、版本控制、复制、生命周期、S3 Tables、Swift/SFTP、TLS、
  MinIO 私有格式迁移和性能调优。
- 官方原始二进制未 strip（约 722 MiB），phprt 安装期会 strip 到约 554 MiB；如果需要
  保留官方未 strip 二进制，需要 `--no-strip` 并承担约 722 MiB 体积。
- 默认 `rustfsadmin/rustfsadmin` 只用于本地开发；share 使用随机凭证且只监听回环，
  生产环境必须改强凭证并限制 Console/S3 监听地址。
- 官方 zip 中没有 LICENSE/README 文件；Apache-2.0 来源见上游仓库。产品安装树只安装
  二进制。
