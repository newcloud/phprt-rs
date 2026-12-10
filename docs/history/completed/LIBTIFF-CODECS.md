# libtiff 压缩后端 feature

状态：已完成（2026-12-11，本次工作区提交）。仅作历史；现行行为见
[design/FEATURES.md §2.1 / §3.1](../../design/FEATURES.md)、
[manual/RECIPES.md 的 `[dep_features]`](../../manual/RECIPES.md) 和 `recipes/`。

本方案只处理 libtiff 的压缩后端：把 `webp` / `zstd` / `lzma` / `jbig` / `lerc` /
`libdeflate` 做成依赖库 feature，默认集合对齐 Fedora 43 的 `libtiff.spec`，并补三条
依赖库 recipe。JPEG / zlib / PixarLog / OJPEG、内部算法（CCITT / PackBits / LZW /
Thunder / NeXT / LogLuv / MDI）、工具和文档的处置不变。

## 1. 现状

`recipes/dep/libtiff.star` 把 JPEG / zlib 固定打开，其余压缩后端固定关闭：

```python
-Djpeg=ON -Dold-jpeg=ON -Dzlib=ON -Dpixarlog=ON
-Dlibdeflate=OFF -Dwebp=OFF -Dlzma=OFF -Dzstd=OFF -Djbig=OFF
```

三个问题：

1. **没有可选项**：用户想读 LZMA2 / ZSTD / WebP / LERC / JBIG 压缩的 TIFF，只能改
   recipe；而 Fedora 默认全开。
2. **漏了 `-Dlerc=OFF`**：上游 `option(lerc ...)` 默认取 `LERC_FOUND`，宿主装了
   `liblerc-devel` 就会被静默链进去。树里已有产物为证：
   - `.phprt/opt/libtiff-105fad0b/build.json` 的 cmake 命令没有 `-Dlerc=OFF`；
   - 该产物 `readelf -d` 带 `NEEDED libLerc.so.4`；
   - `libtiff-4.pc` 写着 `Requires.private: zlib libjpeg Lerc`。
   同一份 recipe 在没装 lerc 的机器上产物不同，而 build_id 不变。
3. **默认集合和 Fedora 不一致**：Fedora 43 的 `libtiff.spec` 构建依赖是
   `zlib-devel libjpeg-devel jbigkit-devel libzstd-devel libwebp-devel liblerc-devel
   xz-devel`，2026-10-15 起显式开启 LZMA2；`libdeflate` 不在其中。

## 2. 为什么逐后端 feature 可行

libzip 把 bzip2 / lzma / zstd 合成一个 `compression`，因为 dep feature 的
`configure` 只是追加，同一条 `-DCMAKE_PREFIX_PATH` 后写的会覆盖前写的，而 feature
按字母序渲染。

libtiff 不需要合并：每个 codec 模块都走 `find_package(<Name>)`，顶层
`CMakeLists.txt` 又显式 `cmake_policy(SET CMP0074 NEW)`，所以 `<Name>_ROOT` 会被
当作搜索前缀。实测结论：

- `-DWebP_ROOT=<prefix>` 同时定位到 `<prefix>/include` 和 `<prefix>/lib/libwebp.so`，
  且**优先于** `CMAKE_PREFIX_PATH` 和系统 `/usr`；
- `JBIG_ROOT` / `LERC_ROOT` / `Deflate_ROOT` / `ZSTD_ROOT` 同样生效；
- libtiff 查询的包名是小写 `liblzma`，所以变量只能写 `liblzma_ROOT`，
  `LIBLZMA_ROOT` 需要 CMP0144（3.27+，libtiff 没开这个 policy）。

代价是 recipe 依赖上游包名；上游改名会让 `find_package` 找不到，库悄悄少一个后端。
所以验收必须查生成的头文件，不能只看编译成功。

## 3. recipe 设计

`recipes/dep/libtiff.star`：

```python
needs = ["jpeg", "zlib"]
features = {
    "webp":       feature(needs=["webp"],       configure=["-Dwebp=ON",       "-DWebP_ROOT={dep:webp}"],             disable=["-Dwebp=OFF"]),
    "zstd":       feature(needs=["zstd"],       configure=["-Dzstd=ON",       "-DZSTD_ROOT={dep:zstd}"],             disable=["-Dzstd=OFF"]),
    "lzma":       feature(needs=["xz"],         configure=["-Dlzma=ON",       "-Dliblzma_ROOT={dep:xz}"],            disable=["-Dlzma=OFF"]),
    "jbig":       feature(needs=["jbig"],       configure=["-Djbig=ON",       "-DJBIG_ROOT={dep:jbig}"],             disable=["-Djbig=OFF"]),
    "lerc":       feature(needs=["lerc"],       configure=["-Dlerc=ON",       "-DLERC_ROOT={dep:lerc}"],             disable=["-Dlerc=OFF"]),
    "libdeflate": feature(needs=["libdeflate"], configure=["-Dlibdeflate=ON", "-DDeflate_ROOT={dep:libdeflate}"],    disable=["-Dlibdeflate=OFF"]),
}
```

base `configure` 保留现有内容，删掉那五条 `-DOFF`（移进各 feature 的 `disable`），
再补 `-Dtiff-opengl=OFF`（默认值来自宿主 OpenGL 探测，tools 关了虽无产物，仍按
「不探测系统库」固定）。`jpeg12` 继续不传参：libtiff 检测到 libjpeg-turbo 3.x 的
8/12-bit dual mode 会自动打开。

## 4. 新增依赖

