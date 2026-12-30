# net-snmp 链了宿主 libnl（runtime-lib 复现与修复）

宿主（Fedora 43，装了 libnl3-devel 3.12.0）用 `--type=runtime-lib net-snmp@5.9 --dep openssl=3.5`
单独安装：

- 修复前 shared：`libnetsnmpmibs.so.45.0.0` 的 DT_NEEDED 有 `libnl-3.so.200`、
  `libnl-route-3.so.200`，解析到 `/lib64`；`net-snmp-config --cflags` 带 `-I/usr/include/libnl3`。
  安装后检查只把它列在「系统库」里，结果「0 条违规」，rc=0。
- 修复前 static：`net-snmp-config` 里同样有 `NSC_LMIBLIBS="-lnl-route-3 -lnl-3"` 和
  `-I/usr/include/libnl3`，`net-snmp-config.h` 定义了 `HAVE_LIBNL3 1`；没有动态 ELF，
  检查「0 个动态 ELF，0 条违规」，完全看不出。
- 原因：libnl 只给 agent 的 MIB 模块用（tcpTable.c / dot3stats_linux.c / defaultrouter_linux.c），
  configure 默认按 pkg-config 自动探测（configure.d/config_os_libs1 第 147 行）。
- 修复：recipe 加 `--without-nl`。修复后 shared / static 两个新条目的 `net-snmp-config`
  和 DT_NEEDED 都没有 libnl。

OCI 镜像里没有 libnl3-devel，所以 OCI 测试没暴露这个问题。
