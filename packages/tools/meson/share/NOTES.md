# Meson 工具的两类：原版与 keep_rpath 补丁版

Meson 在 phprt 里按节点走不走编译器 wrapper 分两条路径；两条路径使用的 meson 版本代码
不同，自建工具目录也不同，可以并存：

| 类别 | 什么节点使用 | 是否打补丁 | 行为 |
| --- | --- | --- | --- |
| 原版（不带 `keep_rpath`） | meson 节点走环境变量（`[toolchain.ccwrap] enabled = false` 或没有 wrapper 规则） | 否，宿主满足时优先用宿主 meson；自建时是未打补丁源码 | meson install 会调用 `depfixer.py` 处理 rpath，按它自己看到的链接参数重写 |
| 补丁版（`keep_rpath` tool feature） | meson 节点走编译器 wrapper，且 `packages/toolchain.toml` 的 `[flow.meson.ccwrap] tool_feature = "keep_rpath"` 选中它 | 是，构建时执行 `packages/tools/meson/patches/keep-rpath-1.13.patch` | meson install 不改写 rpath，保留 phprt wrapper 写进链接命令的 rpath |

## 为什么需要两类

meson 节点走 wrapper 时，依赖库的 `-L` / rpath 由 wrapper 追加在链接命令里；meson 自己
的构建图看不到这些参数，安装阶段会把 dep 的 lib 目录当成“构建期 rpath”删掉。补丁让
`mesonbuild/scripts/depfixer.py` 的 `fix_rpath()` 直接返回，从而保留 wrapper 产生的
rpath。走环境变量时 rpath 通过 `LDFLAGS` 传入，meson 自己能识别，不需要补丁，所以用
原版 meson（宿主优先）。

- 补丁来源：Spack `packages/meson/rpath-0.64.patch`（PR #10463 / #22216）；
  1.13.1 的 `fix_rpath` 多了 `system` 参数，上下文对不上，按 1.13.1 重写。
- 补丁文件：`packages/tools/meson/patches/keep-rpath-1.13.patch`。
- 适用版本：当前只核对 1.13.1；新增 meson 版本线前先确认补丁上下文还能打上，并在
  `meson.star` 补丁 make 命令里保留 `grep -q 'phprt: rpath'` 检查。

## 验证记录

`tests/ci/history/20270101-ccwrap-step5b-meson/note.md` 记录了同一根目录下 cgif 0.5.4
与 glib 2.86.5（runtime-lib shared）的两条路径实测：

- wrapper 路径用带补丁的自建 meson（当时目录签名 `meson-1.13.1-947a4640`），
  wrapper 调用次数 13 / 957；安装后 RPATH 保留自己的 opt 目录和依赖目录；
- 环境变量路径用原版自建 meson（当时目录签名 `meson-1.13.1-4099a8ec`），wrapper 调用 0；
  安装后 rpath 为自身 opt + 依赖 opt 目录；
- 两个 meson 目录并存，`depfixer.py` 一个有 `phprt: rpath` 标记，一个没有；
  补丁版 glib 会多留下 meson 构建期的 `$ORIGIN/...` 相对项和重复依赖目录，
  `ldd` 确认依赖仍全部解析到 opt，没有落到系统库。

本机宿主没有 meson 时两种路径都会自建；新增版本线或修改补丁后运行上述测试核对两个
meson 目录的补丁标记和安装后 RPATH。
