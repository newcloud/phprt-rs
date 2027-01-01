# libvips 8.19 runtime-lib shared 两条路径（2027-01-01）

`test.sh`：新根目录完整重建，① 默认走 wrapper；② Platform Bundle `[toolchain.ccwrap] enabled = false`。

修复前（`a82d148`）两条路径都在 libvips configure 失败：`Dependency "ImageMagick" not found`。
原因是 `run_lib` 调度没传 dep feature，libvips 在 imagemagick 装完前就开始 configure。修复 `874f083`。

| 路径 | rc | 耗时 | 编译 | 检查违规 | 共享库 / 缺失 | imagemagick 完成 → libvips configure |
| --- | --- | --- | --- | --- | --- | --- |
| ① wrapper | 0 | 150 s | 27 | 0 | 38 / 0 | 112.8 s → 134.0 s |
| ② env | 0 | 159 s | 27 | 0 | 38 / 0 | 120.0 s → 143.8 s |

`libvips.so.42` 的 `ldd` 里 libMagickCore 解析到 opt。脚本最后一行找 `vips` 命令没找到：
runtime-lib 的 libvips 没装 `bin/vips`，所以没跑 `vips --version`（原因未查）。
