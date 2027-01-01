# 2027-01-01 18:24 jemalloc 基础库 Clang / LTO 验证

测试对象：`packages/dep/jemalloc`（5.4.0，`prof` feature），通过
`phprt install --type=runtime-lib jemalloc@5.4 --feature prof` 构建。

## 测试内容

- GCC 15.3.1 默认（无 LTO）+ bfd
- GCC 15.3.1 + `--lto`（`-flto=auto -ffat-lto-objects`）+ bfd
- Clang 21.1.8 默认（无 LTO）+ lld
- Clang 21.1.8 + `--lto`（`-flto=thin -ffat-lto-objects`）+ lld
- Clang 21.1.8 + `--lto` + `--lib-variant static`

另外通过 `/home/z/testphp/source/get_and_extract.sh jemalloc` 下载
Fedora 43 的 `jemalloc-5.3.0-13.fc43.src`，核对了 `jemalloc.spec` 的编译配置。

## 结果

- 以上 5 个构建组合全部成功；4 个 shared 构建都产出 SONAME
  `libjemalloc.so.2`，导出 `malloc` / `free` / `calloc` / `realloc` /
  `mallctl`，`config.log` 都显示 `prof=1`、`prof-libgcc=1`、
  `prof-libunwind=0`。
- LTO 确实生效：GCC LTO 对象有 `.gnu.lto` 段，Clang LTO 对象有
  `.llvm.lto` 段；最终 `.so` 都不含 LTO bitcode 段。
- `libjemalloc.so.2` 大小：
  - GCC 无 LTO：868056；GCC LTO：867976
  - Clang 无 LTO：661024；Clang LTO：751752
  - 未分析 Clang LTO 变大的原因，未做性能对比。
- 运行烟测（`jemprof.c`）：四种 shared 库都满足默认 `opt.prof=0`，
  `MALLOC_CONF=prof:true` 时 `opt.prof=1`，`mallctl("prof.dump")` 成功写出
  3325 字节的 heap profile。
- Fedora spec：`%configure ... --enable-prof`，x86_64 等用
  `--with-lg-page=12`，aarch64/ppc 等用 `--with-lg-page=16`，部分架构
  `--disable-thp`；Fedora >41 追加 `-std=gnu17`；rpm `%{build_cflags}` 带
  `-flto=auto -ffat-lto-objects`，spec 没有关闭 LTO；`%check` 执行 `make check`。

## 没测

- 没有运行 jemalloc 的 `make check`。
- 没有做性能 / 内存基准，不能据此判断 LTO 对性能的影响。
- 没有测试 arm64 不同内核页大小（4K / 16K / 64K）以及 `--disable-thp`。
- 没有测试产品（GreatSQL / PHP / nginx）实际链接后的运行；`prof` 只做了
  `runtime-lib` 级烟测。
