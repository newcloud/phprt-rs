# PHP memcached 扩展使用与连接/会话测试说明

`memcached` 是 PHP 的 Memcached 客户端扩展（php-memcached），构建时依赖
`libmemcached`。phprt 负责编译并把它装进 PHP 安装树；Memcached 服务端、内存和
监听配置由使用者维护，服务端产品见
[`packages/product/memcached/share/NOTES.md`](../../../../product/memcached/share/NOTES.md)。

## 安装与确认

在 PHP 安装时选中 `memcached` 组件（当前版本线 `3.4`，补丁 `3.4.0`；依赖
`libmemcached` `1.1`、`zlib` `1.3`）：

```bash
phprt install php@8.5 --component memcached
```

已安装 `php@8.5` 时也可以增量加入：

```bash
phprt add php@8.5 memcached
```

当前组件 compat 覆盖 PHP 7.4～8.5；`php@8.5` bundle 默认给 `memcached` 3.4 打开
`session` feature（可以显式写 `memcached=feature:[session]`）。recipe 同时支持
`static` / `shared` 两种模式，并固定 `--disable-memcached-sasl`、启用
`--enable-memcached-json`；`igbinary` / `msgpack` 是可选 feature，默认不启用。

安装后确认：

```bash
PHP=.phprt/php-8.5.14/bin/php
"$PHP" -m | grep -x memcached
"$PHP" --ri memcached | grep -E '^(Version|libmemcached|Session support|json support)'
"$PHP" -r 'var_dump(extension_loaded("memcached"), class_exists("Memcached"), Memcached::HAVE_SESSION);'
```

本次实测的 PHP 8.5.14 树显示 `memcached 3.4.0`、`libmemcached-awesome 1.1.5`、
`Session support => yes`、`json support => yes`、`SASL support => no`。shared
构建的 `memcached.so` 链接树内 `lib/phprt/` 的 `libmemcached.so.11`、
`libmemcachedutil.so.2`、`libhashkit.so.2` 和 zlib，不需要 `LD_LIBRARY_PATH`。

## 文件

```text
share/
├── NOTES.md                    本文件
├── php-memcached-smoke.php     Memcached 类 set/get/delete 示例和测试
├── php-memcached-session.php   session 写入、读回、更新并直接检查 Memcached key
├── session-memcached.ini.example  PHP session handler 配置片段
└── test.sh                     启动临时 Memcached（或连接已有）并运行上面两个脚本
```

## Memcached 类使用

```php
$memcached = new Memcached();
$memcached->addServer('127.0.0.1', 11211);
$memcached->set('share:key', 'hello', 60);
var_dump($memcached->get('share:key'));
```

`php-memcached-smoke.php` 是完整示例：用 `addServer` 连接，`set` 写入带 60 秒过期
的 JSON，检查 `get` 值和 `getResultCode() === Memcached::RES_SUCCESS`，最后
`delete`；环境变量 `MEMCACHED_HOST` / `MEMCACHED_PORT` 控制连接。成功输出
`PHP_MEMCACHED_SMOKE_OK`。

## PHP session 保存到 Memcached

在 php.ini 或 conf.d 中配置（`session-memcached.ini.example` 是同一份片段）：

```ini
session.save_handler = memcached
session.save_path = "127.0.0.1:11211"
```

`session.save_path` 使用 Memcached 的 `host:port` 写法；不是 Redis 的
`tcp://` URL。php-memcached 默认 `memcached.sess_prefix = "memc.sess.key."`，
session key 是该前缀加 session id；默认 `memcached.sess_binary_protocol = On`，
本次实测与 Memcached 1.6.47 兼容。session 数据过期时间由 `session.gc_maxlifetime`
控制。

`php-memcached-session.php` 会检查 `session.save_handler=memcached` 和 session
支持，用唯一 session id 写入 session 并关闭，再直接用 `Memcached` 类读取
`<prefix><sid>` 确认数据落到 Memcached；之后两次 `session_start()` 验证读回和更新，
最后删除测试 key。直接调用时：

