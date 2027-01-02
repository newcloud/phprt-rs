# phprt 使用手册

这是给使用者的手册入口。文档只描述已经实现的行为；设计模型看
[../design/README.md](../design/README.md)，改 Package recipes 的约束看
[../agents/README.md](../agents/README.md)。

## 阅读顺序

按下面顺序读，遇到需要的章节再跳到专用文档：

1. **安装 phprt**：见本页「安装 phprt」。
2. **通用操作**：[USER.md](USER.md)。命令、配置、流水线、输出、state、`--lock`、下载、宿主命令、catalog 更新、解压、全局安装都在这里。
3. **recipes 快速入门**：[RECIPES.md](RECIPES.md)。改默认版本线、加组件、升补丁、加版本线时先看这篇。
4. **PHP 专用**：[PHP.md](PHP.md)。`--configure`、扩展、FrankenPHP、xdebug、swoole、gd feature。
5. **nginx 专用**：[NGINX.md](NGINX.md)。`--modules`、第三方模块、动态模块目录和验证。
6. **GreatSQL 专用**：[GREATSQL.md](GREATSQL.md)。安装、数据目录初始化、启动和连接。
7. **PostgreSQL / PostGIS 专用**：[PGSQL.md](PGSQL.md)。安装、初始化、PostGIS 组件、功能支持和已知限制。
8. **MariaDB 专用**：[MARIADB.md](MARIADB.md)。安装、初始化、启动、连接、核心阶段限制和 feature（systemd、jemalloc、mariabackup、压缩 provider、client-zstd、rocksdb、connect、spider、mroonga）。
9. **Redis 专用**：[REDIS.md](REDIS.md)。版本线、`tls` / `jemalloc` feature、启动和 TLS。
10. **Memcached 专用**：[MEMCACHED.md](MEMCACHED.md)。内存缓存服务的源码构建、启动、协议验证和 PHP `memcached` 扩展测试。
11. **Beanstalkd 专用**：[BEANSTALKD.md](BEANSTALKD.md)。工作队列服务的安装、启动和协议验证。
12. **Kafka 专用**：[KAFKA.md](KAFKA.md)。官方二进制包的安装、Java 运行环境和 KRaft 验证。
13. **RabbitMQ 专用**：[RABBITMQ.md](RABBITMQ.md)。官方通用 Unix 二进制包安装、Erlang/OTP 运行前提、目录重定位和 PHP AMQP 验证。
14. **RustFS 专用**：[RUSTFS.md](RUSTFS.md)。官方 gnu 二进制包安装、S3/Console 启动、systemd 模板、PHP SigV4 联动和浏览器直传/清理。
15. **ClamAV 专用**：[CLAMAV.md](CLAMAV.md)。官方预编译包安装、clamd/freshclam 配置、socket API 流式扫描和 RustFS 上传联动。
16. **OCI 构建**：[OCI.md](OCI.md)。用镜像里的工具链编译，以及实例和缓存的管理。
17. **最小运行镜像**：[RUNTIME-IMAGE.md](RUNTIME-IMAGE.md)。从已安装树产出最小 OCI 镜像并用 podman / docker 运行。

`USER.md` 是通用参数的主文档。其它手册只写产品专用的命令，通用参数直接链回
`USER.md`，不重复 CLI 全文。

## 安装 phprt

