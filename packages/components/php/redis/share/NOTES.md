# PHP Redis 扩展使用与连接/会话测试说明

`redis` 是 PHP 的 Redis 客户端扩展（phpredis）。phprt 负责编译并把它装进 PHP 安装树；
是否启用 session 集成由组件 feature `session` 控制。Redis 服务端、数据目录和运行期
配置由使用者维护；这里说明如何在 PHP 里使用 `Redis` 类连接 Redis，以及如何把 PHP
session 保存到 Redis。

## 安装与确认

在 PHP 安装时选中 `redis` 组件（当前版本线 `6.4`，补丁 `6.4.0`）：

```bash
phprt install php@8.5 --component 'redis=version:6.4'
```

`redis` 6.4 支持 PHP 7.4～8.6，上面的例子用 PHP 8.5。php@8.5 的 bundle 对
`redis` 6.3/6.4 默认带 feature `session`，所以该命令会给 redis 组件追加
`--enable-redis-session` 并带入内置 `session` 组件；也可以显式写
`redis=version:6.4,feature:[session]`。组件提供 `static` / `shared` 两种模式，
默认按当前安装意图选择。

安装后用该 PHP 树确认扩展和 session 支持：

```bash
PHP=.phprt/php-8.5.14/bin/php
"$PHP" -m | grep -x redis
"$PHP" -r 'var_dump(extension_loaded("redis"), class_exists("Redis"), phpversion("redis"));'
"$PHP" --ri redis | grep -E 'Redis Version|session'
```

也可以在不使用 phprt 的 PHP 环境里使用，只要该 PHP 已加载 `redis` 扩展
（`extension_loaded("redis")` 为 true，`class_exists("Redis")` 为 true）。要使用
本章的 session 功能，该 `redis` 扩展必须以 `--enable-redis-session` 编译。

## 文件

```text
share/
├── NOTES.md                   本文件
├── php-redis-smoke.php        Redis 类连接、PING、SET/GET/DEL 示例
├── php-redis-session.php      session 写入/读回/更新并直接检查 Redis key
├── session-redis.ini.example  PHP session.save_handler/save_path 配置片段
└── test.sh                    自动启动临时 Redis 并运行上面两个脚本
```

## 使用 Redis 类连接 Redis

```php
$redis = new Redis();
$redis->connect('127.0.0.1', 6379, 2.0);
$redis->set('share:key', 'hello', ['EX' => 60]);
var_dump($redis->get('share:key'));
```

`php-redis-smoke.php` 是这个流程的可运行示例：检查扩展和 `Redis` 类，连接后
`PING`，写入一条带 60 秒过期的 JSON，校验 `GET`、`TTL` 和 `DEL`，成功输出
`PHP_REDIS_SMOKE_OK`。连接信息用环境变量传入：

```bash
PHP=.phprt/php-8.5.14/bin/php
REDIS_HOST=127.0.0.1 REDIS_PORT=6379 REDIS_DB=0 \
  "$PHP" packages/components/php/redis/share/php-redis-smoke.php
```

## 把 PHP session 保存到 Redis

在 PHP 使用的 php.ini 里配置：

```ini
session.save_handler = redis
session.save_path = "tcp://127.0.0.1:6379?database=0&prefix=PHPREDIS_SESSION:&timeout=2&read_timeout=2"
```

`session-redis.ini.example` 是带占位符的同一份片段。phprt 生成的 PHP 入口
（如 `./myphp-8.5`）会把 `PHPRC` 指向 `<tree>/etc/php.ini` 并扫描
`<tree>/etc/conf.d`，把配置写进对应 php.ini 或 conf.d 文件后通过入口运行即可；
直接调用 `.phprt/.../bin/php` 时不会自动设置 `PHPRC`，可以像测试脚本一样用
`-d` 临时传入配置。例如：

```bash
PHP=.phprt/php-8.5.14/bin/php
REDIS_HOST=127.0.0.1 REDIS_PORT=6379 REDIS_DB=0 \
  "$PHP" -d session.save_handler=redis \
  -d 'session.save_path="tcp://127.0.0.1:6379?database=0&prefix=PHPREDIS_SESSION:&timeout=2&read_timeout=2"' \
  packages/components/php/redis/share/php-redis-session.php
```

注意 PHP CLI 的 `-d` 值按 php.ini 语法解析：`session.save_path` 里带有多个查询参数
（包含 `=`）时，参数值本身要保留双引号，即写成
`-d 'session.save_path="tcp://...?database=0&..."'`；漏掉内层双引号会被截断并报
`syntax error, unexpected '='`。写进 php.ini 时同样保留值两侧的双引号。

`session.save_path` 支持 `tcp://host:port?...` 带参数，也支持简单 `host:port` 和
`unix:///path?...`。 php.ini 里常用的查询参数包括：

- `database`：选择的 Redis database，默认 0；
- `prefix`：session key 前缀，默认 `PHPREDIS_SESSION:`，最终 key 为
  `<prefix><session_id>`；
