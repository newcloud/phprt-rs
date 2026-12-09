# 2026-12-10 依赖布局实现验收

实现 `DEPENDENCY-LAYOUT` 方案后的手工验收记录。`check.sh` 是只读检查脚本，
对一棵已安装树跑 RPATH / 软链完整性 / ldd。

## 验证过的产品

- `nginx@1.29`（含 lua-nginx-module dynamic 模块，`modules/*.so`）
- `php@8.5`（含 standalone `ffi` 扩展和 shared curl 链）
- `greatsql@8.4`（`self_managed = ["openssl"]`）

## product-local

```bash
phprt install nginx@1.29 --offline
./check.sh .phprt/nginx-1.29.8 lib/phprt
```

- `lib/phprt` 里除声明产物的真实文件外，还补齐了 `libpcre2-8.so.0`、`libz.so.1`、
  `libluajit-5.1.so.2` 这些 SONAME 软链；
- `sbin/nginx` 和 `modules/*.so` 的 RPATH 都是 `$ORIGIN/../lib/phprt`；
- `ldd` 清空 `LD_LIBRARY_PATH` 后所有非系统库都从 `lib/phprt` 解析。

中途发现并修掉的问题：只沿声明产物的软链取真实文件时，SONAME 软链（如
`libpcre2-8.so.0`）不在链上，`DT_NEEDED` 会静默落到系统库。现在会补同目录指向
已收集真实文件的全部软链，审计也核对“dep 提供的 SONAME 是否解析到预期目录”。

## shared-opt

在 `phprt.local.toml` 临时加 `dependency_layout = "shared-opt"` 后重装：

- `.phprt/nginx-1.29.8/lib/phprt` 被删除；
- `sbin/nginx` 与 `modules/*.so` 的 RPATH 是
  `/home/z/testphp/phprtv3/.phprt/opt/{luajit,openssl,pcre2,zlib-ng-compat}-<build_id>/lib`；
- `ldd` 从这些 opt 目录解析；
- 改回 `product-local` 后重建，`lib/phprt` 和 `$ORIGIN` RPATH 恢复。
- `dependency_layout` 在 `inputs_digest` 里，切换布局触发了 `Rebuild`，没有报
  “无需改动”。

## GreatSQL self_managed

`runtime(self_managed = ["openssl"])` 后：

- `lib/phprt` 不再有 `libssl*` / `libcrypto*`；
- `lib/private/libssl.so.3` 保留上游 `RUNPATH=$ORIGIN`，没被 patchelf 改写；
- `lib/private` 里其它 bundled 库仍被 profile 的 `lib/private/*.so*` 规则重写
  （修了 `glob_match` 不支持多个 `*` 的老问题）；
- `ldd` 里 libssl / libcrypto 从 `lib/private` 解析，libaio 从 `lib/phprt` 解析；
- `mysqld --version` 正常。

## 没测

- `shared-opt` 下的 PHP（只测了 nginx），以及 FrankenPHP 的 cgo 产物；
- 中间库自带 `DT_RPATH`（非 `DT_RUNPATH`）的截断行为；
- `--global` 模式下的两种布局。

## nginx@1.30 静态/动态补充（2026-12-10 晚）

`nginx@1.30` 的 state 记住了 `default_static = true`，所以 `install nginx@1.30`
和 `install nginx@1.30 --static` 都走静态依赖变体（pcre2 / openssl / zlib / luajit
都是 static，nginx 二进制没有非系统 `DT_NEEDED`）。

| 布局 | 命令 | 结果 |
| --- | --- | --- |
| product-local | `install nginx@1.30 --offline --reinstall` | `lib/phprt` 建为空目录；`sbin/nginx` RPATH `$ORIGIN/../lib/phprt`；没有非系统 NEEDED |
| product-local | `install nginx@1.30 --offline --static` | 判定为 UpToDate（state 已是静态），无报错 |
| shared-opt | `install nginx@1.30 --offline` | `lib/phprt` 删除；shared-opt 下清掉旧 product-local 的 `$ORIGIN/../lib/phprt`，最终无 RPATH |
| shared-opt | `install nginx@1.30 --offline --static` | 部署阶段复用，同上 |
| product-local | 改回后 `install nginx@1.30 --offline` | 重建部署，RPATH 和 `lib/phprt` 恢复 |

动态（shared dep + `modules/*.so`）的两种布局用 `nginx@1.29` 验过，见上文。


## shared-opt + PHP ZTS（2026-12-10 晚）

`dependency_layout = "shared-opt"`（写在 `phprt.local.toml`）下重装
`php@8.5`（ZTS，cli/embed/fpm，gd webp+jpeg+avif，swoole，`--static`）：

- `lib/phprt` 被删除；
- `bin/php` / `sbin/php-fpm` / `lib/libphp.so` 是静态入口，没有 RPATH（符合预期）；
- `swoole.so` 的 RPATH 是完整共享闭包的 opt 目录
  （libcurl/libidn2/libunistring/nghttp2/openssl/zlib）；
- `ldd` 里 `libz.so.1` 从 `opt/zlib-ng-compat-*/lib` 解析；
- `php -m` 正常，gd 的 JPEG/WebP/AVIF 都在。

这轮发现并修掉：

1. 审计原先把“产品级共享闭包非空”当成“每个入口都必须有 RPATH”，静态的
   `bin/php` / `libphp.so` / `php-fpm` 被误报；改成按该入口节点自己的闭包判断。
2. `swoole.so` 原来只带 build 期自己写的 `openssl` rpath；安装期改为以闭包的
   opt 目录为准，已有路径去重后追加。
3. 去掉“声明了 shared 但产物没链”的反向警告：swoole 这类 PHP 扩展只声明依赖、
   运行时用 PHP 进程里的库，`DT_NEEDED` 里看不到它们是正常形态。

## product-local 漏复制 libsharpyuv（2026-12-10 晚）

在 `php-8.5.13-backup-2026-12-10-0123` 里 `ldd libphp.so` 发现
`libsharpyuv.so.0 => /lib64/libsharpyuv.so.0`：`libwebp.so.7` 依赖它，但 webp 的
`shared.artifacts` 只声明了 `lib/libwebp.so`，所以没复制进 `lib/phprt`。

- 修 recipe：webp 的 shared 产物补上 `libwebpdemux` / `libwebpmux` / `libsharpyuv`；
- 修审计：原来只核对入口产物自己的 `DT_NEEDED`，抓不到第二层依赖；现在按 `ldd`
  解析出的整条传递链核对 dep 提供的 SONAME，漏复制会直接报错。
