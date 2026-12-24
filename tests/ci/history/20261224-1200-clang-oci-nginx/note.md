# Clang 首期宿主选择与 OCI 自动安装验证（2026-12-24）

本轮实现 `[compilers.gcc]` / `[compilers.clang]` 能力表、`--toolchain`、Bundle
`compiler` / `compiler_fallback`、宿主探测与 C/C++ 冒烟测试、`CC` / `CXX` 与 CMake
编译器注入、state / scheme / plan 展示。尚未实现 Clang LTO 配方、受管 LLVM 下载、
recipe 族专属版本声明与 `llvm` Strip 分组。

## 实测

用 release 二进制 + 全新本地根目录，分别选 Fedora 43 和 Debian 13 构建镜像：

```bash
./target/release/phprt --root <root> --download-dir /home/z/testphp/downloads \
  --build-dir <root>/build --parallel 8 \
  install nginx@1.31 --image <fedora43|docker.m.daocloud.io/library/debian:13> \
  --instance-name <name> --toolchain clang --no-lto --no-lto-build-environment
```

- **Fedora 43**：`fedora43` 镜像（digest `e6545c2b147a...`），实例
  `clang-nginx-fedora43`；容器内自动执行 `dnf install -y clang`（clang 21.1.8），
  6 个节点构建成功；`state.compiler` 记录 `family=clang`、`source=cli`；
  `sbin/nginx -V` 显示 `built by clang 21.1.8 (Fedora 21.1.8-6.fc43)`。
- **Debian 13**：`docker.m.daocloud.io/library/debian:13`（digest
  `bfc36aecdece...`），实例 `clang-nginx-debian13`；容器内自动执行
  `apt-get update && apt-get install -y clang`（clang 19.1.7），之后按缺失工具
  自动安装 `make perl`，6 个节点构建成功；`state.compiler` 记录 `family=clang`、
  `source=cli`；`sbin/nginx -V` 显示 `built by clang 19.1.7 (3+b1)`。
- 两个实例的构建日志均确认依赖和 nginx configure 使用 `CC=clang`；`scheme` 末尾导出
  `--toolchain clang`；已安装实例无 `--reinstall` / `--reset` 时拒绝切换编译器族。

## 注意

- 两个镜像都使用默认 Platform Bundle `fedora43` 的依赖线；只验证编译环境与 clang
  自动安装，不涉及 `debian13` Platform Bundle 的依赖版本差异。
- 这个首期没有 Clang LTO 配方：`fedora43` 默认依赖 LTO 开启，所以测试显式传
  `--no-lto --no-lto-build-environment`；缺关闭时解析期报“族 clang 没有 LTO 配方”。
