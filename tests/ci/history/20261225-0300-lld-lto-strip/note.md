# lld 与 LTO 静态库 strip（2026-12-24）

全新构建实例里 `install nginx@1.31 --linker lld`，包源走 TUNA 镜像，容器自动装 `lld`：

| 用例 | 结果 |
| --- | --- |
| Fedora 43，`--toolchain clang --lto --lto-build-environment` | 通过：`Linker: LLD 21.1.8`；静态库 `libcrypt.a` 保留 `.llvm.lto`、无调试信息 |
| Debian 13，同上 | 通过：`Linker: Debian LLD 19.1.7`；同上 |
| Fedora 43，`--toolchain gcc --no-lto --no-lto-build-environment` | 通过：`Linker: LLD 21.1.8` |
| GCC + lld + `--lto` | 解析期报“只允许 Linker system / bfd / mold” |

过程中发现并修复：

- nginx 的 configure 不读 `LDFLAGS`，最终链接 `objs/nginx` 不带 phprt 注入的
  `-fuse-ld=...` 和 Clang 的 `-flto=thin`（之前的 Clang LTO 记录里 nginx 实际按原生
  代码链接）。recipe 改成 `make LINK='$(CC) '"$LDFLAGS"`。
- 构建实例刚创建时 `exec` 打开 `/proc/<pid>/ns/user` 偶发 EACCES（init 尚未 exec，
  non-dumpable），表现为“phprt 在构建镜像里跑不起来”；`enter_user_ns` 对 EACCES
  重试最多 5 秒。
