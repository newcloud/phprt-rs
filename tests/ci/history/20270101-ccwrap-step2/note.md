# wrapper 第 2 步：libtirpc（autoconf）实编（2027-01-01）

`test.sh`：libtirpc 1.3 static `--lto`，新根目录完整重建，strace 记 execve。

| 项 | 结果 |
| --- | --- |
| 构建 | rc=0，12 s，安装后检查 0 条违规 |
| 经过 wrapper | `CC` = `<build-dir>/ccwrap/gcc/gcc`，成功 exec 114 次；PATH 上的 `ccwrap/`、`ccwrap/gcc/` 在前 |
| 真实 gcc | 由 wrapper exec `/usr/bin/gcc`；不带 `-flto` 的只有 phprt 自己的编译器探测（直接调用，不经过 wrapper）和 `--version` / `-dumpmachine` / `-print-*` 原样转发 |
| LTO | `libtirpc.a` 里 `.gnu.lto_*` 段 1342 个 |
