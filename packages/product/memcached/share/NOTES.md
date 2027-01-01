# Memcached 服务端使用与启动测试说明

这里放 Memcached 1.6 安装后的使用参考、系统服务模板和本地启动测试脚本，不修改
phprt 的安装树。

## 安装与运行前提

```bash
phprt install memcached@1.6
```

安装树默认是 `.phprt/memcached-1.6.47/`，由 Memcached 1.6.47 源码构建：

```text
bin/memcached
include/memcached/           protocol_binary.h / xxhash.h
lib/phprt/libevent-2.1.so.7  libevent 2.1.13 运行库（$ORIGIN RPATH）
share/man/man1/memcached.1
```

libevent 由 phprt 的 `libevent@2.1` 依赖提供（本次 `2.1.13-stable`），构建时
`--disable-openssl`，不依赖宿主 libevent-dev，也不引入 OpenSSL 运行库。产品只构建
Memcached 本体，不启用 TLS、SASL、seccomp、proxy 等可选/实验功能，extstore 保持
上游默认开启。当前没有产品 feature。

确认版本：

```bash
.phprt/memcached-1.6.47/bin/memcached -V
ldd .phprt/memcached-1.6.47/bin/memcached
```

`ldd` 应显示 `libevent-2.1.so.7` 来自安装树的 `lib/phprt/`。Memcached 没有持久化
数据目录，所有缓存都在内存中；`-m` 控制内存上限（默认 64 MiB），进程退出即丢失数据。

## 文件

```text
share/
├── NOTES.md                       本文件
├── memcached.service.example      systemd --user 服务模板（@TREE@ / @LISTEN@ / @PORT@ / @MEMORY_MB@）
└── start-test.sh                  临时端口启动、文本协议 version/set/get/delete、清理
```

## 手工启动和协议验证

```bash
T=.phprt/memcached-1.6.47
"$T/bin/memcached" -l 127.0.0.1 -p 11211 -U 0 -m 64
```

- 默认前台运行，不要加 `-d`（systemd 模板也按前台 `Type=simple` 使用）；
- `-l 127.0.0.1` 只监听本机；`-U 0` 关闭 UDP；`-m 64` 限制内存；
- 如果以 root 运行，需要加 `-u <用户名>`（例如 `-u root`），否则 memcached 会拒绝启动；
- 停止用 Ctrl+C 或向进程发送 `SIGTERM`；没有需要清理的数据目录。

文本协议验证（任意 TCP 客户端均可）：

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

需要系统服务时，复制 `memcached.service.example` 到
`~/.config/systemd/user/memcached.service`，按实际路径、监听地址、端口和内存替换
占位符，再执行：

```bash
systemctl --user daemon-reload
systemctl --user enable --now memcached.service
systemctl --user status memcached.service
```

模板使用 `Type=simple`、`Restart=on-failure`，不写任何数据目录，也不安装/修改用户
已有 unit；模板只做了 `systemd-analyze verify` 验证，实际启动前按环境确认端口和权限。

## 启动测试

```bash
bash start-test.sh
```

脚本默认使用 `MEMCACHED_TREE=<repo>/.phprt/memcached-1.6.47`、临时目录
`/tmp/opencode/memcached-share-test`、监听 `127.0.0.1:11219`，可用环境变量
`MEMCACHED_TREE`、`WORK`、`LISTEN`、`PORT` 覆盖。脚本启动临时实例后用 bash
`/dev/tcp` 发文本协议：

1. `version` 断言 `VERSION 1.6.*`；
2. `set` / `get` 写入并读回 `hello-memcached`，检查 `STORED`、`VALUE`、`END`；
3. `delete` 断言 `DELETED`，再次 `get` 断言 `END`；
4. 退出时停止进程、等待端口释放并删除临时目录，输出 `MEMCACHED_SHARE_TEST_OK`。

成功输出示例：

```text
memcached 1.6.47
version=VERSION 1.6.47 key=memcached-share:smoke:2396213 value=hello-memcached set=STORED delete=DELETED
MEMCACHED_SHARE_TEST_OK
```

## PHP memcached 扩展联动

PHP 侧组件已经存在于仓库：`packages/components/php/memcached/`（扩展 3.4.0，
依赖 `libmemcached` 1.1 和 zlib 1.3，支持 `session` / `igbinary` / `msgpack` feature）。
扩展 share 的安装、session 配置和自动测试见
[`packages/components/php/memcached/share/NOTES.md`](../../../components/php/memcached/share/NOTES.md)。

## 实测结果

测试日期：2027-01-01。宿主 Fedora 43、GCC 15.3.1，`phprt install memcached@1.6
--offline` 成功：

- `phprt plan memcached@1.6` 只包含 `libevent 2.1.13 (shared)` 和
  `memcached 1.6.47`，没有 TLS/SASL/seccomp/OpenSSL 依赖；
- `memcached -V` 输出 `memcached 1.6.47`；
- `.phprt/memcached-1.6.47/bin/memcached` 的 `ldd` 中
  `libevent-2.1.so.7` 解析到安装树 `lib/phprt/`；
- `start-test.sh` 输出 `MEMCACHED_SHARE_TEST_OK`；
- 渲染 `memcached.service.example` 后在宿主 systemd 258 上执行
  `systemd-analyze verify` 退出码 0；
- `phprt catalog update --dry-run memcached` / `libevent` 分别显示 `1.6 无更新
  1.6.47`、`2.1 无更新 2.1.13`；`cargo test -p phprt-upstream` 45 个测试通过。

## 未覆盖与注意事项

- 只验证了本机回环地址、无认证、单实例、文本协议 TCP 和 `-U 0` 关闭 UDP；
  TLS、SASL、seccomp、proxy、extstore、UDP、二进制协议、多实例客户端哈希配置和
  性能/内存调优均未覆盖。
- `--static` 方案可解析为静态 libevent，但本次只实际构建验证了默认 shared 方案。
- 端口和生产部署需要按环境设置 `-l`、`-p`、`-m`、`-t` 等参数，并确保内存上限、
  文件描述符和防火墙符合实际需求；Memcached 默认无认证，不应暴露到不可信网络。
- 以 root 运行必须按 Memcached 要求传 `-u`；模板面向 systemd --user，通常不需要。
