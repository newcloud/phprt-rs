# 2027-01-02 11:15 RustFS 1.1 官方 gnu 二进制产品与 PHP S3 联动

新增 RustFS 1.1 服务端产品 `rustfs@1.1`（补丁 1.1.0），使用官方 Linux x86_64 gnu
预编译 zip，不源码构建；补齐产品 `share/` 和 PHP 纯用户态 AWS SigV4 联动测试。

## 新增/修改

- `packages/product/rustfs/`（`package.toml`、`source.toml`、`rustfs.star`、`_profile.star`）
- `bundles/product/rustfs/rustfs@1.1.toml`
- `packages/product/rustfs/share/`（`NOTES.md`、`rustfs.env.example`、
  `rustfs.service.example`、`s3-smoke.php`、`start-test.sh`）
- `docs/manual/RUSTFS.md`，并更新 `docs/manual/README.md`、`docs/README.md`
- `docs/history/completed/RUSTFS-PRODUCT.md`（原 `docs/plan/RUSTFS-PRODUCT.md` 归档）
- 本测试脚本与记录

## 实现要点

- 官方包 `rustfs-linux-x86_64-gnu-v1.1.0.zip`，zip sha256
  `09ff3c593fea638645f071605716335203fc10c4fa6ee7b3855dc3be14819068`，与官方
  `release-manifest.json` 一致；解压后包含未 strip 的 `rustfs`（756,347,224 字节）和
  symbol catalog（约 95 MB）。recipe 只复制 `bin/rustfs`，不安装 symbol catalog。
- `rustfs.star` 用 `script` + `install -m 0755 rustfs "$prefix/bin/rustfs"`；
  `_profile.star` 只有 `sh`，verify 是 `{tree}/bin/rustfs --version`，不声明 Rust/Cargo。
- `source.toml` 的 `[upstream]` 按用户要求**不使用 GitHub API**（避免匿名限流），
  改为抓 `https://github.com/rustfs/rustfs/releases.atom` 提取纯 `x.y.z` tag，
  再拼接 `releases/download/{tag}/rustfs-linux-x86_64-gnu-v{tag}.zip`；
  `preview`/`rc`/`latest` 不匹配。网络走 `HTTPS_PROXY=http://127.0.0.1:10808`。
- 产品 share：`rustfs.env.example` / `rustfs.service.example` 把数据、日志、HOME、
  凭证、S3/Console 地址全部放树外；`start-test.sh` 在树外临时目录启动 `rustfs server`，
  随机凭证、回环 S3 19400 和 Console 19401；`s3-smoke.php` 用 PHP `curl` + `hash_hmac`
  实现 AWS SigV4（不依赖 Composer/AWS SDK），验证 bucket/object Put/Get/List/Delete
  和错误 secret 被拒绝。

## 验证结果

- `phprt plan rustfs@1.1` 不含 Rust/Cargo/编译器构建工具；离线安装成功，安装树
  `.phprt/rustfs-1.1.0/` 只有 `bin/rustfs`（580,352,128 字节，phprt 安装期 strip 后，
  约 554 MiB）；`rustfs --version` 输出 `rustfs 1.1.0`；`ldd` 只依赖
  `libm`/`libc`/`libpthread`/`libdl`。
- `PHP_BIN=/usr/bin/php bash packages/product/rustfs/share/start-test.sh`：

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

- `rustfs.service.example` 渲染后通过宿主 `systemd-analyze verify`（退出码 0）。
- `HTTPS_PROXY=http://127.0.0.1:10808 phprt catalog update --dry-run rustfs` 显示
  `1.1 无更新 1.1.0`；`cargo test -p phprt-upstream` 45 个测试通过；
  `python3 scripts/check-bundles.py` 通过。
- 测试结束 RustFS 进程停止、端口释放、临时目录删除；安装树清单启动前后一致。

## 未覆盖项

- gnu 包依赖 glibc ≥ 2.31；本次只在 Fedora 43 验证，未验证 AlmaLinux/RHEL 8。
- 只测试单节点单盘、回环地址、HTTP、PHP 纯 SigV4 的基础 S3 操作；未覆盖分布式/
  多盘、TLS、KMS、OIDC/SSO、IAM/STS、版本控制、复制、生命周期、S3 Tables、
  Swift/SFTP、MinIO 私有格式迁移和性能调优。
- systemd 模板仅 `systemd-analyze verify`，未实际 `systemctl --user start`。
- `phprt` 新下载 240 MB 包在单次 240 秒窗口内未下完（本地 10808 代理/镜像都较慢），
  本次安装使用已校验 sha256 的本地下载缓存完成离线安装；source.toml 的 URL、sha256
  和 proxy 下载路径均已配置并验证可启动，但完整 240 MB 下载未在本轮跑完。
