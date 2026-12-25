# 构建期运行时库隔离验收记录

日期：2026-12-25
方案：`docs/history/completed/构建期运行时库隔离.md`（原 `docs/plan/`，已完成）
测试项目根：`/tmp/opencode/ldpath/`；共享 `opt`：`/home/z/testphp/ldpath-opt`；
各场景构建目录：`/home/z/testphp/ldpath-build/sN`；下载缓存：`/home/z/testphp/downloads`；
OCI 场景的 internal：`/home/z/testphp/ldpath-internal/sN`。

脚本入口：`test.sh [greatsql|3|4|5|6|7|8 ...]`，各场景脚本 `sN.sh`。

## 日志约定

- 本目录（`tests/ci/history/20261225-0944-build-rpath/`）只保留本文档和测试脚本，
  **不保存构建日志或采样文件**。
- 脚本默认把日志写到 `/tmp/opencode/ldpath/logs`（可用 `LOG_DIR` 覆盖）；phprt 每个
  节点的完整日志在 `/home/z/testphp/ldpath-build/sN/logs/`。
- 本次验收结束后已删除 CI 目录里的日志；下面只保留结果结论。

## 结果（全部 PASS）

- 场景 1：GreatSQL 8.4，OCI Debian 13（实例 `gh-greatsql-debian13`）：PASS。
  - 12 个节点全量重建；CMake configure 中三个 `CMAKE_*_LINKER_FLAGS` 保留 recipe
    原有 `libaio` `-L/-Wl,-rpath` 并追加构建期 rpath（含 icu/libaio/libcurl/libidn2/
    libunistring/ncurses/nghttp2/openssl/zlib/zstd 闭包目录）。
  - 构建日志 `no version information available` 计数为 0；安装树（含 `lib/private`、
    `lib/plugin`）无指向本次 opt 的绝对 rpath；`mysqld --version`、`ldd` 解析路径、
    初始化数据目录、启动、`SELECT VERSION()`、建库建表读写、正常关闭全部通过。
  - 构建子进程采样未出现含本次 opt/树路径的 `LD_LIBRARY_PATH`。
  - 备注：复用了已有实例工具缓存；重复测试请使用新 root（或先处理实例容器工作目录），
    删除并重建同一 root 后直接重跑会被实例工作目录校验拒绝。
- 场景 2：GreatSQL 8.4，OCI Fedora 43（实例 `gh-greatsql-fedora43`）：PASS。
  - 同样全量重建并通过：`no version information available` 计数 0；安装树无 opt
    绝对 rpath；`mysqld` 初始化/启动/SQL 读写/正常关闭通过；子进程无本次 opt 路径的
    `LD_LIBRARY_PATH`。
- 场景 3：PHP 8.5 CLI，product-local，shared curl/openssl：PASS。
  - `php -m` 含 curl / openssl；`env -i bin/php -r 'curl_version()'` = 8.24.0；整树
    移动后仍运行；`php-config --ldflags` 已记录（按方案 §7 第 3 条，含 opt 绝对
    rpath，只记录不处理）。
  - 安装树全部非软链 ELF 无指向 opt 的绝对 rpath；入口 RPATH=`$ORIGIN/../lib/phprt`；
    dep libcurl 的 RPATH 含 nghttp2/libidn2/libunistring/openssl/zlib 闭包目录，
    `env -u LD_LIBRARY_PATH ldd` 无 not found。
  - `phprt add php@8.5 'ffi=mode:shared'` 使用安装树的 phpize 构建 shared 扩展成功并
    加载；构建子进程无本次 opt 路径的 `LD_LIBRARY_PATH`。
- 场景 4：PHP 8.6.1 ZTS + embed，shared-opt：PASS。
  - `bin/php` 与 `lib/libphp.so` 的 RPATH 均指向 `/home/z/testphp/ldpath-opt/...`；
    `php -m` 含 curl/openssl；ZTS enabled；不生成 `lib/phprt`；子进程无本次 opt 路径的
    `LD_LIBRARY_PATH`。
- 场景 5：PHP 8.5 `--static`：PASS。
  - `php -m` 含 curl/openssl；`env -i bin/php` 输出 `8.5.14 8.24.0`；`bin/php` 无指向
    opt 的 rpath、`ldd` 不依赖 opt 里的库且无 not found；子进程无本次 opt 路径的
    `LD_LIBRARY_PATH`。
- 场景 6：nginx 1.29 默认 bundle（含 xcrypt）：PASS。
  - `nginx -V` 正常且 configure arguments 含 libxcrypt rpath；`env -i nginx -t` 使用
    高端口测试配置通过（非 root 不能绑默认 80）；未动态依赖宿主 `libcrypt.so`；
    `ldd` 无 not found；子进程无本次 opt 路径的 `LD_LIBRARY_PATH`。
- 场景 7：FrankenPHP 1.14 + 场景 4 的 PHP 8.6.1 ZTS 树：PASS。
  - `frankenphp version` 正常；`frankenphp php-cli -r '...'` 为 `8.6.1 ZTS`；`ldd`
    无 not found；子进程采样未出现含 opt 路径的 `LD_LIBRARY_PATH`。
  - 备注：新构建目录首次构建 Go 工具时，既有的工具 Build Environment Strip 在 Go
    源码自带 riscv64 ELF 测试夹具上失败（宿主 `/usr/bin/strip` 不识别该文件格式，与
    本方案无关）；脚本改用 `--no-strip-build-environment` 通过。
- 场景 8：全局安装（`--global --prefix /tmp/opencode/ldpath/g`，同场景 3 配置）：
  PASS。
  - 全局 prefix 下 `php -m` 含 curl/openssl；`env -i` curl 版本=8.24.0；入口
    RPATH=`$ORIGIN/../lib/phprt`；整树移动后仍运行；全局 `add 'ffi=mode:shared'` 成功
    并加载；`php-config --ldflags` 含 opt 绝对 rpath（只记录）；子进程无本次 opt 路径
    的 `LD_LIBRARY_PATH`。

## 其它检查

- `cargo test --bin phprt`：521 passed。
- `python3 scripts/check-bundles.py`：通过。
- `python3 scripts/check-docs.py check`：仅剩已知无关报错
  `PARENT-CONSTRAINTS.md` 指向不存在的 `plan/STATIC-LTO.md`。
- 按方案 §7 第 3 条记录的项：`php-config --ldflags` 带出 opt 绝对 rpath，本方案不处理。