```bash
PHP=.phprt/php-8.5.14/bin/php
MEMCACHED_HOST=127.0.0.1 MEMCACHED_PORT=11211 \
  "$PHP" -d session.save_handler=memcached \
  -d 'session.save_path=127.0.0.1:11211' \
  packages/components/php/memcached/share/php-memcached-session.php
```

php.ini 的写法不需要额外给 `session.save_path` 值加双引号；用 PHP CLI `-d` 传入
带冒号的地址时按 php.ini 语法整体作为参数值即可。

## 端到端测试

```bash
PHP_BIN=/path/to/php-with-memcached bash test.sh
```

脚本要求 `PHP_BIN` 带 `memcached` 扩展和 `Memcached` 类。默认值：

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `PHP_BIN` | `php` | 带 `memcached` 扩展的 PHP |
| `MEMCACHED_ADDR` | 空 | 已有 Memcached 地址 `host:port`；设置后不启动临时服务 |
| `MEMCACHED_HOST` | `127.0.0.1` | 临时服务/连接地址 |
| `MEMCACHED_PORT` | `19382` | 临时服务/连接端口 |
| `SESSION_PREFIX` | 取 `memcached.sess_prefix` | session key 前缀 |
| `MEMCACHED_TREE` | `<repo>/.phprt/memcached-1.6.47` | Memcached 服务端安装树 |
| `WORK` | `/tmp/opencode/php-memcached-share-test` | 临时目录 |

不使用 `MEMCACHED_ADDR` 时，脚本会从 `MEMCACHED_TREE/bin/memcached` 启动临时
`-l 127.0.0.1 -p PORT -U 0 -m 64` 实例，等待端口就绪后依次运行 smoke 和 session
测试；退出时停止进程、删除临时目录。设置 `MEMCACHED_ADDR` 时只连接已有服务，不启动或
停止服务端。成功时最后输出 `PHP_MEMCACHED_SHARE_TEST_OK`。

## 实测结果

测试日期：2027-01-01。用 phprt 在隔离临时项目根重新构建 shared 模式 PHP：

```text
phprt install php@8.5 --component memcached --offline --no-refresh
```

结果：PHP 8.5.14（NTS），`memcached 3.4.0`（shared），`libmemcached-awesome 1.1.5`，
`Session support => yes`；`memcached.so` 动态库从新 PHP 树 `lib/phprt/` 解析。运行：

```bash
PHP_BIN=/tmp/opencode/php-memcached-test-root/myphp-8.5 \
  bash packages/components/php/memcached/share/test.sh
```

输出：

```text
php=8.5.14 NTS
memcached_ext=3.4.0
session_support=yes
connected=127.0.0.1:19382
key=php-memcached-share:smoke:2596914:7cadc7c1b79ea5f0 ttl=60 value={"source":"php-memcached-share","nonce":"7cadc7c1b79ea5f0"}
PHP_MEMCACHED_SMOKE_OK
handler=memcached
connected=127.0.0.1:19382 prefix=memc.sess.key.
key=memc.sess.key.memcached2596916c4f1dd2a4b299cab read/write/resume=ok
PHP_MEMCACHED_SESSION_OK
PHP_MEMCACHED_SHARE_TEST_OK
```

同一脚本也用仓库已有 full-ext PHP 8.5.14 树（静态加载 `memcached 3.4.0`，
`Session support => yes`）运行，得到相同的 `PHP_MEMCACHED_SHARE_TEST_OK`，说明
shared 和 static 两种组件加载方式都可用。

## 注意事项与未覆盖项

- 只验证了单 Memcached 实例、本机地址、无认证、默认 binary protocol，以及 `Memcached`
  基本 set/get/delete 和 session handler 写入/读回/更新/删除；未覆盖多服务器一致性
  哈希、SASL（recipe 已关闭 SASL）、TLS（Memcached 服务端本身也未启用 TLS）、
  `igbinary` / `msgpack` 序列化、持久连接、session locking 竞争和性能测试。
- PHP `memcached` 组件的 compat 目前到 8.5，不含 8.6；不要在 8.6 上假设可用。
- `session.save_path` 的地址写成 `host:port`，不能照搬 Redis 扩展的 `tcp://` URL。
- 默认 `memcached` 无认证，只应监听受信任的本机或内部网络地址。
