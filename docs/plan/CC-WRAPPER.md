# 编译器 wrapper：原型进度与实测

状态：方案，研究原型，未实现（未合并到主线）。

本文是 [TOOLCHAIN.md](TOOLCHAIN.md) §3.3 的工作记录：换 agent 或隔天继续时从这里接上。
先看 §1 的进度和 §6 的下一步。

## 目录

- [1. 进度](#1-进度)
- [2. 原型怎么做的](#2-原型怎么做的)
- [3. 参数顺序](#3-参数顺序)
- [4. 实测结果](#4-实测结果)
- [5. 并发和内存（讨论）](#5-并发和内存讨论)
- [6. 下一步](#6-下一步)
- [7. 已知问题](#7-已知问题)

## 1. 进度

| 项 | 状态 |
| --- | --- |
| 原型代码 | worktree `/home/z/testphp/phprtv3-ccwrap`，分支 `ccwrap-proto`（最新 `fc189ba`），文件 `src/ccwrap.rs` 和 `src/build.rs` 里的两处挂接（dep / tool 的 `finish_env`、产品节点 `add_host_env` 之后） |
| 构建目录 | `/home/z/testphp/build/ccwrap`（wrapper 调用日志 `wrap-*.log` 也在这里） |
| autoconf（libtirpc） | 已测，见 §4.1 |
| cmake（snappy） | 已测，见 §4.2 |
| meson（cgif、glib） | 已测，见 §4.3 |
| meson keep-rpath 补丁 | 已接进 recipe（make 开头调用 `patch`），见 §4.7 |
| 产品节点 | 已接，用 php@8.5 测（shared 和 `--static`），见 §4.4；greatsql 太耗时，不用它测 |
| 泄漏审计（只记录） | 已做（`PHPRT_WRAP_AUDIT`），net-snmp 和 php 验证过，见 §4.5 |
| vcheck 模式 | 已做：`--version`、`-v`、`-dumpversion`、`-print-*` 等不加参数 |
| `-I` / `-L` / `-rpath` 改由 wrapper 注入 | 未做（目前只有 LTO / Linker 走 wrapper；rpath 只有调试开关） |
| `lto = "off"` 的包 | 已测（libaio），见 §4.6 |
| 并发 / 内存控制 | 只讨论，未开发，见 §5 |

测试记录：`tests/ci/history/20261230-1700-ccwrap-proto/`。

## 2. 原型怎么做的

- 开关：`PHPRT_CCWRAP=1`。只接在 dep / tool 节点的执行期环境（`src/build.rs` 的
  `node_step` 里 `finish_env`，和 sccache 同一位置），不进签名。
- 生成 `<build>/ccwrap/phprt-cc`（sh 脚本），并建同名符号链接 `cc`、`c++`、`clang`、
  `clang++` 指向它，目录前置到 `PATH`。CMake 用 `-DCMAKE_C_COMPILER=clang`（按名字找），
  不读 `CC`，所以必须靠 `PATH` 里的同名链接。
- 从 `CFLAGS` / `CXXFLAGS` 拿走 `-flto*`、`-ffat-lto-objects`，从 `LDFLAGS` 拿走 LTO 参数
  和 `-fuse-ld=`，存进 `PHPRT_WRAP_COMPILE` / `PHPRT_WRAP_LINK`；真实编译器的绝对路径存进
  `PHPRT_WRAP_CC` / `PHPRT_WRAP_CXX`（查 `PATH` 时跳过 wrapper 目录，避免自己调自己）。
- 脚本：命令里有 `-c` / `-S` / `-E` / `-M` / `-MM` 时只追加编译参数，否则编译和链接参数都追加。
  参数一律加在命令行**最后**（理由见 §3）。
- 调试开关：
  - `PHPRT_WRAP_LOG=<文件>`：每次调用记一行（真实编译器、是否链接、原始参数）。
  - `PHPRT_WRAP_RPATH=1`：把 `-Wl,-rpath` 和 `-Wl,--disable-new-dtags` 也挪进 wrapper，
    用来复现 meson 删 rpath。
  - `PHPRT_KEEP_RPATH=1`：打过补丁的 meson 安装时不改写 rpath（§4.7）。开了
    `PHPRT_WRAP_RPATH=1` 时 wrapper 自动设置，不用手工 export。
  - `PHPRT_WRAP_AUDIT=<文件>` + `PHPRT_WRAP_ALLOW=<前缀:前缀>`：`-I` / `-isystem` / `-L`
    指向允许前缀以外的绝对路径时记一行 `LEAK <目录> :: <工作目录>`。只记录，不报错。
- 产品节点的 wrapper 放在构建根的 `ccwrap/`（`product_build` 的上一级），不放产品源码目录：
  产品签名变化时源码目录会被删掉重新解压。第一次放在源码目录下时，wrapper 被删掉，
  产品调用的是 PATH 里的 `/usr/bin/clang`，日志里看不出来，只能从 wrapper 日志里
  完全没有产品源码路径发现。

复现命令（在 worktree 里）：

```bash
cd /home/z/testphp/phprtv3-ccwrap
B=/home/z/testphp/build/ccwrap
PHPRT_CCWRAP=1 PHPRT_WRAP_LOG=$B/wrap.log \
  cargo run -q -- --download-dir /home/z/testphp/downloads --build-dir $B \
  install --type=runtime-lib libtirpc@1.3 --lib-variant static --lto --toolchain clang --ui plain
```

`--download-dir` 必须带，否则重新下载会超时。改了 wrapper 后要删 `.phprt/opt/<包>-*`
和 `$B/deps/src/<包>`，否则签名没变会直接复用旧产物；meson 的构建目录尤其要删，
`meson setup --reconfigure` 不会重新读环境里的 `CFLAGS`。

## 3. 参数顺序

- Spack `cc.sh`（本地 `spack/var/spack/test_repos/spack_repo/builtin_mock/packages/compiler_wrapper/cc.sh`，
  964 行，第 881～950 行）的拼接顺序：target 参数（`-march`）→ `-I` / `-isystem` / `-L` /
  `-rpath`（Spack 路径排在系统路径前）→ 命令行原有参数 → `SPACK_CFLAGS` / `SPACK_LDFLAGS`
  的非路径参数 → `SPACK_LDLIBS`。
- Spack 默认不注入 `-flto`；各包用 `flag_handler`（`lib/spack/spack/package_base.py`
  第 2027～2040 行）决定用户 flags 走 wrapper、环境还是构建系统参数。
- 本机实测：clang 和 gcc 遇到 `-flto` 和 `-fno-lto` 时都是后出现的生效。

结论：phprt 注入的 LTO / Linker 参数放在最后，上游写什么都覆盖不了；`lto = "off"` 的包
由 wrapper 不加参数，不靠 recipe 写 `-fno-lto`。

## 4. 实测结果

都是 `--type=runtime-lib --lto --toolchain clang`，2026-12-30，Fedora 43 宿主，clang / lld 21.1.8。

### 4.1 autoconf：libtirpc 1.3.8

用旧 recipe：configure 参数里写死 `'CFLAGS=-O2 -std=gnu17'`，会覆盖环境注入的 `-flto`。

| | 不用 wrapper | 用 wrapper |
| --- | --- | --- |
| `.a` 里的 `.o` 有没有 `.llvm.lto` 段 | 没有 | 有 |
| `.so` 的链接器（`.comment`） | LLD | LLD |
| `config.h` 的 `#define` | 两边完全一致 | |

wrapper 被调用 295 次，其中 41 次是 configure 的 `conftest` 链接，探测也带上了 LTO。

主线已经用另一种办法修了这个包（CFLAGS / LDFLAGS 改成在 make 步骤追加，
`packages/dep/libtirpc/libtirpc.star`），原型里用的是旧写法。

### 4.2 cmake：snappy 1.3.1（static）

- 用 wrapper：4 个 `.o` 都有 `.llvm.lto` 段，wrapper 被调用 58 次。
- 不用 wrapper（主线）：也都有。cmake flow 本来就把 flags 交给 `CMAKE_*_FLAGS`，
  这个包没有覆盖问题，wrapper 的作用这里看不出来。
- 第一次测试时 wrapper 没有生效：CMake 按 `CMAKE_C_COMPILER=clang` 这个名字去 `PATH` 里找，
  不读 `CC`。加了 `PATH` 前置和同名链接后才经过 wrapper（§2）。

### 4.3 meson：cgif 0.5.4、glib 2.86.5（shared）

| 场景 | 结果 |
| --- | --- |
| cgif，wrapper 只管 LTO / Linker | `.o` 有 `.llvm.lto` 段，`.so` 由 LLD 链接，安装后 RPATH 正确 |
| cgif，`PHPRT_WRAP_RPATH=1` | 安装后 RPATH 仍是自己的 `lib` / `lib64`。cgif 不依赖任何库，看不出问题 |
| glib，`PHPRT_WRAP_RPATH=1` | **复现了问题**：安装后检查报 8 条违规，`libffi.so.8`、`libpcre2-8.so.0`、`libz.so.1` 解析到 `/lib64` |
| glib，`PHPRT_WRAP_RPATH=1` + meson 补丁 + `PHPRT_KEEP_RPATH=1` | 0 条违规 |

glib 删 rpath 的具体情况（以 `libglib-2.0.so` 为例，前缀省略）：

| 构建目录里的产物 | 安装后 |
| --- | --- |
| `pcre2/lib`、`glib/lib`、`glib/lib64`、`libffi/lib`、`libffi/lib64`、`pcre2/lib`、`pcre2/lib64`、`zlib/lib`、`zlib/lib64` | 少了 `pcre2/lib`；`libgio` 还少了 `libffi/lib`、`zlib/lib` |

被删的正好是各 dep 的 `lib` 目录：这些库以绝对 `.so` 路径进了链接命令，meson 把它们的目录
算成构建期 rpath（`mesonbuild/build.py` 第 2047～2056 行 `determine_rpath_dirs`，调用
`rpaths_for_non_system_absolute_shared_libraries`），安装时 depfixer 删掉
（`scripts/depfixer.py` 第 641～645 行）。剩下的 `lib64` 是空目录，库找不到。
不挪 rpath 时（主线），这些目录同时出现在 `LDFLAGS` 里，meson 把它们当作用户参数，
不会删掉，所以主线没有这个问题。

meson 补丁是**手工改的**构建目录里的工具（`/home/z/testphp/build/ccwrap/tools/meson-1.13.1/lib/meson/mesonbuild/scripts/depfixer.py`，
原文件备份在 `/tmp/opencode/depfixer.py.orig`），在 `fix_rpath()` 开头加：

```python
    # phprt: keep rpath (same as Spack packages/meson/rpath-0.64.patch)
    if os.environ.get('PHPRT_KEEP_RPATH') == '1':
        return
```

没有走 recipe，也没有进签名。怎么正式接进 recipe 见 [PATCHES.md](PATCHES.md)。

打补丁后安装的 glib 里有没有构建目录残留：所有 `.so` 和 `bin/` 下的 RPATH 都只有
`.phprt/opt/...` 和 `$ORIGIN/../glib` 这类条目，没有 `meson-out` 或构建目录路径。
`$ORIGIN/../glib` 等条目在不打补丁时安装后没有，应是 meson 构建期 rpath 的残留
（跳过 `fix_rpath` 后没被删掉）；安装后指向不存在的目录，无害但多余。是否要清理，待定。

### 4.4 产品：php@8.5

| | shared（默认） | `--static` |
| --- | --- | --- |
| 结果 | 成功，49 个模块 | 成功，49 个模块，`ldd` 只有 libc / libm / ld-linux |
| LTO | `main/*.o` 有 `.llvm.lto` 段 | 同左 |
| 链接器 | LLD | LLD |
| wrapper 调用次数 | 7449（链接 1268） | 5383 |
| 冒烟 | `json_encode`、`hash`、`curl` 加载正常 | `openssl` 加载正常 |

对照：主线不用 wrapper 的 PHP 构建里 `main/debug_gdb_scripts.o` 没有 `.llvm.lto` 段，
但那份主线产物的构建参数没核对（可能不是 `--lto` 构建），不能当成主线丢 LTO 的证据。

### 4.5 泄漏审计

| 场景 | 记录 |
| --- | --- |
| net-snmp 5.9 static，故意去掉 `--without-nl` | `-I/usr/include/libnl3` 946 次，`/usr/local/include` 1 次。安装后检查 0 条违规，审计在编译时就看到了 |
| php@8.5 shared 和 static | `-L/usr/lib` 6 次，都在 configure 的 `conftest` 里 |

php 的 `-L/usr/lib` 来自 gettext：`configure` 里 `for i in $PHP_GETTEXT /usr/local /usr` 找到
`/usr`，然后 `LDFLAGS="$LDFLAGS -L$GETTEXT_LIBDIR"`（PHP 8.5.14 `configure` 第 38223～38239 行）。
gettext 用的是 glibc 自带的 libintl（recipe `packages/product/php-8.5/ext/gettext.star` 的
desc），`-lintl` 探测失败（`unable to find library -lintl`，`config.log` 第 6399 行）后改用 libc。
`-L/usr/lib` 在 x86_64 上没有库，影响是零；但这是真实的宿主路径泄漏，严格模式下会报错。
处理办法（未做）：recipe 给 `--with-gettext` 一个不会命中宿主的路径，或者把 `/usr/lib` 当作允许项。

### 4.6 `lto = "off"`：libaio 0.3.113（static）

wrapper 的调用里没有一次带 `-flto`，`.a` 里的对象没有 `.llvm.lto` 段。`lto = "off"` 的包
环境里本来就没有 LTO 参数，wrapper 拿不到也就不加，不需要额外判断。

### 4.7 meson keep-rpath 补丁接进 recipe（按 PATCHES.md §7 过渡做法）

用户定的做法：先在 prepare 里调用 `patch` 打补丁文件，补丁可以用 Spack 的。

| 改动（分支 `ccwrap-proto`） | 内容 |
| --- | --- |
| `packages/tools/meson/patches/keep-rpath-1.13.patch` | 自己写的：Spack `rpath-0.64.patch` 的上下文对不上 1.13.1（`fix_rpath` 多了 `system` 参数，位置从第 479 行移到第 833 行）。判断的变量改成 `PHPRT_KEEP_RPATH`。文件头写了来源、原因、适用版本 |
| `packages/tools/meson/meson.star` | tool 不能写 prepare（CONTRACT.md 第 1150 行），所以放在 `make` 开头：`patch -R --dry-run ... \|\| patch -s -t -N -p1 -i {package_dir}/patches/...`，再用 `grep -q PHPRT_KEEP_RPATH` 确认改上了；`tools` 加 `"patch"` |
| `packages/tools/patch/` | 新的系统工具 recipe（只检查，不下载不编译） |
| `packages/images.toml` | apt / dnf 映射各加 `patch = "patch"` |
| `src/render.rs` | 新占位符 `{package_dir}`：当前节点 recipe 所在目录（`Target.recipe` 的上级，取绝对路径） |
| `src/build.rs` | 签名：shell 命令里出现以 `/` 开头、`.patch` 结尾的词，就把该文件内容的 hash 也写进签名（产品 / dep 的 `signature` 和 `tool_signature` 都加了） |
| `src/tools.rs` | meson 不再宿主优先，只用自建的（宿主 meson 没打补丁） |
| `src/ccwrap.rs` | `PHPRT_WRAP_RPATH=1` 时设 `PHPRT_KEEP_RPATH=1` |

验证：

| 检查 | 结果 |
| --- | --- |
| 补丁对原始 1.13.1 源码 `patch --dry-run` | 通过 |
| 删掉已建的 meson 重建 | 日志里执行了 `patch` 和 `grep`，装好的 `depfixer.py` 里有 `PHPRT_KEEP_RPATH` |
| 在已打过补丁的源码目录重跑那条命令 | 退出码 0，没有 `.rej` |
| 补丁文件末尾加一行注释后 `plan` | glib 的 build_id 从 `2618f99a` 变成 `75a88124`（meson 签名变化传到了用它的 dep） |
| glib，`PHPRT_WRAP_RPATH=1`，不手工设 `PHPRT_KEEP_RPATH` | 0 条违规（§4.3 里不打补丁时是 8 条） |
| cgif，不开 wrapper（主线行为） | 0 条违规，补丁不影响不用 wrapper 的构建 |
| php@8.5 shared，`PHPRT_WRAP_RPATH=1` | 成功，49 个模块；`ldd` 里 dep 库都来自 `lib/phprt`（产品的运行时自带库），没有一个落到 `/lib64` |

还要注意：

- 签名按“词以 `/` 开头、以 `.patch` 结尾”找补丁文件，是原型的粗略做法；`{package_dir}`
  展开后是绝对路径，所以换仓库位置 build_id 会变。正式做要按相对 Package 目录的路径记。
- meson 强制自建是写死在 `src/tools.rs` 的名字判断，正式做按 TOOLCHAIN.md §3.2 的 `[runtime]`。

### 4.8 wrapper 的调用开销

本机 2026-12-30 实测，每种情况跑 200 次取平均。被编译的是一个只有一行函数的 `t.c`，
所以这是最坏情况。

| 调用 | 每次耗时 |
| --- | --- |
| `/usr/bin/true`（一次 fork + exec 的下限） | 0.6 ms |
| `/bin/sh -c :`（本机 `/bin/sh` 是 bash） | 1.2 ms |
| 直接 `clang -c -flto=thin`，30 个 `-I` | 17.1 ms |
| 经 wrapper，不开审计 | 18.2 ms（多 1.1 ms） |
| 经 wrapper，开审计 | 19.0 ms（多 1.9 ms） |
| `clang --version` 直接 / 经 wrapper（vcheck） | 13.3 / 14.2 ms |

- 每次调用多一次 sh 启动，约 1～2 ms。真实源文件编译一般要几百毫秒到几秒，占比很小。
- php@8.5 shared 一共 7449 次调用，按 2 ms 算约 15 秒 CPU 时间。make 阶段这些时间分摊到
  并发上；configure 是串行的，wrapper 的开销在这一段最明显，但没单独测。
- 能降开销的办法（都未做）：脚本用 dash 执行（本机没装）；用编译好的程序做 wrapper，
  开销接近 `true` 的 0.6 ms；审计改成只在链接或抽样时做。

Spack 的讨论（GitHub spack/spack，2026-12-30 查）：

| 编号 | 内容 |
| --- | --- |
| #25380（2021-08，评论） | haampie 测 gettext 的 configure：有 wrapper 75.0 s，换成直接链接 gcc 64.7 s，**多 16%**；mpc 多 15～20% |
| #26048（2021-09，已合并） | cc 改成 POSIX sh。dash 跑 81 s、bash 跑 104 s，原 bash 版 71 s。作者认为变慢主要来自用字符串和 IFS 模拟数组 |
| #26581（2021-10，已合并） | 优化 cc：少用 `eval`（bash / zsh 上每次很慢），`system_dir` 从占 40% 降到 4%。200 次调用 dash 0.84 s（原 1.05 s），bash 2.80 s（原 4.00 s） |
| #52227（2026-04，未关） | 默认打开 wrapper 日志的提议；顾虑是会增加 wrapper 开销 |

- Spack 没有换成编译好的程序，而是保留 sh 并持续优化脚本；现行 `cc.sh` 首行是 `#!/bin/sh -f`。
- 开销集中在 configure：configure 里多是很小的测试程序，编译本身快，wrapper 占比就高。
  phprt 的 wrapper 比 Spack 的 cc.sh 简单得多（没有路径分类和排序）。

**php@8.5 configure 实测（2026-12-30）**：同一份源码副本 `/home/z/testphp/build/cfgbench/src`，
同样的 configure 参数、`CPPFLAGS`、`-L` / rpath、`PKG_CONFIG_PATH`，交替各跑 3 次（另各有一次预热）。
脚本 `/home/z/testphp/build/cfgbench/run.sh`。

| 方式 | 第 1 次 | 第 2 次 | 第 3 次 | 平均 |
| --- | --- | --- | --- | --- |
| 不用 wrapper（LTO / lld 写在 CFLAGS / LDFLAGS） | 77.5 s | 77.9 s | 77.7 s | 77.7 s |
| 用 wrapper（不开审计和日志） | 78.9 s | 75.9 s | 78.2 s | 77.7 s |

- 差别在噪声以内（wrapper 自己的 3 次相差 3 s）。
- 一次 configure 只调用 wrapper 425 次（链接 262 次），按每次 2 ms 算不到 1 s，占 77 s 的 1% 左右。
  PHP 的 configure 有 610 条 `checking`，很多是 shell 自己的检查，不调编译器。
- 两种方式的 `checking` 输出逐行一致。
- 和 Spack 的 16% 不同，可能是因为 Spack 的 cc.sh 有 964 行、每次要做路径分类和排序。没有在同一台机器上对比，
  这只是推测。
- 当时机器负载约 3～4（`uptime`），结果只代表这台机器。

### 4.9 四种方式的 php 完整重建对比（2026-12-30）

php@8.5 shared，`--lto --toolchain clang`，每次先删 `.phprt/opt`、产品和构建目录，19 个节点全部编译、
0 复用。脚本 `crates/ccwrap/bench/php-acc.sh`（worktree）。

| 方式 | 耗时 | 模块 |
| --- | --- | --- |
| 不用 wrapper | 321.7 s | 45 |
| sh wrapper | 321.2 s | 45 |
| Rust wrapper（`acc`）直接调用 | 328.2 s | 45 |
| Rust wrapper + `qpool`（链接最多同时 4 个） | 326.6 s | 45 |

- 每种只跑一次，没测同一方式的波动；差别约 2%，不能说哪种更快。
- 第一次 direct 无效：worktree 和主仓库共用 `~/.cargo/target`，主仓库的构建覆盖了 `debug/phprt`，
  那次实际没走 wrapper。脚本改成用独立的 `~/.cargo/target-ccwrap` 后重跑。
- pool 记录：链接 1179 次（含 configure 探测，非 0 退出 185 次），排队合计 0.37 s；峰值内存中位数
  82 MB、p95 90 MB；最大的是 `sapi/cli/php` 链接 757 MB、7.7 s。

### 4.10 分层并发原型（进行中）

用户要求：依赖库按依赖关系并发；产品同一时间只跑一个；扩展在产品之后并发，同样遵守依赖；
同时最多 4 个节点。

| 改动（分支 `ccwrap-proto`） | 内容 |
| --- | --- |
| `crates/build/src/lib.rs` | `Step` 加 `after`（前置步骤下标）和 `exclusive`（产品）；`run_with` 拆出 `run_step`，`PHPRT_PARALLEL_NODES>1` 时走 `run_parallel`（`std::thread::scope` + channel）；`Handler: Sync`；`PHPRT_PARALLEL_DEBUG=1` 打印每个步骤的前置 |
| `src/build.rs` | `schedule_steps`：tool 无前置；dep 依赖 needs 里的 dep；产品依赖全部 dep、`exclusive`；standalone / shared 组件依赖产品和自己的 dep / 组件 needs。`DepHandler` 的 `active` / `active_tool` 从 `RefCell<Option<_>>` 改成按步骤 tag 的 `Mutex<BTreeMap>`。并发时每个节点的 `-j` 改成 `max(2, parallel / N)` |
| `crates/ccwrap/bench/php-waves.sh` | 完整重建对比脚本 |

`php@8.5 --component gd` 的调度（`PHPRT_PARALLEL_DEBUG=1`）：zlib → openssl → libcurl、
zlib → libpng → freetype、libunistring → libidn2 → libcurl 等链正确；产品依赖全部 21 个 dep；
ffi 依赖产品和 libffi。

已知简化：所有节点都依赖 tool 节点（patchelf），不是按实际用到的工具；`-j` 平均分配（共享 jobserver 见下）。

**实测（2026-12-30）**：php@8.5 `--component gd`（23 个节点），每次先删 opt、产品和构建目录，
脚本 `crates/ccwrap/bench/php-waves.sh`，不开 wrapper / pool。

| 方式 | 耗时 | 模块 | 编译 / 复用 |
| --- | --- | --- | --- |
| 串行（`PHPRT_PARALLEL_NODES=1`，`-j23`） | 393.1 s | 46 | 23 / 0 |
| 分层并发 4 个节点（每个 `-j5`） | 220.5 s | 46 | 23 / 0 |
| 分层并发 4 个节点，产品独占且用完整 `-j23`（依赖库 / 组件 `-j5`） | 193.4 s | 46 | 23 / 0 |

- 快了 172.5 s（44%）。
- 4 节点那次：dep 阶段 21:56:59～21:58:45 共 106 s；关键路径是 libunistring（66 s）→ libidn2 → libcurl；
  产品 97 s（21:58:45～22:00:22），ffi 5 s。
- 产品单独跑时仍是 `-j5`（`parallel / 4`）：并发版产品 97 s，串行版（`-j23`）71 s，慢 26 s。
  改成产品独占（别的节点都结束才开始、期间不开始别的节点）并用完整 `-j23` 后：产品 70 s，
  依赖库阶段 105 s（22:09:18～22:11:03），总计 193.4 s，比串行快 51%。

**共享 jobserver + wrapper 方式对比（2026-12-30）**：`PHPRT_JOBSERVER=23`，所有节点的 make / ninja
共用一个 jobserver，不再平分 `-j`；每个 make 自带一个免费令牌，所以创建 `23 - 节点数` 个令牌。
实测子 make 收到 `MAKEFLAGS=-j --jobserver-fds=7,8 --jobserver-auth=7,8`，fd 7 / 8 是同一个 pipe。
脚本 `crates/ccwrap/bench/php-modes.sh`，php@8.5 `--component gd` 完整重建，4 节点，产品独占；
pool 上限 64（只记录不限流）。按顺序跑，最后再跑一次 none 看波动。

| 方式 | 耗时 | pool 调用 |
| --- | --- | --- |
| none（不用 wrapper） | 206.9 s | — |
| direct（acc 直接 exec） | 208.2 s | — |
| poollink（链接走 client → server） | 210.2 s | 1259 |
| poolall（编译和链接都走 client → server） | 213.4 s | 8303 |
| none（重跑） | 207.4 s | — |

- 两次 none 差 0.5 s。direct 比 none 多约 1 s，poollink 多约 3 s，poolall 多约 6 s（约 3%）。
- 共享 jobserver（207 s）比平分 `-j5`（193.4 s，§4.10 上表）慢约 14 s，原因未查。
- poolall 记录到每一次调用：8303 次，运行合计 1218 s，最多同时 23 个（等于 jobserver 上限）。
  峰值内存最大：`Zend/zend_execute.o` 680 MB、`ext/opcache/jit/zend_jit.o` 425 MB、sqlite3 链接 361 MB、
  `sqlite3.o` 345 MB；耗时最长：sqlite3 链接 33 s、`sqlite3.o` 19 s、`parse_date.o` 15 s。
  这些是编译调用，只看链接（poollink）记录不到。

**不平分 `-j`，各节点完整 `-j`，jobserver 总数 = `--parallel`（2026-12-30，提交 `183a806`）**：
去掉 `PHPRT_JOBSERVER`；`PHPRT_PARALLEL_NODES>1` 时执行器用 `--parallel` 建 jobserver
（令牌 `--parallel - 节点数`，加上每个 make 的免费令牌，总数不超过 `--parallel`）。实测 4 节点时
make 收到 `MAKEFLAGS=-j --jobserver-fds=3,4 --jobserver-auth=3,4`、`CMAKE_BUILD_PARALLEL_LEVEL` 为空；
1 节点时仍是 `-j16` / `16`（原行为）。同样 5 轮（`--parallel 23`）：

| 方式 | 耗时 | pool 调用 |
| --- | --- | --- |
| none | 206.2 s | — |
| direct | 207.6 s | — |
| poollink | 209.6 s | 1259 |
| poolall | 209.6 s | 8303 |
| none（重跑） | 204.9 s | — |

- 两次 none 差 1.3 s；direct / poollink / poolall 比 none 多 1～5 s。
- 和平分 `-j5`（193.4 s）比仍慢约 12 s。拆开看：启动到第一个节点都是 12 s；产品都是 70 s；
  差在依赖库阶段（平分 105 s，共享 jobserver 117 s）。关键路径上的 libunistring 平分时 65 s、共享时 76 s：
  configure 26 s → 33 s，make + install 39 s → 43 s。configure 是串行的、不拿令牌，也慢了 7 s，
  说明是同一时段机器更忙（共享 jobserver 时别的节点能拿更多令牌、占满 CPU），不是 libunistring
  拿不到令牌。没有再细查。

**倒金字塔调度（2026-12-30，提交见 `ccwrap-proto` 最新）**：层次 = 前置最大层 + 1（没有前置是第 0 层）；
先跑第 0 层，没有可启动的第 0 层了才跑前置都已完成的下一层；同时最多 `PHPRT_PARALLEL_NODES=5` 个节点；
各节点完整 `-j`，jobserver 放 `--parallel - 节点数` 个令牌；dep 只等自己 `tools` 里的工具节点。
`PHPRT_PARALLEL_DRYRUN=1` 按上次耗时（`logs/.phprt-node-times`）打印次序和模拟时间线，不构建。

- 第一次跑退化成串行：调度器用 `try_acquire` 给节点拿令牌，jobserver 0.1.35 对 `Client::new`
  建的匿名 pipe 不支持（`unix.rs` 第 293～300 行返回 Unsupported），每次失败就只能等前一个结束。
  改成节点数只由 `PHPRT_PARALLEL_NODES` 限制、不从 jobserver 拿令牌。
- 修复后实测 php@8.5 `--component gd` 完整重建 **204.1 s**（模拟 190 s）。依赖库阶段约 118 s，
  关键路径仍是 libunistring（80 s）→ libidn2（17 s）→ libcurl；layer 1 的 openssl / sqlite 都比
  libunistring 先结束，晚启动不影响总时间。瓶颈是这条链本身的耗时，调度次序已无优化空间。

**倒金字塔 php-full-ext@8.5（2026-12-31）**：同样设置（5 节点、`--parallel 23`、无 wrapper），完整重建
**471.9 s**，94 个节点，111 个模块。依赖库阶段 0～282 s，产品 282～407 s（125 s，独占），
独立扩展 407～455 s（swoole 24 s 最长）。依赖库阶段的关键链是 openssl（118～154）→ libcurl（155～184）
→ librdkafka（188～282，94 s，最后约 80 s 只有它一个在跑）。openssl 的前置 zlib 第 8 s 就完成，
但按倒金字塔规则要等第 0 层全部启动完（约 106 s，aom 107 s、libunistring 101 s、icu 78 s 占着位置）
才启动。这个依赖图上「先跑完第 0 层」会推迟关键路径，php@8.5 那次的结论（次序已无优化空间）不适用。

**排队式 php-full-ext@8.5（2026-12-31，`PHPRT_PARALLEL_ORDER=queue`）**：按 plan 顺序，前置完成就启动，
不分层；其余设置同上。完整重建 **467.5 s**（倒金字塔 471.9 s）。openssl 第 11 s 就启动（69 s 完成），
但依赖库阶段仍到 282 s：真正的关键链是 libunistring（1～117，116 s）→ libidn2 → libcurl（133～154）
→ librdkafka（174～278）；imagemagick（171～282）同时收尾。libunistring 和 aom 在 5 节点并发下
各要 116～120 s（php@8.5 那次 libunistring 80 s），被争抢拖慢。产品 121 s，扩展到 451 s。

**排队式 + nice 加权 + `--parallel 20`（2026-12-31，`PHPRT_PARALLEL_WEIGHT=nice`）**：关键节点
（经过它的最长链 ≥ 全图最长链的 90%，按上次耗时算）普通优先级，其余 nice 10。完整重建 **470.8 s**，
复用 0。libunistring 111 s（不加权 116 s）、librdkafka 103 s（104 s），依赖库阶段仍到 280 s，没有效果。
imagemagick 的前置约 54 s 就全部完成，但按 plan 顺序 170 s 才轮到它启动（排队式模拟里也是 167 s），
它和 librdkafka 一起决定依赖库阶段结束时间。
注：第一次 nice20 测试作废：前一个被 pkill 的 phprt 没停干净，清理后又往 `.phprt/opt` 装了 openssl，
新一轮把它当成已复用。

**调度次序和让核（php-full-ext@8.5，2026-12-31，`--parallel 23`，全部完整重建、复用 0）**

| 方式 | 总耗时 |
|---|---|
| 串行（1 节点） | 1099.5 s |
| 倒金字塔，5 节点 | 471.9 s |
| 排队式（`PHPRT_PARALLEL_ORDER=queue`），5 节点 | 467.5 s |
| 排队式 + nice 加权（`PHPRT_PARALLEL_WEIGHT=nice`），`--parallel 20` | 470.8 s |
| 关键链优先（`ORDER=critical`），5 节点 | 440.0 s |
| 关键链优先 + 编译闸门（`PHPRT_PARALLEL_MAKE=3`，8 节点） | 426.1 s / 464.2 s（两次） |
| 按余量（`ORDER=slack`）+ 留名额（`PHPRT_PARALLEL_RESERVE=1`），5 节点 | 462.7 s |
| 同上 + 编译闸门，8 节点 | 448.7 s |
| 关键链优先 + 闸门 + configure 留核（`PHPRT_SERIAL_RESERVE=1`） | 434.1 s |
| 同上 + make 降 nice 10（`PHPRT_SERIAL_NICE=1`） | 429.9 s |

- 同一套设置两次差 38 s，各排法之间的差距在这个量级，单次总时间不能下结论；改看步骤统计
  （`logs/.phprt-step-stats`：每步墙钟、user+sys、最大 RSS；`logs/.phprt-sys-stats`：每秒整机 CPU、内存、
  在跑节点、扣下令牌、PSI memory）。
- 串行基准：CPU 合计约 6300 s（24 核下限约 263 s）；依赖库 configure 墙钟 292 s、平均 1.0 核，
  依赖库 make 342 s、11.1 核，产品 make 72 s、14.1 核。
- 并行时依赖库 configure 合计 703 s（平均 0.4 核），单个慢 2～7 倍（xz 8→61 s、libcurl 17→82 s），
  make 的 CPU 合计多 16%。make 占满令牌，挤掉单线程的 configure。
- 让核：configure / phpize 期间扣 1 个令牌，configure 合计 703→489 s；再把 make 降到 nice 10，
  降到 386 s（平均 0.7 核），libcurl configure 82→46 s。总时间仍在波动范围内。
- 留名额和按余量排序更慢：估算用的上次耗时本身被争抢拖慢（aom 120→192 s），一轮轮放大；
  短节点被推到最后。
- jobserver 0.1.35 对匿名 pipe 不支持 `try_acquire`，扣令牌用单独线程阻塞 `acquire_raw`，步骤结束还回。

**小配置（cgroup v2 模拟，2026-12-31）**：`systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0`
+ `taskset -c 0-3`（用户 systemd 没下放 cpuset，`AllowedCPUs` 不生效）。

- 离线模拟（串行步骤统计 + plan 依赖，流体模型）：php-full-ext 在 4 / 8 / 24 核上，
  串行 2024 / 1362 / 1071 s，8 节点 1618 / 840 / 378 s，CPU 下限 1569 / 784 / 261 s。24 核上模拟串行
  1071 s、实测 1099 s。核越少收益越小；4 核 2～3 节点、8 核约 5 节点即到顶。
- 实测 4 核 8 GB，php@8.5 `--component gd`：串行 463.6 s，分层并发（2 节点、闸门 1、留核 + nice）
  408.6 s（快 12%）。configure 合计 91→111 s、make 336→362 s：4 核上留核让出 1/4 CPU，不划算，
  收益来自 configure 与别的 make 重叠。

**内存保护（`PHPRT_MEM_GUARD=1`）和 greatsql@8.4**：每秒读 `MemAvailable` 和 PSI memory，
低于 `PHPRT_MEM_LOW_MB`（默认 4096）或 PSI some avg10 > 10 时扣 1 个令牌，高于 `PHPRT_MEM_HIGH_MB`
（默认 8192）且 PSI < 1 时还回。读的是整机数据，在 cgroup 里不准（要改看 cgroup 的 anon 和
`memory.pressure`，`memory.current` 含页缓存不能直接用）。

| `--parallel` | 总耗时 | 内存峰值 | PSI 最高 | 扣令牌 | OOM |
|---|---|---|---|---|---|
| 16（开保护） | 671.3 s | 23.8 GB | 1.9 | 0 | 无 |
| 20（开保护） | 652.3 s | 24.5 GB | 2.6 | 0 | 无 |
| 23（不开保护） | 632.9 s | 26.7 GB | 6.6 | — | 无 |

产品节点 466 s 占约 70%，单进程最大 RSS 2.1 GB。23 并发未复现 OOM，当时条件（LTO / debug /
其它占用）未查。内存保护是事后反应，几个 2 GB 级编译同时开始时来不及；按记录的每编译单元内存
预测令牌数的方案未做。
  这正是 jobserver / pool 统一发令牌要解决的问题（只剩一个节点时它能拿到全部令牌）。

## 5. 并发和内存（讨论）

问题：greatsql 这类大 C++ 项目，`--parallel` 开大时可能 OOM。本机 24 核、31 GB 内存；
phprt 的默认并发是 CPU 数 - 1（`docs/manual/USER.md` 第 48 行），也就是 23。
LTO 让最终链接也很吃内存。下面只是可选做法，未开发、未实测，需要有实际 OOM 记录后再定。

### 5.1 已有的工具，不用自己开发

| 手段 | 作用 | 限制 |
| --- | --- | --- |
| `make -l N` / `ninja -l N` | 负载高于 N 时不启动新任务 | 看的是 load average，不看内存；load 有滞后 |
| ninja job pool | 给链接单独限并发（`JOB_POOL_LINK`） | 只有 Ninja 生成器；greatsql 只在 Windows 上用 `one_job`（`cmake/mysql_add_executable.cmake` 第 167～172 行），而 phprt 用的是 Unix Makefiles（产品日志第 22 行） |
| `systemd-run --user --scope -p MemoryMax=... -p MemoryHigh=...` | cgroup 限内存；到 `MemoryHigh` 先回收、变慢，超过 `MemoryMax` 才杀 | 本机 user slice 已经有 memory 控制器；容器里能不能用要另查 |
| earlyoom / systemd-oomd | 内存快满时杀最大进程 | 只能杀，不能让任务等一等；本机没装 earlyoom |
| LTO 并行度参数（`-flto=N`、`-Wl,--thinlto-jobs=N`） | 限制链接阶段 LTO 的线程数 | 只管 LTO 那一步 |

### 5.2 wrapper 能多做什么

wrapper 经手每一次编译和链接，所以能做“按调用种类限流”，这是 make / ninja 做不到的：

- **链接单独限流**：wrapper 判断出是链接调用（原型已有 `link=1` 判断）时，先拿一个链接
  令牌（例如 `flock` 一组锁文件，或用 GNU make jobserver 的 fifo），拿不到就等。编译照常
  并发，只有大链接排队。
- **按可用内存等待**：启动前读 `/proc/meminfo` 的 `MemAvailable`，低于阈值就等一会再试。
  实现简单，但多个进程同时看到“够”会一起启动，只能缓解。
- **记录峰值内存**：wrapper 用 `/usr/bin/time -v` 之类记录每次调用的峰值 RSS，先拿到
  greatsql 哪些文件、哪个链接最吃内存的数据，再决定要不要限流、限多少。

### 5.3 倾向（未决定）

1. 先不开发。下次 greatsql OOM 时留下现场：`journalctl -k | grep -i oom`、当时的并发数、
   是编译还是链接。
2. 有了记录再选：最省事的是外面套一层 `systemd-run --user --scope -p MemoryHigh=...`，
   phprt 不用改代码；要精细控制再在 wrapper 里给链接加令牌。
3. 不自己写内存调度器。

### 5.4 用 phprt 自己做 wrapper + jobserver（讨论，2026-12-30）

**wrapper 用 phprt 二进制是否可行**（本机实测，200 次平均）：

| 程序 | 每次启动 |
| --- | --- |
| `/usr/bin/true` | 0.5 ms |
| 最小的 Rust release 程序（`cargo new` 的 hello） | 1.1 ms |
| `/bin/sh -c :`（bash） | 1.2 ms |
| `phprt --version`（release，13 MB，动态链接 5 个库） | 2.0 ms |

- 可行，但直接用现在的 `phprt` 比 sh 脚本还慢：主要是 13 MB 程序的加载和 clap 解析。
- 做法可以是 multicall：`cc` / `c++` 链接到 phprt，`main` 一开始按 `argv[0]` 判断，是编译器
  名字就直接进 wrapper 逻辑，不走 clap、不加载 recipe。这样应接近 hello 的 1.1 ms（未实测）。
  另一种是单独的小二进制 `phprt-cc`（workspace 里一个 crate）。
- 换成 Rust 的好处不在速度（§4.8 configure 实测差别在噪声内），而在：参数解析正确（不受 shell
  分词影响）、审计和日志好写、能用 jobserver。

**jobserver**（[jobserver crate 0.1.36](https://docs.rs/jobserver/latest/jobserver/)）：GNU make
jobserver 协议的 Rust 实现，本质是跨进程信号量；Unix 上用 pipe，make 4.4 起默认用命名管道
（fifo），crate 都支持。Cargo 用它和 make 互通。

| 事实 | 依据 |
| --- | --- |
| 本机 make 4.4.1，支持 fifo jobserver | `make --version` |
| 本机 ninja 1.13.1；ninja 1.13.0 起自动作为 jobserver 客户端加入 | ninja v1.13.0 release notes（“Ninja now automatically joins a GNU Make jobserver as a client”，#1139） |
| `cmake --build` 调 make / ninja，所以也能跟上 | 推断，未实测 |
| crate 已在 `Cargo.lock` 里（作为 `cc` crate 的依赖） | `Cargo.lock` 第 367 行 |
| 进程被 kill 时 crate 不会归还令牌 | crate 文档 Caveats |

能做的事：

1. **全局并发上限**：phprt 在一次 install 开头 `Client::new(N)`，用 `client.configure(&mut cmd)`
   把它传给每个节点（make 收到 `--jobserver-auth`）。所有节点、所有 make / ninja 共用 N 个令牌。
2. **并行编译多个小库**：现在执行器按顺序一个节点一个节点地跑（`crates/build/src/lib.rs`
   `run_with` 的循环），每个节点 `make -jN`。小库的 configure 是串行的，CPU 大多空着。
   有了全局令牌，执行器可以同时跑几个互不依赖的节点，总并发仍然是 N。这要改执行器（依赖图调度），
   jobserver 只保证总数不超。
3. **wrapper 按调用种类加权**：make 启动 wrapper 时已经占了一个令牌。wrapper 判断是大链接
   （尤其 LTO）时再额外拿 k-1 个令牌，等于这次链接算 k 个任务，内存大户自然变少。
   这就是 §5.2 的“链接单独限流”，换成标准协议实现。

风险和要先想清楚的：

- **死锁**：多个 wrapper 都拿了一部分额外令牌、都在等剩下的，会卡死。要么额外令牌一次性拿齐
  （拿不齐就全部放回再等），要么规定加权总数不超过 N 的一半。
- 被 kill 时令牌丢失：一次 install 结束时整个 jobserver 就作废，影响只在这一次构建内。
- `MAKEFLAGS` 现在是 phprt 直接写 `-j{parallel}`（`src/build.rs` `add_host_env`）；改成 jobserver
  后由 `client.configure` 设置，两者不能叠加。
- configure 的串行部分不受 jobserver 影响；并行小库带来的收益要靠第 2 点的执行器改动。
- 容器构建：fifo 路径要在实例里可见，`__container-exec` 是否透传要查。

用户决定（2026-12-30）：jobserver 先不开发，只作为想法记录。

原先的倾向：先在原型里把 wrapper 换成 phprt multicall，测启动时间；jobserver 先只做第 1 点
（全局上限，验证 make / ninja / cmake 都能跟上），第 2、3 点等有需求再做。

### 5.5 能不能用进程池或批量减少启动时间（讨论，2026-12-30）

本机实测（100 次平均，`t.c` 是一行函数）：

| 调用 | 每次 |
| --- | --- |
| `clang -### -c t.c`（只打印要执行的命令，不编译） | 12.7 ms |
| `clang --version` | 13.3 ms |
| `gcc --version` | 1.9 ms |
| `clang -c t.c` | 15.5 ms |
| `gcc -c t.c` | 15.9 ms |
| `clang -fno-integrated-cc1 -c t.c`（driver 再起一个 cc1 进程） | 28.5 ms |
| 100 个文件分 100 次 `clang -c` | 共 1590 ms |
| 100 个文件一次 `clang -c t1.c ... t100.c` | 共 1584 ms |

- clang 自己启动一次就要约 13 ms（Fedora 的 clang 动态链接 `libLLVM.so.21.1` 145 MB、
  `libclang-cpp.so.21.1` 66 MB）。`LD_DEBUG=statistics` 显示动态链接器只用了约 260 万个周期
  （1 ms 左右），剩下的时间花在哪里没查。
- wrapper 只多 1～2 ms（§4.8），只占一次 clang 调用的一小部分。
- 一次 clang 编 100 个文件和分 100 次编，总时间几乎一样：每个文件的固定开销不在进程启动，
  批量调用省不下来。

进程池的几种做法：

| 做法 | 能省多少 | 问题 |
| --- | --- | --- |
| 预先启动一批 wrapper 进程，调用时直接拿 | 最多省 wrapper 的 1 ms | make 每次调用都要 exec 一个程序，这个程序本身就是“客户端”，最少也要 exec 一次（`true` 是 0.5 ms）。池里的进程只能省掉客户端之后的部分 |
| 常驻的 clang 进程池 | 理论上能省 clang 的约 13 ms | clang 没有常驻 / 服务模式，一个进程只编一次；要自己改 clang 或写 libclang 前端，工作量大 |
| 批量（把多次编译合成一次 clang 调用） | 实测几乎不省 | 而且要改构建系统的调用方式，make / ninja 都是一个文件一次调用 |
| 编译缓存（sccache / ccache） | 命中时跳过 clang，整次调用只剩缓存查找 | 只对重复构建有效；phprt 已有 `PHPRT_SCCACHE=1` |

结论（未决定）：wrapper 的进程池收益最多 1 ms，不值得做；真正大头是 clang 自己的启动和
每个文件的固定开销，进程池和批量都解决不了。要减少重复构建的时间，用已有的 sccache。

前人的研究（2026-12-30 查）：

| 项目 | 做法 | 结果 |
| --- | --- | --- |
| GCC compile server（Per Bothner，Apple，GCC Summit 2003） | `cc1` 常驻，监听 Unix socket `./.cc1-server`，一个请求编一个或多个文件，头文件解析结果跨文件复用 | 论文报 3 倍提速；后来放弃。2010 年 Doug Gregor 在 cfe-dev 说“definitely been abandoned”，原因是 C / C++ 头文件的包含顺序依赖处理不完 |
| clang incremental compiler server（Reid Kleckner，Google 实习，2010） | 同样思路，想缓存解析过的头文件 | 讨论后结论是对 C++ 不可行；Chris Lattner 建议先做“常驻多线程 server + 缓存词法结果”，估计 C++ 多核能快约 20%。未进 mainline |
| zapcc（基于 clang，2018 开源） | 客户端 + 常驻 `zapccs` server，内存里缓存模板实例化等编译信息 | 针对 C++ 模板重的项目；是 clang 的深度分支，没跟上新版 clang |
| clang 的 integrated cc1（据我所知 clang 10 起默认，未核对 release notes） | driver 不再 fork 一个 cc1 进程，直接在同一进程里编译 | 本机实测：`-fno-integrated-cc1` 28.5 ms，默认 15.5 ms，一个文件省约 13 ms。这是已经做进 clang 的“省一次启动” |
| Apple clang 编译缓存（LLVM CAS，2022 起） | 依赖扫描 + 内容寻址存储，可选 daemon 协调 | 本质是带编译器集成的 ccache，省的是重复编译 |
| Bazel persistent workers | 长期运行的 worker 进程接收请求 | Java / TypeScript 等有效；C++ 工具链不支持，每个编译仍起一个新进程 |

这些研究要省的都是**编译器内部的重复工作**（重复解析头文件、重复实例化模板），而不是
wrapper 这种外层脚本的启动。省下的都在编译器里面，要改编译器本身；phprt 用的是发行版的
clang / gcc，做不了这一层。phprt 能用的现成办法是编译缓存（sccache）。

### 5.6 消除 wrapper 自身的重复启动（讨论，2026-12-30）

问题：make 每次调用编译器都要启动一次 wrapper，能不能让 wrapper 不必每次都启动。

**原理上的下限**：make 是按 `$CC` 的路径 `fork + exec` 的，exec 的那个程序就是 wrapper
（或它的客户端）。只要 wrapper 在 make 和编译器中间，每次调用至少多一次 exec。
进程池能省的只是 exec 之后的初始化，exec 本身省不掉。本机实测（300 次平均）：

| 程序 | 每次 |
| --- | --- |
| `/usr/bin/true` | 0.6 ms |
| 动态链接的最小 C 程序，`execv` 到 `true` | 0.9 ms |
| 最小的 Rust release 程序 | 1.1 ms（§5.4） |
| `sh -c 'exec true'`（现在的 wrapper 就是这种结构） | 1.8 ms |

所以 C 或 Rust 写的极简 wrapper（读环境、拼参数、`execv` 真编译器）大约多 0.3 ms，
已经接近下限；sh 脚本多约 1.2 ms。常驻的 wrapper 进程池收益不会超过这个差值，
还要多一个客户端和 socket 通信。没有找到专门做“wrapper 进程池”的项目，
Spack 的做法也只是优化脚本本身（§4.8 的 #26581）。

**完全不要 wrapper 进程**：让编译器自己读 phprt 要加的参数。clang 支持配置文件：

- 实测 `clang --config=<文件>` 会读取文件里的参数，`-flto=thin` 生效（产物有 `.llvm.lto` 段）；
  `--config-user-dir=<目录>` 会读 `<目录>/x86_64-redhat-linux-gnu-clang.cfg`。
- 但这两个都是**命令行参数**，要加在每一次调用上，等于又回到“改 `CC`”：
  `CC="clang --config=..."`，CMake 会把它拆成程序和参数，和 sccache 那样出问题
  （`src/build.rs` `Sccache::apply_launcher` 的注释）。
- 按 clang 文档，可执行文件改名或链接成 `<name>` 时会找同目录的 `<name>.cfg`；本机 Fedora
  clang 实测把 `clang` / `phprt-clang` 链接到别的目录、旁边放 `.cfg`，都没有读到，仍然用
  `/etc/clang/x86_64-redhat-linux-gnu-clang.cfg`。原因没查（可能和 Fedora 构建时设置的
  系统配置目录有关）。复制一份 clang 可执行文件（157 KB，真正的代码在 `libLLVM.so`）
  到目录里也一样没读到。
- gcc 有 `-specs=<文件>`，同样是命令行参数，没有“放在旁边就生效”的机制（未实测）。

结论（未决定）：

- 想把 wrapper 开销降到接近零，最实际的是用 C 或 Rust 写一个极简 wrapper，约 0.3 ms，
  比现在的 sh 少约 1.2 ms。§4.8 实测 php configure 用 sh 的 wrapper 都在噪声以内，
  所以现在没有改的必要。
- clang 配置文件能彻底去掉 wrapper 进程，但只有在“放在可执行文件旁边就生效”这一点在
  Fedora clang 上弄清楚之后才有用；它也只能加参数，做不了审计和日志。

## 6. 下一步

1. ~~meson 补丁接进 recipe~~（§4.7 已做，过渡做法）。
2. `-I` / `-L` / `-rpath` 正式改由 wrapper 注入，并从 `CPPFLAGS` / `LDFLAGS` 去掉（现在只有
   rpath 的调试开关，`-I` / `-L` 仍走环境）。meson 删 rpath 的问题已由第 1 步解决。
3. php 的 gettext `-L/usr/lib` 怎么处理（§4.5）。
4. 收集内存数据（§5.2 的峰值 RSS 记录），用 php 的 `--static --lto` 链接测，不用 greatsql。
5. wrapper 脚本和读取的变量进签名。

## 7. 已知问题

- 链接判断仍然粗：只看 `-c` / `-S` / `-E` / `-M`。`-shared`、`-r`（部分链接）没单独处理。
- wrapper 脚本内容和读取的变量还没进签名。所以改了 wrapper 不会触发重建，测试前要手工删
  产物和源码目录（§2）。
