2026-12-25 17:30 Ubuntu 24.04 构建实例：chown_unmapped = "ignore"

全新实例 + TUNA 包源镜像，install nginx@1.31：
- ubuntu2404-clang（--toolchain clang --no-lto --no-lto-build-environment）PASS 110s，chown 忽略 1 次，clang 18.1.3
- ubuntu2404-gcc PASS 102s，chown 忽略 1 次，gcc 13.3.0
- debian13 PASS 98s，gcc 14.2.0；fedora43 PASS 115s，gcc 15.3.1（行为不变）
第一轮失败：apt 用 DPkg::Path 重置 PATH，不含 /usr/local/sbin，包装没生效；补写 99phprt-chown-unmapped 后通过。
