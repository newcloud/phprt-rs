# jobserver 第 3 步：fifo 池（2027-01-01）

`test.sh`：libvips 8.19 runtime-lib shared 完整重建，宿主 make 4.4.1、ninja 1.13.1，`[jobserver] fifo_min_make = "4.4"`。

| 项 | 结果 |
| --- | --- |
| 构建 | rc=0，144 s，编译 27 个 |
| `Ignoring jobserver` 警告 | 0 个日志（改前 cgif / glib / libvips 三个都有） |
| ninja `Jobserver mode detected` | cgif、glib、libvips 三个日志都有 |
| 运行后 `<build-dir>/jobserver/` | 空（fifo 已删） |
| glib 编译步骤 | 11.1 s 墙钟、148.9 s CPU（平均约 13 核，池上限 23） |

meson 编译步骤还没进编译闸门（标签仍是 `meson`），是第 4 步的事。
