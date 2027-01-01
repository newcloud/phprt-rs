# wrapper 子目录改名：make 4.3 下 `gcc: 权限不够`（2027-01-01）

- 现象：PATH 前置只含 make 4.3 的目录，走 wrapper 编 libvips 闭包，jbigkit `make: gcc: 权限不够`（Error 127）。
- 原因：走 wrapper 的节点 PATH 最前面是 `<build-dir>/ccwrap`，里面原有子目录 `gcc/`；make 4.3 自己按 PATH 找 `gcc`
  时先命中这个目录，exec 得到 EACCES 就报错，不往后找。make 4.4.1 会跳过目录。
- 最小复现（`test.sh`）：PATH 前置一个含 `gcc/` 子目录的目录，`make -s` 跑 `gcc -c a.c`：4.4.1 成功，4.3 报错。
- 修复：子目录改名 `tc-gcc/`、`tc-clang/`；单元测试 `no_subdir_named_like_a_compiler`。
- 验证：同样条件（make 4.3 在前、默认走 wrapper）libvips runtime-lib shared 完整重建 rc=0，178 s，27 个；
  日志里没有「权限不够」，ccwrap.log 5036 行。
- 第一次重跑失败在 webp：`写入 /tmp/cc….s 时出错：超出磁盘配额`，是 /tmp（tmpfs 16G）被我之前复制的 phprt
  二进制占满，删掉这些副本后重跑通过，和本修复无关。
