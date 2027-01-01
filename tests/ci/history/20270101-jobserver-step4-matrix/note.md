# jobserver 第 4 步：按支持表接池或给份额（2027-01-01）

libvips 8.19 runtime-lib shared 完整重建（含 meson 节点 cgif / glib / libvips）。

| 池 | 怎么跑 | rc | `Ignoring jobserver` | ninja `Jobserver mode detected` | meson 编译 |
| --- | --- | --- | --- | --- | --- |
| fifo（宿主 make 4.4.1） | 默认资源 | 0 | 0 | 3 个日志 | 接 fifo；步骤标签 `build`，进编译闸门 |
| 管道（PATH 前置只含 make 4.3 的目录） | 环境变量路径资源（见下） | 0 | 0 | 0 | 不传 MAKEFLAGS；strace 看到 `ninja -C … -j 7`（份额 23 / 3） |

- ninja 版本：meson recipe 的 `tool("ninja")` 没写版本约束，宿主工具解析结果里没有版本；节点接池前按
  `ninja --version` 查一次（本机 1.13.1）。
- **没解决的问题**：管道池那次一开始用默认资源（走 wrapper）失败，jbigkit 报 `make: gcc: 权限不够`。
  原因：wrapper 的 PATH 前面是 `<build-dir>/ccwrap`，里面有个子目录叫 `gcc`；make 4.3 自己在 PATH 里找 `gcc`
  时先命中这个目录、exec 得到 EACCES，不接着往后找（make 4.4.1 会跳过）。最小复现：PATH 前置一个含 `gcc/`
  子目录的目录，make 4.3 跑 `gcc -c`。和 jobserver 无关，是 wrapper 软链接布局在 make ≤ 4.3 宿主上的问题。
  所以管道池这次改用 `[toolchain.ccwrap] enabled = false` 的资源目录跑。
