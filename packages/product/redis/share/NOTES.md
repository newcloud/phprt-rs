# Redis 服务端使用与启动测试说明

这里放 Redis 服务端安装后的配置模板、systemd --user 启动模板和本地启动测试脚本，
用于说明安装后如何启动和连接 Redis，不修改 phprt 的安装树。

## 安装与运行前提

```bash
phprt install redis@8.12
# 或 7.4 版本线
phprt install redis@7.4
```

当前版本线 `8.12` 对应 `8.12.2`，安装树默认在 `.phprt/redis-8.12.2/`；`7.4`
对应 `7.4.12`，安装树在 `.phprt/redis-7.4.12/`。安装树包含：

```text
bin/redis-server
bin/redis-cli
bin/redis-benchmark
bin/redis-sentinel -> redis-server
bin/redis-check-rdb -> redis-server
bin/redis-check-aof -> redis-server
lib/phprt/                 随产品安装的共享库
```

产品只构建 Redis 核心服务端和命令行工具，不包含 RediSearch / RedisJSON 等模块。
当前构建默认启用 `tls` 和 `jemalloc`：实测安装树的 `redis-server` 通过
`$ORIGIN/../lib/phprt` RPATH 加载自带的 OpenSSL 和 zlib 共享库，直接运行不需要
设置 `LD_LIBRARY_PATH`。

phprt 只安装二进制，不生成 Redis 配置文件、数据目录或 systemd unit。数据目录应
放在安装树之外，避免安装树升级或重装时被替换；模板中的路径都用占位符表示。

## 文件

```text
share/
├── NOTES.md                 本说明
├── redis.conf.example       Redis 配置模板（@BIND_ADDR@ / @PORT@ / @DATA_DIR@）
├── redis.service.example    systemd --user service 模板（@TREE@ / @CONF@）
├── start-test.sh            临时配置启动、PING、SET/GET/DEL 测试
└── systemd-user-test.sh     systemd-analyze verify + 临时 transient unit 测试
```

## 配置文件与手工启动

先准备安装树外的数据目录和配置，再以前台方式启动：

```bash
TREE=$PWD/.phprt/redis-8.12.2
DATA=/abs/path/redis-data
CONF=/abs/path/redis.conf

mkdir -p "$DATA"
sed -e 's|@BIND_ADDR@|127.0.0.1|g' \
    -e 's|@PORT@|6379|g' \
    -e "s|@DATA_DIR@|$DATA|g" \
    packages/product/redis/share/redis.conf.example > "$CONF"

"$TREE/bin/redis-server" "$CONF"
```

另一个终端检查：

```bash
TREE=$PWD/.phprt/redis-8.12.2
"$TREE/bin/redis-cli" -h 127.0.0.1 -p 6379 ping
"$TREE/bin/redis-cli" -h 127.0.0.1 -p 6379 set share:key hello
"$TREE/bin/redis-cli" -h 127.0.0.1 -p 6379 get share:key
```

`redis.conf.example` 默认只监听回环地址、`protected-mode yes`、`daemonize no`、
`supervised no`，并把日志输出到标准输出。它只是本机单实例启动模板，没有配置
ACL、TLS、远程监听或持久化调优；需要远程访问或生产使用时按实际环境修改配置。

## systemd --user 启动

产品 recipe 固定 `USE_SYSTEMD=no`，所以不能使用 `Type=notify` 或
`supervised systemd`。`redis.service.example` 使用 `Type=simple`，配合
`daemonize no` 在前台运行。使用前把 `@TREE@` 换成安装树绝对路径、`@CONF@`
换成渲染后的配置绝对路径，复制到 `~/.config/systemd/user/redis.service`：

```bash
TREE=$PWD/.phprt/redis-8.12.2
CONF=/abs/path/redis.conf
TARGET="$HOME/.config/systemd/user/redis.service"

mkdir -p "$(dirname "$TARGET")"
sed -e "s|@TREE@|$TREE|g" -e "s|@CONF@|$CONF|g" \
    packages/product/redis/share/redis.service.example > "$TARGET"

systemctl --user daemon-reload
systemctl --user enable --now redis.service
systemctl --user status redis.service
journalctl --user -u redis.service
```

停止和取消自启用 `systemctl --user disable --now redis.service`。`--user` 服务只在
当前用户登录会话中运行；需要未登录也保持运行时，由使用者按实际桌面/服务器环境
决定是否执行 `loginctl enable-linger`。

