# Memcached 产品（memcached）接入方案

状态：已完成（2027-01-01）。现行行为见 [manual/MEMCACHED.md](../../manual/MEMCACHED.md)、
[`packages/product/memcached/share/NOTES.md`](../../../packages/product/memcached/share/NOTES.md)
和 [`packages/components/php/memcached/share/NOTES.md`](../../../packages/components/php/memcached/share/NOTES.md)；
实测记录见 `tests/ci/history/20270101-2345-memcached-product/`。

本文件记录给 phprtv3 增加 Memcached 服务端产品 `memcached@1.6`（补丁 `1.6.47`）
及产品 `share/`、PHP `memcached` 扩展 `share/` 的方案和落地结果。落地文件：
`docs/manual/MEMCACHED.md`、`docs/manual/README.md`、`docs/README.md`、
`packages/dep/libevent/`、`packages/product/memcached/`、`bundles/product/memcached/`、
`packages/components/php/memcached/share/` 和测试记录。

## 1. 决策与目标

### 已确认的决策

- **只做 `1.6` 版本线**，当前补丁 `1.6.47`。源码包使用上游 memcached.org 的
  `memcached-1.6.47.tar.gz`，从源码构建，不依赖第三方二进制包。
- **服务端只做核心构建**：默认 extstore 保留；不启用 TLS、SASL、seccomp、proxy 等
  实验或可选功能，不把实验性选项变成默认产品行为。
- **libevent 通过 phprt dep 提供**：新增 `packages/dep/libevent/`，版本线 `2.1`
  （当前补丁 `2.1.13-stable`），由 phprt 构建并随产品放入运行库，不依赖宿主
  libevent-dev。
- **不打包或改动 PHP `memcached` 扩展本体**：仓库已有
  `packages/components/php/memcached/`（3.4.0，依赖 `libmemcached` 1.1、zlib 1.3，
  默认 PHP 8.5 bundle 带 `session` feature），本次只补它的 `share/`。
- **产品 `share/` 与扩展 `share/` 分开**：服务端分享启动/协议/服务模板；
  扩展分享 PHP `Memcached` 类和 `session` 保存到 Memcached 的测试。
- **不引入 systemd 自动安装**：产品 recipe 不生成 unit；产品 share 提供模板，
  使用者按环境复制/调整。

### 目标

- 新增 `memcached@1.6` 产品，完成 `plan`、`install`、`show`、`update`、离线安装
  和安装树布局。
- 新增 `libevent@2.1` 依赖，提供 shared / static 变体，libevent 不使用系统 OpenSSL。
- 产品 `share/start-test.sh` 用临时端口启动单实例，走文本协议 `version` /
  `set` / `get` / `delete`，退出清理进程和临时目录。
- 扩展 `share/test.sh` 默认启动临时 Memcached（或连接已有地址），运行 PHP
  `Memcached` 类读写和 session 测试。
- 文档说明安装、启动、协议、PHP 扩展安装、session 配置和未覆盖项。

### 非目标

- 不实现 Memcached TLS、SASL、seccomp、proxy、extstore 自定义配置、UDP 服务或
  多节点客户端一致性哈希配置。
- 不新增 PHP 8.6 的 memcached 兼容矩阵（现有组件 compat 为 7.4～8.5）。
- 不生成生产认证配置、systemd unit、日志轮转或性能调优参数。

## 2. 上游事实

- Memcached 1.6.47 官方源码：
  `https://memcached.org/files/memcached-1.6.47.tar.gz`；实际下载后 sha256 为
  `1a8ecf423b528147f8fb7a1ef36228e09e705ca58f8f8aa2efc09e7d43b5b13e`。
  许可证为 3-clause BSD（Danga Interactive）。
- `README.md` 列出依赖：libevent 必需；libseccomp/OpenSSL 为可选。源码 tarball
  自带预生成的 `configure`，不需要 autoconf/automake；`./configure --help` 支持
  `--with-libevent=PATH`、`--disable-docs`、`--disable-extstore`、`--enable-tls`、
  `--enable-sasl`、`--enable-seccomp` 等。
