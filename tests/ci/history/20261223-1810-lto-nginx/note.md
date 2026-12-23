2026-12-23 18:10 任务 1：Fedora 43 默认 GCC LTO 的 nginx 构建验证

在 Fedora 43 宿主上以独立 `--root` 安装 `nginx@1.29`：
- 默认（Platform Bundle `fedora43`，`[toolchain.lto] enabled = true`）：构建成功，依赖
  pcre2 / openssl / zlib / libxcrypt 与 nginx 编译日志均带
  `-flto=auto -ffat-lto-objects`，归档命令为 `gcc-ar` / `gcc-ranlib`；中间构建产物
  的日志确认 LTO 配方生效；`sbin/nginx -V` 正常输出 OpenSSL 3.5.10。
- 同 root 执行 `install nginx@1.29 --no-lto --no-strip-build-environment`：重建成功，
  state `lto.enabled=false`；脚本校验新生成的构建日志无 `-flto`，并校验 opt 目录新增
  独立 build_id 条目，证明缓存按 LTO 身份隔离。旧 LTO 日志保留作历史。
- 未在本次手工复测：Debian 13 容器、riscv64、完整 nginx 启动/HTTP 请求（由
  `tests/lto_policy.rs` 与后续 CI 覆盖框架行为）。

日志：
- `/tmp/opencode/nginx-lto.log`（LTO 构建；临时目录，可重跑 test.sh 生成）
- `/tmp/opencode/nginx-nolto.log`（关闭 LTO 重建）
脚本见同目录 `test.sh`。
