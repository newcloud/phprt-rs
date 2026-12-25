2026-12-25 15:00 编译器族选择统一（阶段一）+ install-tools / dep-tool toolchain 的干净 OCI 验证

每个组合新建实例（干净镜像，无 gcc / g++ / patchelf），默认 LTO（不加 --no-lto）：

| 组合 | 自动装包 | state.compiler | LTO（product / build_environment） | 结果 |
| --- | --- | --- | --- | --- |
| Debian 13 php@8.5 | gcc g++ binutils；cmake m4 make perl pkg-config | gcc | false / true | 成功，php -v 正常 |
| Debian 13 nginx@1.29 | gcc g++ binutils；make perl | gcc | true / true | 成功，nginx -v 正常 |
| Fedora 43 php@8.5 | gcc gcc-c++ binutils；cmake m4 perl | gcc | false / true | 成功，php -m 含 curl / openssl |
| Fedora 43 nginx@1.29 | gcc gcc-c++ binutils；perl | gcc | true / true | 成功 |
| Fedora 43 nginx@1.29 --platform-bundle fedora43clang | clang llvm；perl | clang | true / true | 成功，.comment 为 clang 21.1.8 |

编译器在 LTO 激活之前装好（第一行装包），修复前这里报「探测编译器 gcc 失败；本次不能启用 LTO」。
g++ 由编译器族 gcc 的 cxx 命令带入；patchelf 0.19.3 从 packages/tools 自建。
