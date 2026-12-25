# amphp/ext-uv 与 libuv 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-uv.yml`、`config/pkg/lib/libuv.yml`；
源码缓存位于 `/home/z/testphp/downloads/php-uv/` 与
`/home/z/testphp/downloads/libuv/`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `uv` 0.3.1（`amphp/ext-uv`，PHP License 3.01，tag `v0.3.1`） |
| 扩展地址 | `https://github.com/amphp/ext-uv/archive/refs/tags/v0.3.1.tar.gz` |
| 扩展 sha256 | `1f9c619ccf7182d08349bdf88d3632a926e4adbcd55b8e2eb6e9f9d55d2ab64f` |
| PHP 要求 | `package.xml` 最低 PHP 8.0.0；按项目系列覆盖 PHP 8.0～8.6 |
| 依赖 | 新增 `packages/dep/libuv`，版本线 1.53，补丁 1.53.0（MIT，tag `v1.53.0`） |
| 依赖地址 | `https://github.com/libuv/libuv/archive/refs/tags/v1.53.0.tar.gz` |
| 依赖 sha256 | `279f3f67a24bb9921fe999ca6cd5e332fade8d515873ef9ba054b70e70a31d9e` |

归档根分别是 `ext-uv-0.3.1/` 与 `libuv-1.53.0/`。

## 上游源码与构建分析

- 扩展 `config.m4`：
  - `--with-uv[=DIR]` 启用扩展，`--with-uv=yes` 时优先用 `pkg-config libuv`
    （要求 >= 1.0.0），显式传目录时检查 `$DIR/include/uv.h`，再用
    `PHP_CHECK_LIBRARY(uv, uv_version, ..., [-L$DIR/$PHP_LIBDIR -lm])` 并加 `-lrt`；
  - `PHP_ADD_EXTENSION_DEP(uv, sockets, true)` 明确声明 `uv → sockets` 硬依赖；
  - 其余选项：`--enable-uv-debug` 打开调试日志并追加 `-O0 -g`，
    `--enable-dtrace` 仅 macOS，`--enable-debug` 设置 `PHP_DEBUG`；
  - 配方 configure 固定传 `--with-uv={dep:libuv}` 走显式目录分支，避免
    shared / static 两种 libuv 产物的 pkg-config 文件名差异；
  - 上游无 `prepare` 补丁：`uv` 0.3.1 的 `php_uv.c` 在 Linux + 内置 `sockets`
    时直接链接 `socket_ce`，`uv_tcp_open` / `uv_udp_open` 可接收 PHP 8 `Socket`
    对象；`uv_poll_init` 在 PHP 8 的 `Z_PARAM_RESOURCE` 只接受 stream 资源，
    这是上游既有行为，不改源码。static fold 直接复制进 PHP 源码树，模块入口
    符号与 `PHP_ADD_EXTENSION_DEP` 一致。
- 依赖 `libuv` 1.53.0：
  - CMake 工程，`LIBUV_BUILD_SHARED=ON/OFF` 控制共享库，静态库始终构建；
    `LIBUV_BUILD_TESTS` / `LIBUV_BUILD_BENCH` 关闭测试与基准；
  - 配方固定 `CMAKE_INSTALL_LIBDIR=lib`、`CMAKE_BUILD_TYPE=Release`、
    `CMAKE_POSITION_INDEPENDENT_CODE=ON`，shared / static 使用独立构建目录
    `{build}/libuv-build-{variant}`；
  - shared 变体安装 `lib/libuv.so`（及实际 `libuv.so.1`），`artifacts` 仅包含
    运行时库 `["lib/libuv.so"]`；`libuv.pc` 等非 ELF 文件不放进 shared 运行时
    部署清单，避免产品树 `deploy_libs` 对非 ELF 执行 patchelf；static 变体
    参数用 `on = ["-DLIBUV_BUILD_SHARED=OFF"]` 显式关闭共享库；
  - 公共 `artifacts` 安装 `include/uv.h`、`include/uv/*.h`、
    `lib/pkgconfig/libuv-static.pc`。
- 组件 recipe：
  - `packages/components/php/uv/uv.star`：`modes = ["static", "shared"]`、
    `needs = ["libuv", component("sockets")]`、configure
    `--with-uv={dep:libuv}`、ini `21-uv.ini`；
  - `env = {"LIBS": "-lpthread -ldl -lrt -lm"}` 让 static fold 最终链接 libuv.a
    时解析 pthread / dl / rt / m 依赖；
  - compat 0.3 覆盖 PHP 8.0～8.6（`package.xml` 最低 8.0.0），依赖约束
    `libuv = ["1.53"]`。

## 功能验证

- 烟测 `smoke.php`：`uv` 与 `sockets` 已加载、`phpversion('uv') === "0.3.1"`；
  `uv_async_init` + `uv_async_send` 回调并 close、`uv_timer` 两次触发后停止并
  close；`socket_create_pair` 的 `Socket` 对象传给 `uv_tcp_init` / `uv_tcp_open`
  后在 `uv_read_start` 收到 `socket-ok`；`stream_socket_pair` 的 stream 资源走
  `uv_poll_init` / `uv_poll_start` 收到 `poll-ok`；全程无 warning / notice。
- 上游 PHPT（57 个文件）：无 tty 的正常运行均为 54 PASS / 2 SKIP / 1 FAIL，
  仅 `800-uv_tty.phpt` 因当前 shell 无终端失败；在 pty 下单独运行该用例 PASS。
  2 个 SKIP 为 `200-ares_getaddrinfo.phpt`（`--offline` 跳过联网）与
  `800-uv_queue_work.phpt`（PHP >= 8 且非 ZTS 跳过）。
- `--ri uv`：`uv`、`Version => 0.3.1`、`libuv Version => 1.53`。
- shared：`etc/conf.d/21-uv.ini` 存在，`uv.so` 的 `libuv.so.1` 解析到产品树
  `lib/phprt/libuv.so.1`；`php -m` 包含 `uv` 与 `sockets`。
- static：无 `21-uv.ini`，`php -n -m` 包含 `uv` 与 `sockets`，`bin/php` 的 `ldd`
  不含 `libuv.so` 且无 not found，按 `-luv -lpthread -ldl -lrt -lm` 合入。
- `audit php@8.5` / `php@8.6`：`component:uv` 的 `--with-uv` 为 configure，
  `--enable-debug` / `--enable-uv-debug` / `--enable-dtrace` 为 ignored，
  `stale` 与 `features` 均为空。

## 落点

- 新增 `packages/dep/libuv/{package.toml,source.toml,libuv.star}`；
- 新增 `packages/components/php/uv/{package.toml,source.toml,uv.star}`；
- Bundle：8.0～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加
  `uv = "0.3"`，各 Bundle `[deps]` 加 `libuv = "1.53"`，full-ext
  `[default_components]` 加入 `uv = {}`；`php-full-ext@8.6` 默认 78 个扩展、
  29 个外部扩展；外部组件共 43 个；
- 测试记录 `tests/ci/history/20261225-0850-ext-uv/`，矩阵日志在
  `/tmp/opencode/uv-matrix-logs/`。
