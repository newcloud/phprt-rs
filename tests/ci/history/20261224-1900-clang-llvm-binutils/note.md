# Clang 的 llvm binutils 组与 Strip 分组（2026-12-24，Fedora 43 宿主）

`nginx@1.31 --reset --toolchain clang --no-lto --no-lto-build-environment` 安装成功：
`nginx -V` 显示 `built by clang 21.1.8`，二进制已 strip；state 记录
`compiler.binutils=llvm`、`strip.*.tool=llvm`；openssl 等依赖的 `build.json` 环境为
`CC=clang AR=llvm-ar RANLIB=llvm-ranlib NM=llvm-nm`，Strip 工具为 `llvm`。
默认不选编译器时 `plan` 的 toolchain 无 `family`，保持原 GCC 行为。
`tests/compiler_policy.rs` 新增 Clang 档位、冲突声明和 Bundle 回退跳过的回归（11 项通过）。
