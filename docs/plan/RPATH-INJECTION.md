# 构建期 rpath 注入：LDFLAGS 与编译器包装

状态：讨论中，未定方案。本文记录问题、已查明的事实和两种方式的影响；选哪种、怎么做都在
第 5 节待定。

## 1. 问题

phprt 的原则是依赖隔离：phprt 编出的每个库单独 `ldd`（清空 `LD_LIBRARY_PATH`）时，凡是
phprt 有 dep 提供的 SONAME 都必须解析到 opt 里那个 dep，包括同一个包里的其他库。

现在 rpath 写进环境变量 `LDFLAGS`（`src/build.rs` `build_env`、`rpath_link_flags`、
`BuildEnv::prepend_rpath_prefix`；CMake 另外追加进三个 `CMAKE_*_LINKER_FLAGS`）。不读
`LDFLAGS` 的构建拿不到 rpath：

- bzip2：`Makefile-libbz2_so` 第 38 行 `.so` 链接命令没有 `$(LDFLAGS)`。recipe 里用
  `sed` 补上（临时，未定是否保留）。
- lmdb 1.0：`libraries/liblmdb/Makefile` 第 27 行 `LDFLAGS = $(THREADS)` 覆盖了环境值，
  第 91 行 `.so` 链接用的就是它。未改。
- libinjection：recipe 手写的 `$CC -shared` 原来没带 `$LDFLAGS`，已补（临时）。

## 2. 已修的相关问题（未提交）

- `rpath_link_flags` 拆成 `-Wl,--disable-new-dtags -Wl,-rpath,...` 两个参数：meson 只把
  `-Wl,-rpath` 开头的参数认作用户 rpath（meson 1.13.1 `mesonbuild/build.py` 第 2127 行），
  合写时安装被 depfixer 删掉（`scripts/depfixer.py` 第 641～645 行）。
- dep 自己的 `<prefix>/lib`、`lib64` 放到 rpath 列表最前面，和 Spack 一致
  （`lib/spack/spack/build_environment.py` 第 559～562 行）。
- sqlite 3.55.0 找到 `zlib.h` 就链 `-lz`（`autosetup/sqlite-config.tcl` 第 683～692 行），
  recipe 补 `needs = ["zlib"]`。
- 检查脚本 `tests/ci/history/20261228-vips-runtime-libs/check-opt-isolation.py`。

## 3. Spack 的做法

本地源码 `/home/z/testphp/spack`；包装脚本只有 mock 版
`var/spack/test_repos/spack_repo/builtin_mock/packages/compiler_wrapper/cc.sh`，真实版本的
差异未查。

- 目录列表写进 `SPACK_RPATH_DIRS` / `SPACK_STORE_RPATH_DIRS`（`build_environment.py`
  第 588～595 行），供包装读取。
- 包装目录前置到 `PATH`（第 806～810 行），`CC` 设为包装路径，真实编译器存在 `SPACK_CC`；
  提供 `cc`、`gcc`、`c++`、`g++`、`clang`、`ld` 等同名链接，所以 Makefile 写死 `CC=gcc`
  也会进包装；写死绝对路径时绕过。
- `cc.sh` 按参数判断模式（第 340～379 行）：`-c` / `-E` / `-S` / 版本探测不加 rpath，其余
  按链接处理，追加 dtags 和 `-Wl,-rpath,<dir>`（第 914～937 行）；用户的 `-Wl,-rpath` 和
  `-Xlinker` 会被抽出重排（第 496～720 行）。
- ccache 在包装内部最前面插入（第 952～962 行）。LTO 没有特殊处理，ar 不经包装。

## 4. 包装方式对 phprt 现有机制的影响

