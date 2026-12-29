# libvips 补全 feature 与 PHP FFI demo

状态：已完成（2026-12-29）；后续修改见 [LIBVIPS-REVIEW-FIXES.md](LIBVIPS-REVIEW-FIXES.md)。

## 1. 目标

- `dep:libvips` 现在把外部图像库全部关掉（`packages/dep/libvips/libvips.star`），只能读写
  vips / ppm / qoi 等内置格式。按 Fedora 43 补全 feature，默认值和 Fedora 一致。
- 每个新 dep、每个 libvips feature 都用 `--type=runtime-lib` 测 shared 和 static。
- 在 `/home/z/testphp/testphplibvips/` 写 PHP FFI（`jcupitt/vips`）demo 和性能对比，
  作为学习材料和 phprt 使用案例。

## 2. Fedora 43 的依据

`source/vips-8.18.3-2.fc43.src/vips.spec`：`%meson` 只传 `-Dpdfium=disabled` 和文档相关参数，
其余选项是 meson 的 `auto`，由 BuildRequires 决定开哪些。`CFLAGS` 加 `-ftree-vectorize`
（上游建议，spec 注释引用 libvips PR 212）。

| 分组 | 库 | 处理 |
|---|---|---|
| A：phprt 已有 recipe | jpeg（libjpeg-turbo）、png（libpng）、webp、tiff（libtiff）、heif（libheif）、imagequant（libimagequant）、zlib、uhdr（libultrahdr）、magick（imagemagick） | 加成 libvips feature |
| B：要新加 dep | highway（libhwy）、lcms2、libexif、cgif、fftw | 新建 `packages/dep/<名>/`，再加 feature |
| C：不做 | openexr、matio、cfitsio、nifti、openslide、libraw、librsvg、poppler、pango、libjxl、openjpeg、libarchive | 保持 disabled；科学 / 医学格式或 PDF / SVG 渲染，依赖链长，demo 用不到 |

注意：现有 libheif 只开 HEVC 解码（libde265）。Fedora 的 vips 能读写 AVIF；要对齐需给
libheif 加 aom feature，会影响 gd 的 HEIF，改之前先和用户确认。

## 3. 任务

### T1 新加 dep（B 组）

每个 dep：`package.toml`、`source.toml`（下载地址 + sha256 + `[upstream]`）、`<名>.star`
（shared / static 两种变体，关掉工具、测试、文档）。三个 Platform Bundle
（`fedora43.toml`、`fedora43clang.toml`、`debian13.toml`）的 `[deps]` 加主线。

验收：每个 dep
`install --type=runtime-lib <名>@<线>` 和 `--lib-variant static` 都成功，安装后检查 0 条违规。

### T2 libvips feature

- 每个 A / B 组库一个 feature：`needs` + `-D<名>=enabled`，`disable` 为 `-D<名>=disabled`。
- 三个 Platform Bundle 的 `[dep_options.libvips."libvips@8.19"]` 写 Fedora 的默认集合。
- 更新 `libvips.star` 顶部注释和 `desc`。

验收：
- 每个 feature 单独 `--feature <名>` 装一次（shared）；
- 默认集合 shared、`--lib-variant static --deps-variant static` 各装一次；
- `vips_foreign_find_load` 能找到每种格式的 loader（T3 的 demo 里查）。

### T3 PHP + FFI 安装

`install php@8.5 --component ffi --runtime-lib libvips@8.19`，composer 装 `jcupitt/vips`，
`Vips\Config::version()` 与格式列表正确。

### T4 demo（`/home/z/testphp/testphplibvips/`）

参考：php-vips README、jcupitt/php-vips-bench、libvips 官方博客、Drupal vips 模块、
phpmlkit/opal、腾讯云 php-vips 文章。

| 例子 | 内容 |
|---|---|
| 缩略图 | `thumbnail`（加载时缩小）与先读再缩对比 |
| 格式转换 | JPEG / PNG / WebP / AVIF / TIFF / GIF 互转，质量与体积 |
| 水印、文字 | `composite`、`text`（无 pango 时只做图片水印） |
| EXIF、ICC | `autorot`、`icc_transform` |
| 大图流式 | 顺序访问处理大图，看内存 |
| 批量处理 | 一个目录批量缩略图 |
| 性能对比 | php-vips-bench 流程（裁边、缩小 10%、锐化、存 JPEG），vips vs gd，耗时 + 峰值内存 |

### T5 构建对比

bench 和缩略图两个场景，比较 gcc / clang、LTO 开关、`--static`。结果表写进 demo README。

### T6 文档

USER.md / RECIPES.md 里 libvips 的说明、demo README、测试记录
`tests/ci/history/<日期>-libvips-features/`。

## 4. 结果和遗留问题

- demo 和测试数据在 `/home/z/testphp/testphplibvips/README.md`。
- 开发中改的 phprt：
  - `src/package.rs`：`source.toml` 的 `sha256` 可以不写；
  - `src/build.rs`：shared 的 dep 链接 static 依赖时设 `PKG_CONFIG="pkg-config --static"`；
  - `libimagequant.star`：`CC` 按 `ctx["compiler"]` 选（原来写死 gcc，clang + LTO 失败）；
  - `libheif.star`：加 `aom` feature，Platform 默认开。
- 待定：libzip 1.12.1 编 static 时 `CMakeLists.txt` 第 265～269 行固定用
  `zstd::libzstd_static`，zstd 只有 shared 时 configure 失败（`--static` + 和 runtime-lib
  共用 zstd 时出现）。可选：给 libzip 打 prepare 补丁按实际 target 选；或不支持这种组合。
- 已核实（2026-12-29）：之前怀疑 `--static` 组的 libvips 链到 shared 的 xz / zstd，是看错了
  条目（取到早先失败那次的 opt）。装进安装树的那份链的是 static 的 libtiff / xz / zstd。
  后续修改见 `LIBVIPS-REVIEW-FIXES.md`。