- `memcached -V` 输出版本并退出 0，可用于 profile verify；`-h` 打印用法，
  `-i` 打印许可证。
- libevent 2.1.13-stable 官方 release：
  `https://github.com/libevent/libevent/releases/download/release-2.1.13-stable/libevent-2.1.13-stable.tar.gz`；
  实际下载后 sha256 为
  `f7e9383b8c0baa81b687e5b5eecc01beefaf1b19b64151d95ed61647fe7a315c`。
  许可证为 3-clause BSD。memcached 的 configure 通过 `-levent` 和 `<event.h>`
  检测 libevent2；libevent 自身默认可选 OpenSSL，本次固定 `--disable-openssl`。

## 3. 产品与依赖形态

### `libevent` 依赖

```text
packages/dep/libevent/
├── package.toml       # kind = "dep", name = "libevent"
├── source.toml        # 2.1 线，2.1.13-stable，GitHub Releases 更新规则
└── libevent.star      # autoconf；--disable-openssl --disable-samples --disable-libevent-regress
```

- `build = autoconf(...)`，configure 传 `--prefix={prefix}`、
  `--disable-openssl`、`--disable-samples`、`--disable-libevent-regress`；
- shared 变体声明 `lib/libevent.so` 等产物，static 变体声明 `lib/libevent.a`；
  具体完整产物以实际 `make install` 结果为准；
- 不需要额外依赖；工具由 phprt 的 autoconf 流程提供。

### `memcached` 产品

```text
packages/product/memcached/
├── package.toml       # kind = "product", name = "memcached", series = "1.6"
├── source.toml        # 1.6.47，memcached.org 下载和 upstream 规则
├── memcached.star     # autoconf，--with-libevent={dep:libevent} --disable-docs
├── _profile.star      # tools = make/ar/ranlib/pkg-config/sh，verify = memcached -V
└── share/
    ├── NOTES.md
    ├── start-test.sh
    └── memcached.service.example

bundles/product/memcached/
└── memcached@1.6.toml # 无默认 feature，deps libevent = "2.1"，LTO false
```

- `package.toml` 声明 `series = "1.6"`，约束 `libevent` 的 `2.1` 线；
- `memcached.star` 用 `needs = ["libevent"]`，autoconf configure 显式传
  `--with-libevent={dep:libevent}` 和 `--disable-docs`；产物 `bin/memcached`；
- `_profile.star` 沿用 Redis/Beanstalkd 风格，运行库目录 `lib/phprt`，不生成入口，
  `audit = "none"`，verify 执行 `{tree}/bin/memcached -V`；
- `source.toml` 的 upstream 从 memcached.org 页面匹配 `memcached-1.6.x.tar.gz`；
- 当前不暴露 feature，后续若要 TLS/SASL 再单独增加 feature/依赖和测试。

### `source.toml`

- `memcached` 1.6：`https://memcached.org/files/memcached-1.6.47.tar.gz`，sha256
  `1a8ecf423b528147f8fb7a1ef36228e09e705ca58f8f8aa2efc09e7d43b5b13e`。
- `libevent` 2.1：GitHub Release 地址，sha256
  `f7e9383b8c0baa81b687e5b5eecc01beefaf1b19b64151d95ed61647fe7a315c`；
  upstream 使用 GitHub Releases API 匹配 `libevent-2.1.x-stable.tar.gz`。

## 4. Share 设计

### 产品 `share/`

- `NOTES.md`：安装命令、安装树布局、启动方式（`bin/memcached -l 127.0.0.1 -p PORT
  -U 0`）、协议验证、systemd --user 模板说明、PHP 扩展联动方式、实测结果和未覆盖项。
