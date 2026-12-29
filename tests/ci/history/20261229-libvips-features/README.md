# libvips feature 补全与构建矩阵（2026-12-29）

- 新 dep highway / lcms2 / libexif / cgif / fftw：`--type=runtime-lib` shared、static 各一次，0 条违规。
- libvips 14 个 feature 各单独编一次（uhdr 带 jpeg，cgif 带 imagequant），默认集合 shared / static，
  14 个全关：全部成功，0 条违规。
- libheif `aom`：shared / static 成功；FFI 写 AVIF 3.1 KB，读回 1600x1600。
- 构建矩阵（`build.sh`）：gcc / clang × LTO 开关全部成功；`--static` 去掉 zip 扩展后成功。
  bench 结果 `bench-matrix.txt`，汇总见 testphplibvips/README.md §4.5。

## dep constraints 实测（libzip static + shared zstd）

`gcc-lto-static` 实例 `add php@8.5 zip --dep 'libzip=feature:[bzip2,encryption,lzma]' --dep xz=variant:shared --force`：
成功，`ZipArchive` 写入正常，`bin/php` NEEDED 多了 `liblzma.so.5`（和 libvips 共用的 xz）。
不关 libzip 的 zstd 时 plan 报 `error[libzip-static-needs-static-zstd]`，不再到 CMake configure 才失败。
（这次用的是 FEATURE-EXPR 改动前的二进制，所以写的是精确集合；新语法写 `feature:[-zstd]`。）
