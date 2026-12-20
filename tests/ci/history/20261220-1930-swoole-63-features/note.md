# 2026-12-20 Swoole 6.3 线 feature 化

只改 6.3 线 `packages/components/php/swoole/swoole-6.3.star`；4.8 / 5.1 / 6.0 / 6.2
保持原样。Swoole 6.3 的上游选项按能不能开发（依赖是否已有）逐个落地：

## Feature

- `nghttp2` → needs `nghttp2`，`--with-nghttp2-dir={dep:nghttp2}`；未选中时用
  swoole 随包源码，不引入外部依赖。
- `sockets` → `--enable-sockets`（PHP sockets 默认在 bundle 里）。
- `mysqlnd` → `--enable-mysqlnd`（声明 mysqlnd 模块依赖；PHP 8.5 默认编了 mysqlnd）。
- `sqlite` → needs `sqlite`，`--enable-swoole-sqlite`。
- `pgsql` → needs `libpq`，`--enable-swoole-pgsql={dep:libpq}`。
- `ssh2` → needs `libssh2`，`--with-swoole-ssh2={dep:libssh2}`（与 PHP ssh2 扩展冲突）。
- `ftp` → `--enable-swoole-ftp`（与 PHP ftp 扩展冲突；当前 PHP 默认不编 ftp）。
- `brotli` → needs `libbrotli`，`--enable-brotli`；未选中时 prepare 仍把 auto 分支
  关掉，避免探测宿主库或和 PHP brotli 扩展的同名开关互相干扰。
- `zstd` → needs `libzstd`，`--enable-zstd`。
- `iouring` → needs `liburing`，`--enable-iouring`，requires Linux。
- `uring-socket` → needs `liburing`，`--enable-iouring --enable-uring-socket`，requires Linux。
- `thread` → `--enable-swoole-thread`，requires `thread_safety=zts`。
- `coro-time` → `--enable-swoole-coro-time`。

仍保留 `ignored`：

- 调试：`asan` / `debug` / `debug-log` / `swoole-coverage` / `swoole-dev` /
  `thread-context` / `trace-log`。
- 路径类：`--with-brotli-dir` / `--with-liburing-dir`（走对应 pkg-config，不单独指定目录）。
- 缺依赖 / 专有客户端：`--with-swoole-odbc`（unixODBC）、`--with-swoole-firebird`
  （Firebird）、`--with-swoole-oracle`（Oracle）。

## 框架与依赖

- 新增 `packages/dep/liburing/`（2.15，GitHub tag `liburing-2.15`，sha256
  `8d052f2622dcb3678cbaee5ff582a87572672a6c0a56533cdda5b65cb636120a`），
  `script` 构建 `make -C src` + `make install`，shared 产物 `liburing.so` /
  `liburing-ffi.so`，static 产物 `liburing.a` / `liburing-ffi.a`。
- `src/recipe.rs`：`Requires` 增加 `thread_safety` 条件（只允许 component/product
  feature），`feature_available` 按当前产品的 `selected_thread_safety` 检查；
  `src/audit.rs` 在 feature 的 requires 文本里展示它。
- 6.3 prepare 补丁：shared phpize 下 `php-config --version` 返回数字 `80513`，
  上游 `SW_PHP_VERSION_ID` 按点分版本计算会生成错误的 `thirdparty/php805130/...`；
  补一条同时兼容点分和数字版本的 case，修复 `pgsql` 在 shared 下的源文件路径。
- 6.3 prepare 第二个补丁：static fold 时 PHP 自带的 `pdo_sqlite` 与 swoole 捆绑副本
  都链进同一可执行文件，`_pdo_sqlite_error` / `pdo_sqlite_scanner` 重复定义；给
  swoole 副本的这两个符号加 `_swoole_` / `swoole_` 前缀。
- `packages/dep/libpq/libpq.star`：静态归档已把 `libpgcommon.a` / `libpgport.a` 合进
  `libpq.a`，安装后 `sed` 去掉 `libpq.pc` 的 ` -lpgcommon -lpgport`，否则
  `pkg-config --static` 链接引用不存在的归档。
- `tests/static_plan.rs`：新增 `swoole_63_features_select_dependencies_and_thread_requires_zts`，
  覆盖各 feature 的依赖 / configure 开关，以及 thread 在 NTS 拒绝、ZTS 通过。

## 验证

- `tests/ci/history/20261220-1930-swoole-63-features/test.sh`：`ALL PASS`。
- audit（临时 root 把 php@8.5 默认线切到 6.3）：`component:swoole` 全部选项已处置，
  无 missing / stale；thread feature 在 NTS 显示不可用并给出原因。
- 真实构建：在 phprtv3 根上
  `phprt add php@8.5 'swoole=mode:shared,version:6.3,feature:[sockets,mysqlnd,sqlite,pgsql,ssh2,ftp,brotli,zstd,iouring,uring-socket,coro-time]' --force`
  成功（6.3.2 shared，39 个节点）；`php --ri swoole` 显示 `sockets => enabled`、
  `mysqlnd => enabled`、`brotli`、`zstd => 1.6.0`、`coroutine_pgsql => enabled`、
  `coroutine_sqlite => enabled`、`io_uring => enabled`、`uring_socket => enabled`、
  `SSH2 support => enabled`、`FTP support => enabled`；`ldd swoole.so` 的
  liburing / libssh2 / libpq / sqlite3 / libbrotli* / libzstd 都解析到安装树
  `lib/phprt/`，`Swoole\Coroutine\run` 烟测通过；随后 `remove php@8.5 swoole`
  干净移除产物并恢复 state。
- thread 需要 ZTS 构建：plan 验证 NTS 拒绝与 `--thread-safety zts` 接受；另在临时
  root `/tmp/opencode/zts63` 上 `phprt install php@8.5 --thread-safety zts --component
  'swoole=version:6.3,mode:shared,feature:[thread]'` 真实构建成功（PHP 8.5.14 ZTS +
  swoole 6.3.2，`php -m` 加载 `swoole`，`Swoole\Coroutine\run` 烟测通过）。
- static fold 真实构建：在临时 root `/tmp/opencode/static63` 上
  `phprt install php@8.5 --static --component 'swoole=version:6.3,feature:[sockets,mysqlnd,sqlite,pgsql,ssh2,ftp,brotli,zstd,iouring,uring-socket,coro-time]'`
  成功（PHP 8.5.14，1 个编译 + 19 个复用）；`php -m` 有 `swoole`，`--ri swoole`
  显示 `sockets` / `mysqlnd` / `brotli` / `zstd` / `coroutine_pgsql` /
  `coroutine_sqlite` / `io_uring` / `uring_socket` / `SSH2 support` / `FTP support`
  均启用，`Swoole\Coroutine\run` 烟测通过。
