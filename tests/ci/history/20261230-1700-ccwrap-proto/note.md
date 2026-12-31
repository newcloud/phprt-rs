# ccwrap 原型：recipe 覆盖 CFLAGS 时 LTO 是否保留

结论：保留。libtirpc 旧 recipe 在 configure 写死 `CFLAGS=-O2 -std=gnu17`，无 wrapper 时
`.a` 里没有 `.llvm.lto` 段；开 `PHPRT_CCWRAP=1` 后有，`.so` 的 `.comment` 为 `Linker: LLD 21.1.8`。

- 原型：worktree `phprtv3-ccwrap`，分支 `ccwrap-proto`，`src/ccwrap.rs`；只接在 dep / tool 的
  `finish_env`（执行期，不进签名）。把 CFLAGS / CXXFLAGS 里的 `-flto*`、`-ffat-lto-objects`
  和 LDFLAGS 里的 LTO、`-fuse-ld=` 挪进 wrapper，追加在命令行最后；有 `-c/-S/-E/-M` 时不加链接参数。
- wrapper 日志 295 次调用，其中 configure 探测（`conftest`）41 次链接也经过 wrapper。
- 有 / 无 wrapper 的 `config.h` 的 `#define` 完全相同，这个包的 configure 结果不受影响。
- 未覆盖：产品节点、cmake / meson flow、`-I/-L/-rpath` 注入、泄漏审计、`lto = "off"` 的包。

## 续测（同日）

- snappy（cmake）：wrapper 要靠 PATH 同名链接才生效；主线不用 wrapper 也有 LTO。
- cgif / glib（meson）：`PHPRT_WRAP_RPATH=1` 时 glib 安装后检查 8 条违规（depfixer 删了 dep 的
  `lib` rpath）；手工给 meson `fix_rpath` 加 `PHPRT_KEEP_RPATH` 判断后 0 条违规。
- 详细结果和下一步见 `docs/plan/CC-WRAPPER.md`。

## 续测 2（产品节点，同日）

- php@8.5 shared / `--static`（`--lto --toolchain clang`）经 wrapper 构建成功，LTO、LLD 都在；
  static 版 `ldd` 只剩 libc / libm。
- 审计：net-snmp 去掉 `--without-nl` 后记录到 `-I/usr/include/libnl3` 946 次；php 记录到
  gettext 探测带进来的 `-L/usr/lib` 6 次（conftest）。
- libaio（`lto = "off"`）：wrapper 不加 `-flto`。
- 原型分支 `ccwrap-proto` 最新 `52c3645`；详见 `docs/plan/CC-WRAPPER.md` §4.4～§4.6。

## 续测 3（meson 补丁接进 recipe）

- `packages/tools/meson/patches/keep-rpath-1.13.patch`（按 1.13.1 重写 Spack 的补丁），make 开头
  调 `patch`；`{package_dir}` 占位符；补丁内容进签名（改补丁后 glib build_id 变化）。
- glib + `PHPRT_WRAP_RPATH=1`：0 条违规；php@8.5 shared 同样设置下成功，dep 库都来自 `lib/phprt`。
- 原型分支最新 `fc189ba`；详见 `docs/plan/CC-WRAPPER.md` §4.7。

## 续测 4（configure 开销）

- php@8.5 configure 各跑 3 次：不用 wrapper 平均 77.7 s，用 wrapper 平均 77.7 s，差别在噪声内；
  wrapper 只被调用 425 次。脚本 `configure-bench.sh`（依赖 `/home/z/testphp/build/cfgbench/` 下的源码副本和 env.sh）。