| 方面 | 影响 | 依据 |
| --- | --- | --- |
| toolchain 档位 | 无：包装只管链接 | `src/build.rs` 第 714～722、1253～1257 行 |
| LTO | 不需特殊处理，ar / ranlib 不经包装；LTO 下 rpath 是否生效未实测 | 第 2099～2118 行；`toolchain.toml` 第 76～95 行 |
| linker（`-fuse-ld=`） | 不冲突；bfd、mold 实测支持 `--disable-new-dtags`；lld 未测；recipe 直接调 `ld` 的情况未查 | `src/linker.rs` 第 1157～1189 行 |
| compiler | 要有保存真实编译器的变量和同名链接；CMake `CMAKE_C_COMPILER` 指向包装对探测的影响未查 | `src/build.rs` 第 2050～2094 行 |
| sccache | 串联顺序要定；可改成包装内调用 sccache，免去 `CC="sccache gcc"` 在 CMake 的问题；sccache 识别包装的行为未查 | 第 899～908、3407～3476 行 |
| 签名 | 包装路径要在规范化根下，脚本内容或版本要进签名（现在没有这个字段） | 第 2240～2262、2364～2390 行 |
| meson | **有风险**：包装注入的参数 meson 看不到；依赖以绝对 `.so` 路径出现时，其目录会被当成构建期 rpath，安装时被 depfixer 删掉。只给 `-L` / `-l` 的不受影响 | `mesonbuild/build.py` 第 2076～2095、2127 行；`depfixer.py` 第 642 行 |
| cmake | 按文档默认保留工具链插入的 rpath；源码未查 | cmake 4.3 Help `INSTALL_REMOVE_ENVIRONMENT_RPATH.rst` 第 8～15 行 |
| libtool | `make install` 的 relink 再走一次 `$CC`，要求安装步骤也带包装环境；是否一致未查 | `ltmain.sh` 第 7499～7514、10746～10792 行 |
| 产品 / 组件 | 安装后 patchelf 改写 rpath，包装在产品阶段作用有限 | `src/build.rs` 第 3724～3732、3970～4021 行 |
| cgo（FrankenPHP） | cgo 会经过包装，可执行文件多出 rpath；go 缓存影响未查 | `packages/product/frankenphp/frankenphp.star` 第 28～50 行 |

两种方式对比：

| | LDFLAGS | 包装 |
| --- | --- | --- |
| 不读 LDFLAGS 的构建 | 逐个打补丁 | 能覆盖（走 `PATH` / `CC` 时） |
| meson | 被认作用户 rpath，保留 | 有被删的风险 |
| CMake | 单独追加三个变量 | 不用追加 |
| 排查 | 参数在构建日志里可见 | 要看包装日志 |
| 复杂度 | 无新组件 | 新增脚本、真实编译器变量、签名字段 |

两者也能并存（LDFLAGS 照传，包装兜底），会出现重复的 rpath 条目；并存时 meson 风险怎么变
未分析。

## 5. 待定

- 方向：只用 LDFLAGS 加个别补丁 / 改用包装 / 两者并存。
- 选包装时：只用于 dep 还是也用于产品和组件；sccache 放在包装里面还是外面；签名字段。
- bzip2、libinjection 的临时补丁保留还是撤回。
- 第 4 节标「未查」「未测」的项。
- dep 隔离检查放进 phprt 自身（见 5.1）。

### 5.1 现有运行时审计查不出 dep 的隔离问题

`src/elf.rs` 只读 ELF 字段，检查在 `src/build.rs` `audit_runtime`。HEAD 版本做三件事：

1. product-local 下扫整个安装树，不允许残留指向 opt 的绝对 rpath（第 4044～4073 行）；
2. 入口产物（`bin/php`、扩展 `.so` 等）的 `DT_NEEDED` 和声明闭包对照（第 4115 行起）；
3. 对入口产物清空 `LD_LIBRARY_PATH` 跑 `ldd`，传递链上 dep 提供的库要落在预期目录
   （HEAD 第 4080 行起）。

漏掉的原因：

- `ldd` 从入口出发，glibc 对整条加载链用入口的 `DT_RPATH`，这份 RPATH 列着全部 dep
  目录，所以 dep 自己的 RPATH 缺了也能解析对，审计通过。
- dep 自己的 RPATH 从没单独查过；直接加载 opt 里的库（手动 `ldd`、别的程序链接）才会落到
  系统同名库。
- product-local 下库复制进 `lib/phprt` 后 rpath 改写成 `$ORIGIN`，同目录互相找到，看不出
  原始 RPATH 的缺失。

这次是 `runtime_libs` 对 libvips 本身跑 `ldd`，第一次检查到 dep 自己的 RPATH，才暴露。
现在其他 dep（openssl、glib 等）仍只由测试脚本 `check-opt-isolation.py` 检查，phprt 自身
不查。

讨论中的方向（未确认）：dep 构建完成时，对该 dep 前缀下的每个 ELF 清空
`LD_LIBRARY_PATH` 跑 `ldd`；凡是 phprt 有 dep 提供的 SONAME，必须解析到那个 dep 的前缀，
不能落到系统目录。这样和产品布局无关，编完这个 dep 就报错。待定：

