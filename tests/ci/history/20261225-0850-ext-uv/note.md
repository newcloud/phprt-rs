2026-12-25 C3 第七项：接入 amphp/ext-uv 0.3.1 与树内 libuv 1.53.0。

源码分析与实现：
- 扩展来源 `https://github.com/amphp/ext-uv/archive/refs/tags/v0.3.1.tar.gz`，
  sha256 `1f9c619ccf7182d08349bdf88d3632a926e4adbcd55b8e2eb6e9f9d55d2ab64f`；
  PHP License 3.01，`package.xml` 最低 PHP 8.0.0；缓存
  `/home/z/testphp/downloads/php-uv/v0.3.1.tar.gz`。
- 依赖来源 `https://github.com/libuv/libuv/archive/refs/tags/v1.53.0.tar.gz`，
  sha256 `279f3f67a24bb9921fe999ca6cd5e332fade8d515873ef9ba054b70e70a31d9e`；
  MIT；缓存 `/home/z/testphp/downloads/libuv/v1.53.0.tar.gz`。
- `packages/dep/libuv/`：CMake 构建（`LIBUV_BUILD_SHARED=ON/OFF`，关闭 tests /
  bench，`CMAKE_POSITION_INDEPENDENT_CODE=ON`，`CMAKE_INSTALL_LIBDIR=lib`），
  shared / static 各用独立构建目录 `libuv-build-{variant}`；shared 运行时
  artifacts 只写 `lib/libuv.so`，公共 artifacts 写头文件与
  `lib/pkgconfig/libuv-static.pc`；static 变体用
  `on = ["-DLIBUV_BUILD_SHARED=OFF"]`。
- `packages/components/php/uv/`：
  `modes = ["static", "shared"]`、`needs = ["libuv", component("sockets")]`、
  configure `--with-uv={dep:libuv}`（显式目录分支，避免 libuv.pc /
  libuv-static.pc 差异）、`env = {"LIBS": "-lpthread -ldl -lrt -lm"}`、
  ini `21-uv.ini`、compat 0.3 = PHP 8.0～8.6，依赖约束 `libuv = ["1.53"]`。
  - 上游 `PHP_ADD_EXTENSION_DEP(uv, sockets, true)` 对应硬依赖 `sockets`；
  - Linux/PHP 8.6/静态折叠下无 prepare 补丁：`php_uv.c` 直接使用 `socket_ce`，
    `uv_tcp_open` / `uv_udp_open` 接收 PHP 8 `Socket` 对象；
  - `uv_poll_init` 在 PHP 8 的 `Z_PARAM_RESOURCE` 只接收 stream 资源（如
    `stream_socket_pair` / `stream_socket_server`），不接受 `Socket` 对象；
    这是上游 0.3.1 既有行为，不额外打补丁。

验证结果：
- 最小矩阵 `test.sh`：8.0、8.1、8.2、8.3、8.4、8.5、8.6 各 shared + `--static`，
  14/14 通过（日志 `/tmp/opencode/uv-matrix-logs/`，矩阵输出
  `/tmp/opencode/uv-logs/matrix-run3.out`）。
  - 烟测 `smoke.php`：`uv` / `sockets` 已加载、`phpversion('uv') === "0.3.1"`；
    `uv_async` 回调输出、`uv_timer` 触发两次后停止、`socket_create_pair` 的
    `Socket` 经 `uv_tcp_open` + `uv_read_start` 收到 `socket-ok`、
    `stream_socket_pair` 经 `uv_poll_init` / `uv_poll_start` 收到 `poll-ok`，
    无 warning / notice。
  - 上游 57 个 PHPT：每系列、每种模式均 54 PASS / 2 SKIP / 1 环境失败
    （`800-uv_tty.phpt` 需 tty；在 pty 下单独运行 PASS）；跳过项为
    `200-ares_getaddrinfo.phpt`（`--offline`）与 `800-uv_queue_work.phpt`
    （PHP >= 8 非 ZTS）。
  - shared：`etc/conf.d/21-uv.ini` 存在，`uv.so` 的 `libuv.so.1` 解析到产品树
    `lib/phprt/libuv.so.1`；`php -m` 有 `uv` 与 `sockets`。
  - static：无 `21-uv.ini`，`php -n -m` 有 `uv` 与 `sockets`，`bin/php` 不动态
    链接 `libuv.so`；`--ri uv` 显示 `Version => 0.3.1`、`libuv Version => 1.53`。
  - 8.5 / 8.6 `audit`：`component:uv` 的 `--with-uv` 为 configure，
    `--enable-debug` / `--enable-uv-debug` / `--enable-dtrace` 为 ignored，
    `stale` 与 `features` 均为空。
- 未测 / 边界：未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；没有运行
  `cargo test`，未恢复已删除的集成测试；C2 完整矩阵继续暂停。
