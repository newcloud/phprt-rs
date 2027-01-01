# GreatSQL jemalloc 运行时库使用与测试说明

这里记录 GreatSQL 8.4 通过 phprt `--runtime-lib jemalloc` 安装后，用
`LD_PRELOAD` 加载 jemalloc 的启动方式和实测结果；也包含 systemd feature
下的 `Environment=` / `EnvironmentFile=` 测试。测试脚本见
`jemalloc-runtime-test.sh`、`systemd-jemalloc-test.sh`，配置模板见
`my.cnf.example`、`mysqld.service.example`、`mysqld@.service.example`、
`mysqld.service.d-jemalloc.conf.example`、`sysconfig-mysql.example`。

```text
share/
├── NOTES.md                                本说明
├── my.cnf.example                          GreatSQL + jemalloc_profiling 的 my.cnf
├── mysqld.service.example                  systemd service 模板（@TREE@ 替换安装树）
├── mysqld@.service.example                 systemd 多实例 service 模板
├── mysqld.service.d-jemalloc.conf.example  systemd drop-in：Environment=LD_PRELOAD
├── sysconfig-mysql.example                 /etc/sysconfig/mysql 的 EnvironmentFile
├── jemalloc-runtime-test.sh                LD_PRELOAD 直接启动与 jemalloc 烟测
└── systemd-jemalloc-test.sh                systemd Environment/EnvironmentFile 测试
```

## 安装与启动

安装时把 jemalloc 作为运行时库带上：

```bash
phprt install greatsql@8.4 --runtime-lib jemalloc --parallel 8
```

当前配置下 `jemalloc` 使用 5.4 线，构建 shared 库并启用 `prof` feature，
产物复制到安装树的：

```text
.phprt/greatsql-8.4.4-5/lib/phprt/libjemalloc.so -> libjemalloc.so.2
```

`mysqld` 没有链接 jemalloc（`readelf -d bin/mysqld` 里没有 jemalloc 的
`DT_NEEDED`），必须在启动环境里预加载。例如：

```bash
LD_PRELOAD=/home/z/testphp/phprtv3/.phprt/greatsql-8.4.4-5/lib/phprt/libjemalloc.so \
  .phprt/greatsql-8.4.4-5/bin/mysqld --defaults-file=/path/to/my.cnf
```

需要实际开启 jemalloc profiling 时再设置 `MALLOC_CONF=prof:true`，并可在
my.cnf 的 `[mysqld]` 里写 `jemalloc_profiling=ON`。只用 `LD_PRELOAD` 不设
`MALLOC_CONF` 也能正常启动和跑 SQL，此时 `jemalloc_detected` 为 `OFF`；
它表示 jemalloc 的 profiling 是否可用，不代表 jemalloc 没有加载。

## 测试结果

测试环境：phprt `--parallel 8`，Clang 21.1.8，LTO（GreatSQL 自身
`-DWITH_LTO=ON`），独立 datadir、端口 33997，未改动原 3306 实例。

- 安装首次因旧 `cmake-build/CMakeCache.txt` 触发 CMake 编译器变量变化，editline
  检查失败；重试重新 configure 成功，整体约 16 分钟（`mysqld` ThinLTO 链接约
  6 分钟）。构建日志有 8461 条 `warning:`，主要为 Clang 21 的未初始化变量、
  Doxygen 参数和 `override` 等警告，未逐条分析。
- `phprt show greatsql@8.4` 显示 `runtime-lib jemalloc 5.4.0`，路径为
  `.phprt/greatsql-8.4.4-5/lib/phprt/libjemalloc.so`。
- 用 `LD_PRELOAD=.../libjemalloc.so`、`MALLOC_CONF=prof:true` 和
  `my.cnf` 里的 `jemalloc_profiling=ON` 启动：`/proc/<pid>/maps` 有 4 段
  `libjemalloc.so.2` 映射，`lsof -p <pid>` 的 `mem` 行也指向它；SQL 建库建表、
  插入和查询通过；`SHOW VARIABLES LIKE 'jemalloc%'` 返回
  `jemalloc_detected ON`、`jemalloc_profiling ON`。
- 仅 `LD_PRELOAD`、不设 `MALLOC_CONF`、my.cnf 不写 `jemalloc_profiling`：
  启动、映射和 SQL 仍正常，`jemalloc_detected OFF`、`jemalloc_profiling OFF`。
- my.cnf 写 `jemalloc_profiling=ON` 但启动环境不设 `MALLOC_CONF`：mysqld 仍能
  启动，未验证该组合下实际 profile 是否生效。

## systemd feature 与 LD_PRELOAD

`systemd` 是默认关闭的产品 feature，启用时使用宿主的 pkg-config 模块
`systemd`（Fedora / RHEL 安装 `systemd-devel`）：

```bash
phprt install greatsql@8.4 --feature rocksdb,router,systemd \
  --runtime-lib jemalloc --parallel 8
```

feature 的 `tools` 声明会运行 `pkg-config --exists systemd`；缺包时提示
`sudo dnf install systemd-devel`，不会只等到 CMake 阶段报错。

生成的 unit 和脚本在安装树内：

```text
$TREE/bin/mysqld_pre_systemd
$TREE/usr/lib/systemd/system/mysqld.service
$TREE/usr/lib/systemd/system/mysqld@.service
$TREE/usr/lib/systemd/system/mysqlrouter.service
$TREE/usr/lib/tmpfiles.d/mysql.conf
$TREE/usr/lib/tmpfiles.d/mysqlrouter.conf
```

`mysqld.service` 里有 `EnvironmentFile=-/etc/sysconfig/mysql`、
`ExecStart=$TREE/bin/mysqld $MYSQLD_OPTS`、`ExecStartPre=+$TREE/bin/mysqld_pre_systemd`，
`systemd-analyze verify` 对两个 mysqld unit 均通过。

systemd 配置里可以传 `LD_PRELOAD`：

```ini
# unit 或 drop-in
[Service]
Environment=LD_PRELOAD=/abs/path/libjemalloc.so
Environment=MALLOC_CONF=prof:true
```

或者写进 `EnvironmentFile`：

```ini
LD_PRELOAD=/abs/path/libjemalloc.so
MALLOC_CONF=prof:true
```

已用 `systemd-run --user` 分别测试 `Environment=` 和 `EnvironmentFile=` 两种方式：
`systemctl --user show` 能看到 `LD_PRELOAD`，`/proc/<pid>/maps` 含
`libjemalloc.so.2`，`SHOW VARIABLES LIKE 'jemalloc%'` 返回
`jemalloc_detected ON`、`jemalloc_profiling ON`，SQL 正常。

注意生成 unit 默认 `User=mysql`：如果安装树在 `/home/z/...`（`/home/z` 是
`drwxr-x---`），`mysql` 用户进不去；实际系统服务需要用 `mysql` 可读的安装路径，
或给路径补足目录穿越和读权限。

## 注意事项

- `my.cnf` 不能设置 `LD_PRELOAD`；必须在启动环境、systemd 的 `Environment=`
  或 `/etc/sysconfig/mysql` 之类的 `EnvironmentFile` 中传入。
- `mysqld_safe --malloc-lib` 只接受 `/usr/lib*`、`/usr/lib64*` 等系统目录，
  不接受 `.phprt/.../lib/phprt`；直接用 `bin/mysqld --defaults-file=...` 加
  `LD_PRELOAD` 可以正常启动。
- 使用 `--runtime-lib jemalloc` 时，GreatSQL recipe 不能同时把 `jemalloc`
  列在产品的 `needs` / `deps` 里，否则 phprt 会报产品已链接该依赖槽。
