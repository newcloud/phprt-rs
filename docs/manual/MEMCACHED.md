# Memcached 手册

这篇写 Memcached 服务端产品的安装、启动、协议验证、systemd --user 模板和 PHP
`memcached` 扩展联动。通用的下载、离线、代理、全局安装、输出和 `scheme` 参数见
[USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install memcached@1.6
```

当前只有 1.6 线，对应 1.6.47；安装树是 `.phprt/memcached-1.6.47/`。Memcached 从
官方源码 `memcached-1.6.47.tar.gz` 构建，构建期依赖由 phprt 管理的
`libevent@2.1`（当前 2.1.13-stable，构建时关闭 OpenSSL 支持），不需要宿主
libevent-dev。安装树包含：

```text
bin/memcached
include/memcached/           protocol_binary.h / xxhash.h
lib/phprt/libevent-2.1.so.7  运行库（$ORIGIN RPATH）
share/man/man1/memcached.1
```

当前产品不暴露 feature，只构建 Memcached 本体：不启用 TLS、SASL、seccomp、proxy，
extstore 保持上游默认开启。确认安装：

```bash
.phprt/memcached-1.6.47/bin/memcached -V
ldd .phprt/memcached-1.6.47/bin/memcached
```

`ldd` 中 `libevent-2.1.so.7` 应来自安装树 `lib/phprt/`。Memcached 没有持久化数据
目录，缓存只在内存中。

## 2. 启动与协议验证

手工前台启动：

```bash
T=.phprt/memcached-1.6.47
"$T/bin/memcached" -l 127.0.0.1 -p 11211 -U 0 -m 64
```

- `-l`、`-p` 指定监听地址和端口，`-U 0` 关闭 UDP，`-m` 限制内存（MiB）；
- 前台运行，停止用 Ctrl+C 或 `SIGTERM`；
- 以 root 运行需要按 Memcached 要求额外传 `-u <用户名>`。

文本协议简单验证（任意 TCP 客户端）：

```text
version
VERSION 1.6.47
set smoke:key 0 60 5
hello
STORED
get smoke:key
VALUE smoke:key 0 5
hello
END
delete smoke:key
DELETED
```

## 3. share 测试脚本

产品 share 位于
[`packages/product/memcached/share/`](../../packages/product/memcached/share/NOTES.md)：

```bash
bash packages/product/memcached/share/start-test.sh
```

脚本默认使用 `MEMCACHED_TREE=<repo>/.phprt/memcached-1.6.47`、临时目录
`/tmp/opencode/memcached-share-test`、地址 `127.0.0.1:11219`，启动临时实例，用 bash
`/dev/tcp` 发文本协议验证 `version`、`set`、`get`、`delete` 和删除后 `get` 返回
`END`，退出时停止进程、删除临时目录。成功后输出 `MEMCACHED_SHARE_TEST_OK`。
可用环境变量 `MEMCACHED_TREE`、`WORK`、`LISTEN`、`PORT` 覆盖。

PHP `memcached` 扩展 share 位于
[`packages/components/php/memcached/share/`](../../packages/components/php/memcached/share/NOTES.md)：

```bash
PHP_BIN=/path/to/php-with-memcached \
bash packages/components/php/memcached/share/test.sh
```

脚本默认用 `MEMCACHED_TREE` 启动临时 Memcached（默认端口 19382），或设置
`MEMCACHED_ADDR=host:port` 连接已有实例；依次运行 `Memcached` 类读写和
`session.save_handler=memcached` 的 session 写入/读回/更新测试，成功输出
`PHP_MEMCACHED_SHARE_TEST_OK`。PHP 扩展安装与配置见 PHP 手册或
[组件 NOTES](../../packages/components/php/memcached/share/NOTES.md)。

## 4. systemd --user 模板

[`packages/product/memcached/share/memcached.service.example`](../../packages/product/memcached/share/memcached.service.example)
提供 `Type=simple` 的前台服务模板，占位符 `@TREE@`、`@LISTEN@`、`@PORT@`、
`@MEMORY_MB@`；复制到 `~/.config/systemd/user/memcached.service` 前替换占位符，
再执行 `systemctl --user daemon-reload` 和 `systemctl --user enable --now memcached.service`。
phprt 安装本身不生成或写入任何 systemd unit；模板通过 `systemd-analyze verify`，
本次未在宿主实际 `systemctl --user start`。

## 5. 版本与更新

`source.toml` 从 `https://memcached.org/` 匹配 `memcached-1.6.x.tar.gz` 并记录
sha256；`phprt catalog update memcached` 可发现 1.6.x 新补丁，`phprt update
memcached@1.6` 升级安装。`libevent` 依赖也有独立的 `source.toml`，通过 GitHub
Releases 更新 2.1.x 稳定补丁。升级补丁不会改动运行中进程的内存数据。

## 6. 注意事项与未覆盖项

- Memcached 默认无认证；生产必须限制监听地址、网络访问和防火墙，本次只验证
  127.0.0.1 回环地址。Memcached 不做持久化，重启或进程退出数据丢失。
- 已实测默认 shared 构建、产品 `start-test.sh`、systemd 模板 `systemd-analyze
  verify`、PHP `memcached 3.4.0` 的 shared/static 加载以及 `Memcached` 类和 session
  基础读写/更新。
- 未覆盖 TLS、SASL、seccomp、proxy、extstore、UDP、二进制协议、多实例客户端哈希、
  `igbinary`/`msgpack` 序列化、session locking 竞争、性能和内存调优；`--static`
  只验证了方案可解析，未实际构建。
