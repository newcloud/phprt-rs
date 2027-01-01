# meson 节点两条路径：keep_rpath tool feature（2027-01-01）

`test.sh`：同一根目录先后跑 cgif 0.5、glib 2.86（runtime-lib，shared），strace 记 execve。
① 默认走 wrapper；② 复制一份资源目录，Platform Bundle 加 `[toolchain.ccwrap] enabled = false`，走环境变量。
本机没有宿主 meson，两次都用自建的。

| 路径 | 包 | rc | wrapper 调用 | 用的 meson | 安装后 RPATH |
| --- | --- | --- | --- | --- | --- |
| ① wrapper | cgif | 0 | 13 | `meson-1.13.1-947a4640`（打了补丁） | 自己的 opt `lib` / `lib64` |
| ① wrapper | glib | 0 | 957 | 同上 | `$ORIGIN/../glib` 等 + 4 个依赖的 opt `lib` + 自己的 opt |
| ② env | cgif | 0 | 0 | `meson-1.13.1-4099a8ec`（原版） | 自己的 opt `lib` / `lib64` |
| ② env | glib | 0 | 0 | 同上 | 自己的 opt + 3 个依赖的 opt（`rpath_link_flags` 拆成两个参数，meson 保留） |

- 两个 meson 目录并存：`947a4640` 的 `depfixer.py` 有补丁标记，`4099a8ec` 没有。
- ① 的 glib 多了 `$ORIGIN/...` 和重复的依赖目录：补丁让 meson install 完全不改写 rpath，
  meson 自己加的构建期 `$ORIGIN` 相对项也留下了。`ldd` 看依赖全部解析到 opt，没有落到系统库。