| dep | 线 | 形态 | 说明 |
| --- | --- | --- | --- |
| `lerc` | 4.3（4.3.1） | shared + static | C++17 / CMake；`BUILD_SHARED_LIBS` 切换形态，用 `build_dir = "{build}/lerc-build-{variant}"`；产物 `lib/libLerc.so` / `lib/libLerc.a`；装 `Lerc.pc`，`Libs.private: -lstdc++`，静态链路能补 C++ 运行时 |
| `libdeflate` | 1.27 | shared + static | CMake；`LIBDEFLATE_BUILD_SHARED_LIB` / `LIBDEFLATE_BUILD_STATIC_LIB` 两个独立开关；关 `LIBDEFLATE_BUILD_GZIP` / `LIBDEFLATE_BUILD_TESTS`；产物 `lib/libdeflate.so` / `lib/libdeflate.a`；装 `libdeflate.pc` |
| `jbigkit` | 2.2 | 只 static | 上游只有 `libjbig.a`、没有 `.so` 目标，不自己造；脚本 flow：`make -C libjbig libjbig.a CFLAGS='-O2 -fPIC'`，装 `.a` + `jbig.h` / `jbig_ar.h`；**必须 `-fPIC`**，否则共享 libtiff 链 `.a` 会失败。上游不装 `.pc`，libtiff 的 `.pc` 会写成字面 `-ljbig` |

`jbigkit` 的包名是源码名，依赖槽仍用 `jbig`：

```python
PROVIDES = {"2.2": {"jbig": ["2.2"]}}
```

和 `libjpeg-turbo` 提供 `jpeg` 槽的写法一致。

三条都要加 `recipes/catalog.toml` 条目和 `recipes/upstream/<组件>.star`
（`script_inventory` 自检要求 catalog 和 upstream 一一对应）：

- `lerc.star`：GitHub tag，tag 形如 `v4.3.1`，下载地址用
  `archive/refs/tags/<tag>.tar.gz`；
- `libdeflate.star`：GitHub tag + release 资产
  `libdeflate-<版本>.tar.gz`（join 里 tag 带 v、文件名不带）；
- `jbigkit.star`：`cl.cam.ac.uk` 目录索引，和 `libtiff.star` 同形。

组件侧还要打开依赖 feature 的转发：`gd` 的 `dep_configure` 原来只有 `jpeg`，
`--component 'gd=dep:libtiff[webp]'` 会被拒绝；补 `"libtiff": []` 后 CLI 才能覆盖
默认集合。

## 5. 默认集合

`recipes/bundles/defaults.toml`：

```toml
[dep_features]
libtiff = ["webp", "zstd", "lzma", "jbig", "lerc"]
```

- 五项对齐 Fedora 43；`libdeflate` 不开（Fedora 也不开），留作显式
  `dep:libtiff[libdeflate]`。
- `[dep_features]` 只在该产品依赖图需要 libtiff 槽时生效；现在只有 gd 的 `tiff`
  feature（PHP 8.6）会拉入。
- 默认集合变化会改 libtiff 的构建签名，gd / PHP 跟着重建，属于预期。

## 6. 验收结果

2026-12-11 在临时根（`--opt-dir` 指向本仓库 opt，复用已有依赖）上跑完三种组合：

| 组合 | 结果 |
| --- | --- |
| 默认集合（webp / zstd / lzma / jbig / lerc），shared | libtiff-4.pc：`Requires.private: zlib libjpeg Lerc liblzma libzstd libwebp`、`Libs.private: -ljbig -lm`；`tiffconf.h` 有 `JBIG_SUPPORT` / `LERC_SUPPORT` / `ZIP_SUPPORT`；`readelf -d` 的 NEEDED 是 libz / libjpeg / libLerc / liblzma / libzstd / libwebp，jbig 已内嵌；PHP 运行时的 `ldd` 全部指向产品树 `lib/phprt` |
| 显式 `dep:libtiff[libdeflate,-webp,-zstd,-lzma,-jbig,-lerc]` | libtiff-4.pc：`Requires.private: zlib libdeflate libjpeg`；`LIBDEFLATE_SUPPORT 1`，其余后端 undef；NEEDED 带 `libdeflate.so.0` |
| `--static`，默认集合 | libtiff.a + libLerc.a + libjbig.a + libwebp.a 等全部静态进 php；最终 `ldd php` 只剩 libm / libstdc++ / libgcc_s / libc，`-lstdc++` 由 `Lerc.pc` 的 `Libs.private` 补上 |

另外 `cargo fmt --check`、`cargo test --workspace`、`cargo clippy -- -D warnings`、
`cargo build --release`、`phprt audit php@8.6` 全部通过；`cargo test -p phprt-upstream`
的 `script_inventory` 确认 catalog 与 upstream 一一对应。

## 7. 已同步的现行文档

- `docs/design/FEATURES.md` §2.1：依赖库多个后端时按定位方式切 feature 的规则
  （`CMAKE_PREFIX_PATH` 合并 vs `<Name>_ROOT` 逐后端）。
- `docs/design/FEATURES.md` §3.1：libtiff 各行（五个默认开、libdeflate 默认关、
  内部算法和 jpeg12 的处置）。
- `docs/manual/RECIPES.md` 的 `[dep_features]` 一节：补 libtiff 默认集合。
- `recipes/dep/libtiff.star` 的 feature / desc、`recipes/components/php/gd.star` 的
  `dep_configure`。
- 本文件已移到 `docs/history/completed/`，`docs/README.md` 的未实现方案索引已移除本项。