- 检查放在 dep 构建完成时，还是安装后的运行时审计里对闭包里全部 dep 做；
- 「phprt 有 dep 提供的 SONAME」按本次构建的 dep 条目算，还是按 catalog 能提供的算；
- 报错还是告警，已有 opt 条目（复用、不重编）要不要也查；
- 和 `check-opt-isolation.py` 的关系（替代还是保留作测试）。

## 6. script flow dep 的审查

| dep | 链接时是否读环境 LDFLAGS | 依据 |
| --- | --- | --- |
| berkeley-db | 读 | `dist/Makefile.in` 第 71、860 行 |
| icu | 读 | `source/icudefs.mk.in` 第 158 行 |
| jbigkit | 不涉及（只出 `.a`） | recipe |
| libaio | 读 | `src/Makefile` 第 10、59 行 |
| libpq | 读 | `src/Makefile.global.in` 第 327 行，`src/Makefile.shlib` 第 261 行 |
| libtirpc | 读 | `src/Makefile.in` 第 374 行 |
| liburing | 读 | `src/Makefile` 第 50、103、106 行 |
| libuuid | 推断读（CMake，未实测） | `CMakeLists.txt` 无覆盖 |
| lmdb 0.9 | 读 | `libraries/liblmdb/Makefile` 第 69 行 |
| lmdb 1.0 | **不读** | 同文件第 27、91 行 |
| luajit | 读 | `src/Makefile` 第 192、232～233 行 |
| lua-resty-core / lua-resty-lrucache | 不涉及（纯 lua） | Makefile `install` |
| lz4 | 推断读（CMake，未实测） | `build/cmake/CMakeLists.txt` 无覆盖 |
| rapidjson | 不涉及（纯头文件） | — |
| unixodbc | 读 | `DriverManager/Makefile.in` 第 369 行 |
| watcher | 读 | recipe 手写 `$LDFLAGS` |
| bzip2 | 打补丁后读 | `Makefile-libbz2_so` 第 38 行 |
| libinjection | 补后读 | recipe |

实测（2026-12-28，四个实例：php@8.5 全组件、php@8.5 + lmdb 0.9、nginx@1.30 + naxsi、
greatsql@8.4 + `tirpc/lz4/rapidjson=source:managed`；`check-opt-isolation.py` 依次为
23/57/0、16/26/0、5/13/0、13/45/0，即 dep 前缀 / 动态 ELF / 违规）：

| dep | 实测 RPATH 首项 | 与审查一致 |
| --- | --- | --- |
| berkeley-db 5.3.28、bzip2 1.0.8（补丁后）、icu 77.1 / 73.2、libaio 0.3.113、libinjection 4.0.3（补丁后）、libpq 18.7、libtirpc 1.3.8、liburing 2.15、libuuid 1.0.3、lmdb 0.9.36、luajit 2.1、lz4 1.10.0、unixodbc 2.3.14 | 自己的 `<prefix>/lib` | 是；libuuid、lz4 的推断得到确认 |
| **lmdb 1.0.2** | **没有 RPATH / RUNPATH** | 是（不读 LDFLAGS） |
| watcher | 未测（frankenphp `plan` 要 `--php-path`） | — |
| jbigkit、rapidjson、lua-resty-* | 不涉及 | — |

- lmdb 1.0 缺 RPATH，但隔离检查是 0 违规：liblmdb 只依赖 libc，脚本按「解析到哪」检查，
  查不出「RPATH 缺自己的目录」。只有 `readelf -d` 能看出来。
- 这些 script flow dep 都是 `needs = []`，RPATH 里只有自己的 `lib` / `lib64`，没覆盖到
  「依赖其他 dep」的情况。
- nginx@1.30 + `lua-nginx-module,naxsi` 安装失败：lua-resty-core 的 recipe 把文件装进
  luajit 前缀（`PREFIX={dep:luajit}`），自己的前缀没有生成，构建后的 strip 读前缀失败
  （`src/strip.rs` 第 297～298 行）。和本文无关，原因之外未查。
- greatsql 的 bundle 默认把 `tirpc`、`lz4`、`rapidjson` 设为 `bundled`，不加
  `source:managed` 时这三个 dep 不构建。

## 7. 验证方向

- 构建拉起上面这些 dep 的实例，对实例用到的全部 opt 前缀跑 `check-opt-isolation.py`，并
  `readelf -d` 确认每个 `.so` 的 RPATH 首项是自己的 `lib`。
- 选定方式后，在开 LTO（gcc / clang）、mold / bfd、sccache 的组合下各验证一次。
