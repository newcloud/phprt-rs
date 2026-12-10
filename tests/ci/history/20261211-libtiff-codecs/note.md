# 2026-12-11 libtiff 压缩后端 feature 验收

在临时根 `/tmp/opencode/libtiff-verify` 跑 `tests/ci/history/20261211-libtiff-codecs/test.sh`，
opt 复用本仓库 `.phprt/opt`，下载复用 `/home/z/testphp/downloads`。三种组合：

1. 默认集合（webp / zstd / lzma / jbig / lerc），shared：
   `libtiff-4.pc` 的 `Requires.private: zlib libjpeg Lerc liblzma libzstd libwebp`，
   `Libs.private: -ljbig -lm`；`tiffconf.h` 里 JBIG/LERC/ZIP 都是开；
   NEEDED 是 tree 里的 libz/libjpeg/libLerc/liblzma/libzstd/libwebp，jbig 已内嵌；
   PHP 运行时 `ldd` 全部指向产品树 `lib/phprt`。
2. 只开 libdeflate：`.pc` 的 `Requires.private: zlib libdeflate libjpeg`，
   `LIBDEFLATE_SUPPORT 1`、其余 undef，NEEDED 带 `libdeflate.so.0`。
3. `--static` + 默认集合：`ldd php` 只剩 libm/libstdc++/libgcc_s/libc，
   `-lstdc++` 来自 `Lerc.pc` 的 `Libs.private`；libtiff/lerc/webp/zstd/lzma/jbig
   全部静态进 php。

回归：`cargo fmt --check`、`cargo test --workspace`、`cargo clippy -- -D warnings`、
`cargo build --release`、`phprt audit php@8.6`、`scripts/check-docs.py check` 全过。

没测：PHP 8.5 及更早（gd 的 `--with-tiff` 只有 8.6 有）；`--global` 模式；
没装 `liblerc-devel` / `libwebp-devel` 的宿主上构建（确认产物与本次一致）。

宿主泄漏的回归方向覆盖了：本机装了 `liblerc-devel`，关闭 lerc 的组合仍然
`#undef LERC_SUPPORT`，打开的组合用 `-DLERC_ROOT={dep:lerc}` 指向树内前缀。

可能问题：`<Name>_ROOT` 依赖上游继续开 CMP0074；上游改包名时库会静默少后端，
验收要靠 `tiffconf.h` / `tif_config.h` 断言，别只看编译成功。