## 启动测试

直接启动测试使用临时配置和临时数据目录，不写安装树，也不占用默认的 6379 端口：

```bash
bash packages/product/redis/share/start-test.sh
```

脚本默认使用 `REDIS_TREE=<repo>/.phprt/redis-8.12.2`、临时目录
`/tmp/opencode/redis-share-test`、地址 `127.0.0.1`、端口 `19379`。可以用环境变量
覆盖：

```bash
REDIS_TREE=$PWD/.phprt/redis-7.4.12 \
WORK=/tmp/opencode/redis-share-test-74 \
PORT=19382 \
bash packages/product/redis/share/start-test.sh
```

脚本执行顺序：渲染 `redis.conf.example`；后台前台模式启动 `redis-server`；
等待 `PING` 返回 `PONG`；执行 `SET ... EX 60` / `GET` / `DEL`；用
`CONFIG GET dir` 确认数据目录是临时目录；退出时停止进程并删除临时目录。成功时
最后输出 `REDIS_SHARE_TEST_OK`。

systemd --user 模板测试：

```bash
bash packages/product/redis/share/systemd-user-test.sh
```

默认临时目录 `/tmp/opencode/redis-share-systemd-test`、端口 `19380`、临时 unit 名
`redis-share-systemd-test`，可用 `WORK` / `PORT` / `UNIT` / `REDIS_TREE` 覆盖。
脚本先渲染配置和 unit 并执行 `systemd-analyze verify`，再读取模板里的 `ExecStart`
用 `systemd-run --user` 启动临时 transient unit，验证 `systemctl --user show` 的
状态和 `PING` / `SET` / `GET` / `DEL`，最后停止 unit、确认端口不再响应并删除临时
目录。它不会写入 `~/.config/systemd/user`，也不会改动已有 user unit。

## 实测结果

测试日期：2027-01-01。环境：Redis 8.12.2 / 7.4.12，systemd 258，宿主用户
systemd 会话正常运行。

`bash start-test.sh`（8.12.2）：

```text
Redis server v=8.12.2 sha=00000000:1 malloc=jemalloc-5.3.0 bits=64 build=eb407ca73af2a20
bind=127.0.0.1 port=19379 dir=/tmp/opencode/redis-share-test/data
ping=PONG set=OK get=hello-redis del=1
REDIS_SHARE_TEST_OK
```

用 `REDIS_TREE=.phprt/redis-7.4.12 WORK=/tmp/opencode/redis-share-test-74 PORT=19382`
运行同一脚本：

```text
Redis server v=7.4.12 sha=00000000:1 malloc=jemalloc-5.3.0 bits=64 build=b928f6004d101523
bind=127.0.0.1 port=19382 dir=/tmp/opencode/redis-share-test-74/data
ping=PONG set=OK get=hello-redis del=1
REDIS_SHARE_TEST_OK
```

`bash systemd-user-test.sh`：

```text
Running as unit: redis-share-systemd-test.service
Redis server v=8.12.2 sha=00000000:1 malloc=jemalloc-5.3.0 bits=64 build=eb407ca73af2a20
unit=redis-share-systemd-test active=active MainPID=<pid>
bind=127.0.0.1 port=19380 ping=PONG set=OK get=hello-systemd-user del=1
REDIS_SHARE_SYSTEMD_TEST_OK
```

测试结束后临时 redis-server 均已停止，临时目录已删除；安装树里的文件未被修改。

## 未覆盖与注意事项

- 只测试了单实例、回环地址、无密码的本地启动；远程监听、ACL/密码、TLS、复制、
  Sentinel、Cluster、AOF/RDB 恢复和 `redis-benchmark` 性能均未覆盖。
- `redis.conf.example` 的 `save` / `appendonly` 是本地参考值，不代表生产持久化
  策略；需要持久化时按实际负载调整并验证重启恢复。
- `systemd-user-test.sh` 用 `systemd-run --user` 启动临时 unit 验证模板的
  `ExecStart` 和前台运行方式，没有把 unit 安装到 `~/.config/systemd/user`；实际
  启用开机自启时仍需按上面的步骤复制 unit 并确认权限和路径。
- 如果脚本报端口已有 Redis 响应，请换一个 `PORT`，避免误连或干扰已有实例。