Linux x86_64 可以直接用预编译包：解压后把包目录加入 `PATH`。phprt 会自动使用包里的
`packages/` 和 `bundles/`，不需要复制 `phprt.toml`。下载地址、校验和目录布局见
[仓库 README 的「预编译包」](https://github.com/newcloud/phprt-rs/blob/main/README.md#预编译包linux-x86_64)。

从源码构建：

```bash
cargo build --release
cp target/release/phprt ~/.local/bin/      # 或者直接用 ./target/release/phprt
```

需要 Linux 和 Rust（只用于编译 phprt）。编译产品还需要 gcc / g++ / make / pkg-config /
perl 等构建命令；phprt 会检测本次方案需要的命令，缺的时候一次列全，并在能识别 apt / dnf
发行版时给出安装命令（只提示，不执行）。autoconf、patchelf 这类 `source.toml` 里有源码的工具，
宿主不满足时 phprt 会自己构建到 `.phprt/build/tools/`。

不想在宿主装编译工具时，可以改用 OCI 构建环境，见 [OCI.md](OCI.md)。

从源码运行、或把 `phprt` 单独拷到别的目录时，用 `--resources <目录>`（或在 `phprt.toml`
写 `resources`）指向含 `packages/` 和 `bundles/` 的资源目录；不指定时按项目根、可执行
文件同级目录自动查找。资源解析规则见 [USER.md](USER.md)。

## 常见任务

| 任务 | 命令 | 继续看 |
| --- | --- | --- |
| 装 PHP | `phprt install php@8.5` | [USER.md](USER.md)、[PHP.md](PHP.md) |
| 装 nginx | `phprt install nginx@1.29` | [NGINX.md](NGINX.md) |
| 装 GreatSQL | `phprt install greatsql@8.4` | [GREATSQL.md](GREATSQL.md) |
| 装 PostgreSQL / PostGIS | `phprt install pgsql@18`；`phprt add pgsql@18 postgis` | [PGSQL.md](PGSQL.md) |
| 装 MariaDB | `phprt install mariadb@11.4` 或 `phprt install mariadb@12.3` | [MARIADB.md](MARIADB.md) |
| 装 Redis | `phprt install redis@8.12` | [REDIS.md](REDIS.md) |
| 装 Memcached | `phprt install memcached@1.6` | [MEMCACHED.md](MEMCACHED.md) |
| 装 Beanstalkd | `phprt install beanstalkd@1.13` | [BEANSTALKD.md](BEANSTALKD.md) |
| 装 Kafka | `phprt install kafka@4.4` | [KAFKA.md](KAFKA.md) |
| 装 RabbitMQ | `phprt install rabbitmq@4.4` | [RABBITMQ.md](RABBITMQ.md) |
| 装 RustFS | `phprt install rustfs@1.1` | [RUSTFS.md](RUSTFS.md) |
| 装 ClamAV | `phprt install clamav@1.5` | [CLAMAV.md](CLAMAV.md) |
| 加扩展 | `phprt add php@8.5 swoole` | [PHP.md](PHP.md) |
| 安装时选择扩展（写入方案） | `phprt install php@8.5 --component swoole` | [USER.md](USER.md) |
| 从默认集里只留少数组件 | `phprt install php@8.5 --disable-default-component all --component "curl,mysqli,pdo_mysql"` | [USER.md](USER.md) |
| 本次换依赖线 | `phprt install php@8.5 --dep openssl=4.0` | [RECIPES.md](RECIPES.md) |
| 开关依赖自己的 feature | `phprt install php@8.6 --component gd --dep 'jpeg=feature:[-simd]'` | [USER.md](USER.md) |
| 换依赖来源 | `phprt install greatsql@8.4 --dep 'icu=source:managed'` | [USER.md](USER.md) |
| 换组件版本线 | `phprt install php@8.2 --component swoole=version:6.0` | [RECIPES.md](RECIPES.md) |
| 升到该系列最新补丁 | `phprt update php@8.5` | [USER.md](USER.md) |
| 查可用安装目标 | `phprt available [--product php]` | [USER.md](USER.md) |
| 改 recipes 默认值 | 编辑 `bundles/product/php/php@8.5.toml` 的 `[deps]` 或顶层组件线 | [RECIPES.md](RECIPES.md) |
| 用 OCI 镜像编译 | `phprt install php@8.5 --image fedora43 --instance-name php-build` | [OCI.md](OCI.md) |
| 全局安装 | `phprt --global --prefix /usr/local/php install php@8.5 --sapi="cli"` | [USER.md](USER.md) |
| 导出重建方案 | `phprt scheme php@8.5` | [USER.md](USER.md) |
| 配置代理 | `phprt install php@8.5 --proxy http://127.0.0.1:8080` | [USER.md](USER.md) |
| 离线安装 | 先 `phprt install php@8.5 --downloads`，再 `phprt install php@8.5 --offline` | [USER.md](USER.md) |
| 查看组件状态 | `phprt show php@8.5` | [USER.md](USER.md) |

`--component`、`--dep`、`version:` 的作用范围不完全相同，尤其是会不会写进 state，
见 [RECIPES.md](RECIPES.md) 的「命令行覆盖」。

## 每篇手册负责什么

| 文档 | 内容 |
| --- | --- |
| [USER.md](USER.md) | 子命令和通用参数、`phprt.toml`、安装/更新流程、输出、state、`--lock`、下载、解压、宿主命令、catalog 更新、全局安装 |
| [RECIPES.md](RECIPES.md) | recipes 文件地图、PHP 8.5 的常见改法、命令行覆盖、加组件、升补丁、加版本线和验证 |
| [PHP.md](PHP.md) | PHP 专用：`--sapi`、`--thread-safety`、`--configure`、扩展、FrankenPHP、xdebug、swoole、gd feature |
| [NGINX.md](NGINX.md) | nginx 专用：安装、`--modules`、`lua-nginx-module`、`ngx-brotli`、动态模块目录和验证 |
| [GREATSQL.md](GREATSQL.md) | GreatSQL 专用：安装、数据目录初始化、启动和连接 |
| [PGSQL.md](PGSQL.md) | PostgreSQL / PostGIS 专用：安装、初始化和运行、PostGIS 组件、功能支持、已知限制和待确认问题 |
| [MARIADB.md](MARIADB.md) | MariaDB 专用：安装、初始化、启动、连接、核心阶段关闭项和 feature（systemd、jemalloc、mariabackup、压缩 provider、client-zstd、rocksdb、connect、spider、mroonga） |
| [REDIS.md](REDIS.md) | Redis 专用：安装、版本线、`tls` / `jemalloc` feature、启动和 TLS |
| [MEMCACHED.md](MEMCACHED.md) | Memcached 专用：源码构建、启动、协议验证、systemd 模板和 PHP `memcached` 扩展测试 |
| [BEANSTALKD.md](BEANSTALKD.md) | Beanstalkd 专用：安装、启动和协议验证 |
| [KAFKA.md](KAFKA.md) | Kafka 专用：官方二进制包安装、Java 运行环境和 KRaft 验证 |
| [RABBITMQ.md](RABBITMQ.md) | RabbitMQ 专用：官方二进制包安装、Erlang/OTP 运行前提、运行期目录隔离和 PHP AMQP 验证 |
| [RUSTFS.md](RUSTFS.md) | RustFS 专用：官方 gnu 二进制包安装、S3/Console 启动、systemd 模板、PHP SigV4 联动和浏览器直传/清理 |
| [CLAMAV.md](CLAMAV.md) | ClamAV 专用：官方预编译包安装、clamd/freshclam 配置、socket API 流式扫描和 RustFS 上传联动 |
| [OCI.md](OCI.md) | OCI 构建环境：`buildimages`、镜像缓存、实例、切换回宿主和限制 |
| [RUNTIME-IMAGE.md](RUNTIME-IMAGE.md) | 最小 OCI 运行镜像：`build`、文件清单、配置覆盖、runtime base 和 OCI tar |

返回全局索引：[../README.md](../README.md)。
