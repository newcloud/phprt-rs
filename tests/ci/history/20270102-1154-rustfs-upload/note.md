# 2027-01-02 11:54 RustFS 直传、CORS 与无效上传清理 share

给 `packages/product/rustfs/share/` 增加浏览器直传 presigned PUT、staging 状态机、
取消/替换/过期清理、CORS 与生命周期模板和联动测试；不改 phprt 核心或产品安装树。

## 新增/修改

- 新增 `packages/product/rustfs/share/s3-presign.php`：纯 PHP `curl` + `hash_hmac`
  SigV4 签名库和 CLI，支持普通签名请求、presigned GET/PUT、可选签名 `Content-Type`
  和 1..604800 秒有效期。
- 新增 `packages/product/rustfs/share/upload-flow.php`：参考后端状态机 CLI
  （`setup`/`init`/`complete`/`commit`/`cancel`/`cleanup`，JSON 状态文件 + 文件锁），
  实现 staging/final key 生成、表单 token 归属校验、`HeadObject` 元数据校验、
  `CopyObject` 转正、删除 staging 和按 `expires_at` 过期清理。
- 新增 `packages/product/rustfs/share/lifecycle.xml.example`：`staging/` 前缀 1 天
  过期 + 未完成分片上传 1 天后中止。
- 新增 `packages/product/rustfs/share/upload-test.sh`：启动带
  `RUSTFS_CORS_ALLOWED_ORIGINS=http://web.test:3100` 的隔离 RustFS，覆盖 CORS 预检、
  直传 PUT、presigned 负向、元数据拒绝、取消、替换、过期清理、生命周期读回和安装树
  清单校验。
- 更新 `packages/product/rustfs/share/rustfs.env.example`：增加
  `RUSTFS_CORS_ALLOWED_ORIGINS=@WEB_ORIGIN@` 占位符说明。
- 更新 `packages/product/rustfs/share/NOTES.md`、`docs/manual/RUSTFS.md`、
  `docs/manual/README.md`、`docs/README.md`。
- 同步更新旧测试 `tests/ci/history/20270102-1115-rustfs-product/test.sh` 的环境渲染，
  替换新增的 `@WEB_ORIGIN@` 占位符；旧历史记录本身不改。
- 方案归档到 `docs/history/completed/RUSTFS-UPLOAD.md`。

## 上游行为核对

- CORS 配置来源：`crates/config/src/constants/console.rs:15-17`、
  `crates/config/README.md:60-63`、`rustfs/src/server/layer.rs:1405`；
  `RUSTFS_CORS_ALLOWED_ORIGINS` 默认为空，逗号分隔显式来源或 `*` 通配。
- Bucket CORS 与 lifecycle 由
  `rustfs/src/app/bucket_usecase/cors.rs`、
  `rustfs/src/app/bucket_usecase/lifecycle.rs:175-409` 实现。
- 实测 RustFS 1.1.0：允许来源的预检返回 `access-control-allow-origin` 与
  `access-control-allow-methods: GET, POST, PUT, DELETE, OPTIONS, HEAD`；禁止来源不返回
  allow-origin；presigned PUT 成功；篡改签名返回 400/403；过期 URL 返回 403；错误
  Content-Type 返回 403；`PutBucketLifecycleConfiguration` 接受 `lifecycle.xml.example`
  并可读回。

## 验证结果

- `php -l` 检查 `s3-presign.php`、`upload-flow.php` 通过；`bash -n upload-test.sh` 通过。
- `PHP_BIN=/usr/bin/php bash packages/product/rustfs/share/upload-test.sh`：

```text
CORS_PREFLIGHT_OK
PRESIGN_DIRECT_PUT_OK
PRESIGN_NEGATIVE_OK
VALIDATION_REJECT_OK
CANCEL_OK
REPLACE_OK
CLEANUP_OK
s3=http://127.0.0.1:19400 bucket=rustfs-upload-1798862059-8250 cors_origin=http://web.test:3100
RUSTFS_UPLOAD_TEST_OK
```

- `PHP_BIN=/usr/bin/php bash packages/product/rustfs/share/start-test.sh` 回归通过：
  `PHP_S3_SMOKE_OK`、`PHP_S3_AUTH_DENIED_OK`、`RUSTFS_SHARE_TEST_OK`。
- 渲染包含 `RUSTFS_CORS_ALLOWED_ORIGINS=http://web.test:3100` 的 `rustfs.env.example`
  与 `rustfs.service.example`，`systemd-analyze verify` 退出码 0。
- `python3 scripts/check-bundles.py` 通过。
- 新增/修改文档相对链接检查通过；全量 `python3 scripts/check-docs.py check` 仍只有
  已知旧失败 `docs/history/completed/PARENT-CONSTRAINTS.md: 链接不存在: ../../plan/STATIC-LTO.md`。
- 测试结束进程停止、端口释放、临时目录删除，安装树清单前后一致。

## 未覆盖项

- `upload-flow.php` 只做元数据校验（归属、状态、存在性、大小、Content-Type），
  不做 PDF/Office/图片内容深度检查、杀毒、CDR 或沙箱；安全边界和外部 worker 接入
  位置写在 NOTES/manual。
- 只验证 `RUSTFS_CORS_ALLOWED_ORIGINS` 全局 CORS，未单独测试 bucket 级 PutBucketCors
  的行为矩阵。
- 生命周期只验证配置写入/读回，未等待按天实际过期删除，也未实际创建/中止未完成
  分片上传；过期清理用 `upload-flow.php cleanup` 按 `expires_at` 验证。
- 仅测试 presigned PUT/GET，不覆盖 presigned POST policy、分片上传客户端、TLS 或
  生产数据库状态机。