- `start-test.sh`：
  - 默认 `MEMCACHED_TREE=<repo>/.phprt/memcached-1.6.47`、`WORK=/tmp/opencode/memcached-share-test`、
    `LISTEN=127.0.0.1`、`PORT=11219`；
  - 启动临时后台实例（前台模式、tree 外日志），等待端口就绪；
  - 用 bash `/dev/tcp` 发文本协议：`version` 断言版本包含 `1.6.47`，
    `set share:key ...` 返回 `STORED`，`get` 返回值与长度一致并带 `END`，`delete`
    返回 `DELETED`；不依赖额外客户端包；
  - 退出时停止进程、等待端口释放、删除临时目录，输出 `MEMCACHED_SHARE_TEST_OK`。
- `memcached.service.example`：systemd --user 模板，占位符 `@TREE@`、`@LISTEN@`、
  `@PORT@`、`@MEMORY_MB@`；`Type=simple`，前台执行，`Restart=on-failure`。

### 扩展 `share/`（`packages/components/php/memcached/share/`）

- `NOTES.md`：`phprt install php@8.5 --component memcached` / `phprt add` 用法，
  3.4.0、`libmemcached` 1.1.5、`session`/`igbinary`/`msgpack` feature 说明，
  session 的 `memcached` handler/`session.save_path` 写法，实测结果和未覆盖项。
- `php-memcached-smoke.php`：`Memcached` 类 `addServer`、`set`/`get`/`delete`，
  检查 `Memcached::RES_SUCCESS` 和值一致，输出 `PHP_MEMCACHED_SMOKE_OK`。
- `php-memcached-session.php`：按 `session.save_handler=memcached` 写入/读回/更新
  session，检查 session 数据实际落到 Memcached（使用同一 handler 前缀或直接读回），
  输出 `PHP_MEMCACHED_SESSION_OK`。
- `session-memcached.ini.example`：`session.save_handler` / `session.save_path`
  配置片段。
- `test.sh`：要求 `PHP_BIN` 带 `memcached` 扩展；默认用 `MEMCACHED_TREE` 启动临时
  Memcached（端口默认 `19382`，独立临时目录，退出停止），或 `MEMCACHED_ADDR=host:port`
  连接已有实例；依次运行 smoke 和 session 脚本，清理临时目录，输出
  `PHP_MEMCACHED_SHARE_TEST_OK`。

## 5. 分阶段实施

1. **先落 plan**：新增本文件，记录上游事实、依赖和 share 范围。
2. **依赖和产品**：新增 `packages/dep/libevent/`、`packages/product/memcached/`、
   `bundles/product/memcached/memcached@1.6.toml`；下载源码并核对 sha256；实现
   autoconf 构建和镜像/依赖接线。
3. **安装验证**：宿主执行 `phprt plan memcached@1.6`、`phprt install memcached@1.6
   --offline`（使用缓存源码）、`phprt show memcached@1.6`、`memcached -V`；检查
   安装树和 `ldd`（libevent 来自产品树 `lib/phprt`）；检查 `plan` 不引入 TLS/SASL
   等未启用依赖。
4. **产品 share**：新增 `NOTES.md`、`start-test.sh`、`memcached.service.example`；
   运行 `start-test.sh` 验证协议和清理；若宿主 systemd 可用则对服务模板做
   `systemd-analyze verify`（不写入用户 unit）。
5. **扩展 share**：新增 `packages/components/php/memcached/share/` 文件；用真实
   phprt 构建的 PHP 8.5（`--component memcached`）或已验证的 full-ext 树运行
   `test.sh`，记录输出；验证 session handler 和 `Memcached` 类。
6. **文档与提交**：新增 `docs/manual/MEMCACHED.md`，更新 `docs/manual/README.md`、
   `docs/README.md`；修正计划事实并归档；把测试记录写入
   `tests/ci/history/<时间戳>-memcached-product/`；只提交 Memcached/libevent 相关文件，
   不混入工作区其它产品改动。

## 6. 验收标准

