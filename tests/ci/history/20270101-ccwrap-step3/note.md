# wrapper 第 3 步：-I / -L / rpath 交给 wrapper（2027-01-01）

`test.sh`：shared，新根目录完整重建，strace 记 execve。

| 包 | 构建方式 | 路径 | 结果 |
| --- | --- | --- | --- |
| snappy 1.3.1 | cmake | wrapper（60 次） | rc=0；`libsnappy.so` RPATH 指向自己的 opt `lib` / `lib64` |
| libtirpc 1.3.8 | autoconf | wrapper（116 次） | rc=0；RPATH 同上 |
| cgif 0.5.4 | meson | 环境变量（wrapper 0 次） | rc=0；RPATH 同上，meson 安装后没被删 |
| libzip 1.12.1 | cmake，依赖 zlib / bzip2 / xz / zstd | wrapper（599 次） | rc=0；编译命令里 4 个依赖的 `-I` 在原命令行前；链接命令里 4 个依赖的 `-L` 和 `-Wl,-rpath`；`ldd` 四个依赖全部解析到 opt |

meson 节点暂时只走环境变量：keep-rpath 补丁在第 5 步，没有补丁时 meson 安装会删掉 wrapper 加的 rpath。