- `timeout` / `read_timeout`：连接/读取超时（秒），`read_timeout=0` 表示使用 PHP
  默认 socket 超时，README 建议生产环境显式设小值；
- `persistent`：是否使用持久连接，默认 0；
- `auth`：密码（`auth=secret`），ACL 用户名 + 密码写成 `auth[]=user&auth[]=secret`。

session 数据在 Redis 里的过期时间由 PHP 的 `session.gc_maxlifetime` 决定，写入时
使用 `SETEX` / `EXPIRE`。phpredis 还提供 session locking / compression 的
`redis.session.*` INI 选项（默认关闭）；本次测试没有覆盖它们。

`php-redis-session.php` 会先确认 `session.save_handler` 是 `redis`，用唯一 session id
写入 session 后关闭，再直接用 `Redis` 类读取 `PHPREDIS_SESSION:<id>` 确认数据已经
落到 Redis；随后用同一 session id 再 `session_start()` 两次，校验读回和更新，最后
删除测试 key。成功输出 `PHP_REDIS_SESSION_OK`。

## 端到端测试

最省事的方式是让 `test.sh` 在临时目录启动一个临时 Redis，再跑连接和 session 测试。
需要指定带 `redis` 扩展的 PHP：

```bash
PHP_BIN=/path/to/php-with-redis bash packages/components/php/redis/share/test.sh
```

测试脚本默认使用 `REDIS_TREE=<repo>/.phprt/redis-8.12.2`，临时目录
`/tmp/opencode/php-redis-share-test`，地址 `127.0.0.1`，端口 `19381`，Redis
database 0，session 前缀 `PHPREDIS_SESSION:`。可以用环境变量覆盖：

```bash
PHP_BIN=/path/to/php-with-redis \
REDIS_TREE=/abs/path/redis-8.12.2 \
WORK=/tmp/opencode/php-redis-test \
REDIS_HOST=127.0.0.1 \
REDIS_PORT=29381 \
REDIS_DB=5 \
SESSION_PREFIX=share_sess: \
bash packages/components/php/redis/share/test.sh
```

如果 Redis 已经在运行，直接指定 `REDIS_ADDR=127.0.0.1:6379`，脚本不会启动或停止
Redis：

```bash
PHP_BIN=/path/to/php-with-redis \
REDIS_ADDR=127.0.0.1:6379 \
REDIS_DB=0 \
bash packages/components/php/redis/share/test.sh
```

`test.sh` 依次运行 `php-redis-smoke.php` 和 `php-redis-session.php`；满足扩展和
`Redis` 类存在后，临时启动 Redis 时等待 `PING` 返回 `PONG`，退出时停止 Redis 并
删除临时目录。成功时最后输出 `PHP_REDIS_SHARE_TEST_OK`。

## 实测结果

测试日期：2027-01-01。环境：PHP 8.5.14 ZTS（已有 full-ext PHP 树，静态加载
redis 6.4.0，含 session 支持），Redis 8.12.2 临时实例。

`PHP_BIN=<full-ext-php> bash test.sh` 输出（省略随机后缀）：

```text
php=8.5.14 ZTS
redis_ext=6.4.0
connected=127.0.0.1:19381 db=0
set/get/del key=php-redis-share:smoke:<pid>:<nonce> ttl=60 value={"source":"php","nonce":"<nonce>"}
PHP_REDIS_SMOKE_OK
handler=redis
connected=127.0.0.1:19381 db=0 prefix=PHPREDIS_SESSION:
key=PHPREDIS_SESSION:redis<pid><nonce> read/write/resume=ok
PHP_REDIS_SESSION_OK
PHP_REDIS_SHARE_TEST_OK
```

同一脚本用 `REDIS_DB=5 SESSION_PREFIX=share_sess: REDIS_PORT=19384` 运行也通过，
`php-redis-session.php` 输出 `db=5 prefix=share_sess:` 并完成读写/恢复，确认
`save_path` 里的 `database` 和 `prefix` 参数生效。测试结束后临时 Redis 已停止，
临时目录已删除。

## 注意事项与未覆盖项

- 本次只测试了本机 Redis、无密码、默认单实例和 PHP CLI；TLS、密码/ACL `auth`、
  Redis Cluster、持久连接以及并发请求下的 session locking 没有实测。
- `session.save_path` 的 `auth`/`auth[]` 语法来自 phpredis 6.4 README，本次没有连接
  带密码的 Redis 验证；需要时按实际 Redis ACL 配置填写。
- session 键的 TTL 由 `session.gc_maxlifetime` 决定；不同 PHP 进程/服务器需要
  使用相同的 `session.save_path` 配置才能共享 session。
- `test.sh` 临时启动 Redis 时只使用临时数据目录和 `--save "" --appendonly no`，
  不会修改 Redis 安装树；设置 `REDIS_ADDR` 时只读写指定的测试 key，并在成功路径
  删除测试 key。
- 默认 `php@8.5` 安装树没有选中 `redis` 组件；如果 `PHP_BIN` 那棵树里
  `extension_loaded("redis")` 为 false，需要换用已选中 `redis` 组件的 PHP 树。