- `phprt plan memcached@1.6` 包含 `libevent 2.1.x` 和 `memcached 1.6.47`，不包含
  TLS/SASL/seccomp 相关依赖。
- `phprt install memcached@1.6 --offline` 成功，安装树为 `.phprt/memcached-1.6.47/`，
  `bin/memcached -V` 输出 1.6.47。
- `libevent` 动态库在安装树 `lib/phprt/`，`ldd` 不落宿主同名库；`--static` 构建
  路径在方案中可解析（如实际验证通过则记录）。
- 产品 share `start-test.sh` 输出 `MEMCACHED_SHARE_TEST_OK`，无残留进程/端口/临时目录；
  systemd 模板通过 `systemd-analyze verify`。
- 扩展 share `test.sh` 用带 `memcached` 扩展的 PHP 运行 smoke + session 测试，输出
  `PHP_MEMCACHED_SHARE_TEST_OK`，并覆盖 PHP 8.5 与 `session` feature。
- 文档和索引与实际命令、输出一致；`python3 scripts/check-bundles.py`、
  `cargo test -p phprt-upstream`、文档链接检查（RabbitMQ 已有的无关旧链接问题除外）
  通过。

## 7. 风险与待确认

- libevent 2.1.13-stable 的 configure 需要 autotools/环境工具；实际构建时确认
  `autoconf` 流程、`--disable-openssl` 是否彻底不依赖 OpenSSL，以及 shared/static
  产物名称。
- Memcached 默认可能带 extstore、unix socket 等；本次只验证文本 TCP 协议，不生成
  extstore 测试。
- PHP `memcached` 3.4 的 session handler 参数（`session.save_path` 格式、binary
  protocol 默认值、key 前缀）需要按 3.4.0 实测确认后再固化到测试和文档；不能照搬
  Redis 的 `tcp://` 写法。
- 现有 full-ext PHP 树可能是旧构建；若需要真实 phprt 构建验证，在隔离临时根用
  `phprt install php@8.5 --component memcached` 重新构建，避免改动仓库已有安装树。
- 当前工作区有其它产品/构建器的未提交改动，提交时必须只暂存本次相关文件。

## 8. 落地结果（2027-01-01）

- `libevent@2.1`（2.1.13-stable，`--disable-openssl`）和 `memcached@1.6`（1.6.47）
  离线安装成功；安装树 `.phprt/memcached-1.6.47/` 包含 `bin/memcached`、
  `include/memcached/*.h`、`share/man/man1/memcached.1` 和
  `lib/phprt/libevent-2.1.so.7`；`ldd` 显示 libevent 来自安装树 `lib/phprt/`，
  `memcached -V` 输出 `memcached 1.6.47`。
- `phprt plan memcached@1.6` 无 TLS/SASL/seccomp/OpenSSL 依赖；`--static` 方案解析为
  `libevent 2.1.13 (static)`；本次只实际构建验证默认 shared 方案。
- 产品 share：`start-test.sh` 通过 `MEMCACHED_SHARE_TEST_OK`；`memcached.service.example`
  通过宿主 `systemd-analyze verify`（退出码 0）。
- 扩展 share：用隔离临时根 `phprt install php@8.5 --component memcached` 重新构建
  shared PHP 8.5.14 + `memcached 3.4.0` + `libmemcached-awesome 1.1.5`（`Session
  support => yes`），`memcached.so` 依赖来自 PHP 树 `lib/phprt`；`test.sh` 输出
  `PHP_MEMCACHED_SHARE_TEST_OK`。仓库已有 full-ext 静态 PHP 树也验证同一测试通过。
- `phprt catalog update --dry-run memcached` / `libevent` 均无更新；
  `cargo test -p phprt-upstream`、`python3 scripts/check-bundles.py` 通过。
- 未覆盖项：TLS/SASL/seccomp/proxy/extstore/UDP/多实例/性能调优、实际 systemd 启动、
  static 模式实际构建。
