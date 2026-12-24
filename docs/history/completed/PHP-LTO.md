# PHP 产品的 GCC LTO 接入与 Zend 兼容

状态：已完成（2026-12-24）。现行行为见
[CONTRACT.md](../../design/CONTRACT.md) 的 LTO 策略、[USER.md](../../manual/USER.md)、
[PHP.md](../../manual/PHP.md) 和 [TOOLS.md](../../design/TOOLS.md)；本文记录方案取舍、
实测证据和未覆盖范围，不作实施依据。

## 1. 背景与目标

PHP 产品默认关闭 Product LTO：各 PHP Product Bundle 不配置 `[product_build.lto]`，
Product LTO 默认关闭，支持显式 `--lto` / `--no-lto`。依赖的 Build Environment LTO
继续独立按 Platform / state / CLI 解析。

当前 GCC 配方为：

```toml
[compilers.gcc.lto]
compile = ["-flto=auto", "-ffat-lto-objects"]
link = []
archive_tool = "gcc-ar"
ranlib_tool = "gcc-ranlib"
allowed_linkers = ["system", "bfd", "mold"]
excluded_arches = ["riscv64"]
```

目标：

- PHP 8.6 直接使用 phprt 统一 Product LTO 注入，不额外写 flags；
- PHP 7.4–8.5 解决 Zend GCC 全局寄存器与 LTO 冲突，保留 HYBRID VM 和全局寄存器；
- 不修改统一 LTO 模型；Product LTO 关闭时行为不变；
- 只写包级 recipe 代码，不为 PHP 在 Rust core 里增加产品专用分支。

Clang LTO 不在本方案范围（当前只有 GCC LTO 配方）。

## 2. 参考与证据

### 2.1 php-src 上游

PHP 8.4 / 8.5 的 `Zend/Zend.m4` 默认开启 GCC global register variables
（`ZEND_GCC_GLOBAL_REGS=yes`）：`Zend/zend_execute.c` 用 x86_64 的 `r14`/`r15`
保存 `execute_data` 和 opcode IP；`ext/opcache/jit/zend_jit_vm_helpers.c` 也使用同一组
全局寄存器；`Zend/zend_vm_opcodes.h` 在 `HAVE_GCC_GLOBAL_REGS` 下选择 HYBRID VM。
GCC LTO 不会把 `-ffixed-*` 约束从 LTO 对象传播到 LTO codegen，报
`global register variable follows a function definition`。

PHP 8.6（`php-8.6.0` / `php-8.6.1` 均已确认）的 `Zend/Zend.m4` 有上游修复
（PR #23602 / #23588）：扫描 `$CC` / `$CFLAGS` / `$LDFLAGS`，检测到
`-flto` / `-flto=*` 时向 `LDFLAGS` 追加当前架构的固定寄存器约束：

```text
x86_64  -> -ffixed-r14 -ffixed-r15
x86     -> -ffixed-esi -ffixed-edi
aarch64 -> -ffixed-x27 -ffixed-x28
ppc64   -> -ffixed-r14 -ffixed-r15
riscv64 -> -ffixed-x18 -ffixed-x19
```

遇到 `-fno-lto` 取消；不支持的架构报错。检测依赖 `-flto` 出现在 configure 可见的
`CFLAGS` / `LDFLAGS` 中；phprt 统一注入到环境变量，满足该条件。

### 2.2 old_phprt_version 的 PHP LTO 实验

`old_phprt_version/phprt_old/docs/LTO.md` 与
`old_phprt_version/phprt_old/bundles/php8.5/php.sh` 只让 PHP 8.5.12 本体参与
`-flto=auto`。其做法是 configure 后修改生成 Makefile，为全局寄存器文件追加
`-fno-lto`：

- `Zend/zend_execute.c`（所有版本）
- `ext/opcache/jit/zend_jit_vm_helpers.c`（8.5 存在；8.4 不存在）

并删除旧对象、grep 校验命中。旧实验验证了 PHP 本体 LTO 可以构建运行，且指出
Zend 全局寄存器是失败根因；代价是 VM 执行器两个目标文件不参与 LTO，而且不同 PHP
版本的文件集合和 Makefile 规则不同。旧文档还记录若要让执行器也参与 LTO，需关闭
GCC global registers，但会改变 VM 优化方式。

### 2.3 static-php-cli 与 Spack

- static-php-cli `v3` 没有 Unix 原生 LTO 开关；默认不启用，方向是限定作用域
  （PHP core / in-tree extensions、单工具链族、一致的 `-flto=thin`）。
  Windows 最终链接固定 `/LTCG`，并对不能与 `lld-link` 共存的 MSBuild `/GL` 库显式关闭。
- PR #1138（`feat/pgo-v3`，未合并）只有手动 `-flto` 的包级兼容补丁：
  `unixodbc` 去掉 `-flto`（libltdl 不兼容）、`liblz4` 修复 `zig-cc/clang -flto -c`
  多源文件只输出一个 `.o`、`ZigToolchain` 检测 `-flto` 后关闭 `ifunc` 探测、
  FrankenPHP 放行 CGO `-flto` 参数。没有统一 PHP LTO 机制。
- Spack PHP package（`spack/spack-packages` develop）没有 LTO variant / configure
  选项 / LTO patch，仅通用 Autotools 构建；没有可直接照搬的 PHP LTO 配方。
- php internals “LTO support” 讨论及 PHP bug #77445 / #72702 同样指向 Zend 的
  GCC global register variables；常见绕过是 `--disable-gcc-global-regs` 或排除
  global register 文件。

## 3. 候选方案与结论

### 采用的方案 A：PHP 8.6 直接统一注入

`packages/product/php-8.6/php.star` 声明 `lto = "on"`，使用 phprt GCC 统一注入；
8.6 `Zend.m4` 自动补 `-ffixed-*`。不改 profile、不写补丁。

### 采用的方案 B：PHP 7.4–8.5 在动态 profile 的 LDFLAGS 补固定寄存器

在 PHP 7.4–8.5 的 `_profile.star` 增加 `php_lto_profile(ctx)`：

- `ctx["lto"]` 为 false 时原样返回 `PROFILE`；
- 为 true 时按 `ctx["platform"]["triple"]` 选架构，通过
  `extend_profile(PROFILE, env = {"LDFLAGS": fixed})` 追加上游同款 `-ffixed-*`；
- 不支持的架构在 recipe 求值期 `fail`；
- PHP `php.star` 改为 `def target(ctx)`，声明 `lto = "on"`、
  `profile = php_lto_profile(ctx)`，其余不变。

优点：不改 core autoconf flow；不修改 Makefile；保留 HYBRID VM / global registers；
所有 PHP 对象（包括 `zend_execute.c` 和 `zend_jit_vm_helpers.c`）都参与 LTO；
与 PHP 8.6 上游行为等价。

### 对照方案 C：Makefile 追加 `-fno-lto`（未采用）

在 `autoconf.make` 命令前插入 configure 后的 `sed` / `rm` / `grep`，复刻 old_phprt。
实测 8.4 只存在 `zend_execute.c`、8.5 还存在 `zend_jit_vm_helpers.c`，版本文件集合不同；
虽然可以构建运行，但排除 VM 执行器且依赖 Makefile 文本匹配，维护成本高，因此只在
测试中验证，不作为最终实现。

### 对照方案 D：`--disable-gcc-global-regs`（未采用）

可在 LTO 打开时向 configure 传 `--disable-gcc-global-regs`，但会关闭 Zend 全局寄存器
优化（x86_64 上损失大于 LTO 收益），不采用。

### 方案 E：扩展 autoconf flow

最终不需要；现有 `extend_profile` / 动态 `env` 已足够表达方案 B，未增加 core 字段。

## 4. 实现文件

- `packages/product/php-7.4` 至 `php-8.5` 的 `_profile.star`：新增
  `php_lto_profile(ctx)` 和 `php_lto_prepare(ctx)`；
- 对应 `php.star`：`TARGET = product(...)` 改为 `def target(ctx)` 并使用
  `php_lto_profile(ctx)` / `php_lto_prepare(ctx)`，顶层 `lto = "on"`；
- PHP 7.4–8.5 自带的 libtool 1.5 在共享库链接时丢掉 `-flto` 和 `-ffixed-*`；
  `php_lto_prepare(ctx)` 在 LTO 开启时给源码 `build/ltmain.sh` 的透传列表补上
  `-flto*` / `-ffixed-*` / `-fno-lto`（与 PHP 8.6 上游一致），生成的 product libtool
  和安装后的 phpize 构建文件都复用，解决 shared opcache / 共享扩展链接失败；
- `packages/product/php-8.6/php.star`：仅 `lto = "off"` 改为 `lto = "on"`；
- PHP Product Bundle 不配置 `[product_build.lto]`，Product LTO 默认关闭，默认行为不变。

## 5. 实测记录（2026-12-24）

测试根 `/tmp/opencode/php-lto-test`（`local_build_dir` 指向
`/home/z/testphp/build`，复用 `/home/z/testphp/downloads` 和现有 opt），最小 CLI：

```bash
phprt install php@<系列> --lto --sapi cli --disable-default-component all --offline
```

结果：

| 版本 | 结果 | 证据 |
| --- | --- | --- |
| PHP 8.5.14（直接 `lto="on"`，修复前） | 失败（预期） | `global register variable follows a function definition` |
| PHP 7.4.33（方案 B） | 成功 | `bin/php -v`、`php -r` 正常；链接命令含 `-ffixed-r14 -ffixed-r15`；无 `.gnu.lto` 残留 |
| PHP 8.4.29（方案 B） | 成功 | `bin/php -v`、`php -r` 正常；Makefile `EXTRA_LDFLAGS` 含固定寄存器参数；无残留 |
| PHP 8.5.14（方案 B） | 成功 | `bin/php -v`、`php -r`、opcache 已加载；无残留 |
| PHP 8.6.1（方案 A） | 成功 | 上游 `Zend.m4` 自动追加 `-ffixed-r14 -ffixed-r15`；`bin/php -v`、json、opcache 正常；无残留 |
| PHP 8.4.29（方案 C 对照） | 成功 | 仅排除 `zend_execute.c`，其余对象有 `.gnu.lto`；无残留；未采用 |
| PHP 8.6.1 + `redis` shared 组件 | 成功 | `redis` 模块加载、`--ri redis` 正常；共享扩展链接命令含 `-flto=auto`，无残留 |
| PHP 8.6.1 默认 31 组件 `--lto --static` | 成功 | 15 个依赖 static 变体 + 31 个组件 static 编入；`ldd` 只剩 libm/libgcc_s/libc；无 `.gnu.lto` 残留 |
| PHP 8.4.29 默认 31 组件 `--lto --static`（含 shared opcache） | 成功 | `php_lto_prepare` 修补旧 libtool；opcache 链接命令含 `-flto=auto -ffixed-r14 -ffixed-r15`；`php -v` 显示 Zend OPcache，`opcache.enable_cli=1` 时 status 正常；无 `.gnu.lto` 残留 |
| PHP 8.5.14 最小 `uuid` `--lto --static` | 成功 | `--disable-default-component all --component uuid` 静态折叠 + LTO；修复 profile env 覆盖依赖 `LDFLAGS -L` 后 uuid 全部函数可用；`ldd` 只剩 libm/libgcc_s/libc，无 `.gnu.lto` 残留；记录见 `tests/ci/history/20261224-1120-php85-lto-static/` |
| PHP 8.6.1 `--lto --static` + 官方 `run-tests.php` | 通过（过滤基线） | 全量 17790 passed / 10 failed（DOM/SimpleXML/PDO_PGSQL 未编入 + zlib-ng/include 基线）；过滤未编入扩展目录和 5 个已知基线用例后 17791 passed / 0 failed / 5355 skipped / 8 expected fail |

官方测试用法（源码根目录作为 CWD，使用 `-n` 避免自定义 php.ini）：

```bash
cd /home/z/testphp/build/build-php@8.6/php/php-8.6.1
NO_INTERACTION=1 TEST_PHP_EXECUTABLE=/tmp/opencode/php-lto-static/.phprt/php-8.6.1/bin/php \
  /tmp/opencode/php-lto-static/.phprt/php-8.6.1/bin/php -n run-tests.php \
  -n -q -j24 --offline -p /tmp/opencode/php-lto-static/.phprt/php-8.6.1/bin/php .
```

记录见 `tests/ci/history/20261224-0950-php-lto-static-official/`。注意 CWD 不在源码根目录时
`open_basedir=.` 类测试会因路径基准不同失败，不是 LTO 问题；DOM / SimpleXML / PDO_PGSQL
没有进入 PHP 默认组件集合，zlib 4 项及 `Zend/tests/include_fail_during_read.phpt`
已用非 LTO 的既有 PHP 8.6.1 复现，属于环境 / zlib-ng 基线差异。

性能对比（2026-12-24，x86_64 P-core 锁核、预热、交替运行取中位数；两边同一套默认 31
组件 static CLI，依赖同为 Build Environment LTO，仅 PHP 本体 LTO 开关不同）：

| 项目 | 非 LTO | LTO | 变化 |
| --- | --- | --- | --- |
| `Zend/bench.php`（15 次） | 0.170s | 0.172s | +1.2%（慢） |
| `Zend/micro_bench.php`（5 次） | 0.743s | 0.751s | +1.1%（慢） |
| `json_encode` | 1208ms | 1205ms | -0.2% |
| `json_decode` | 1683ms | 1657ms | -1.6% |
| `mb_strtolower` | 1502ms | 1454ms | -3.2% |
| `mb_strtoupper` | 1457ms | 1552ms | +6.6%（慢） |
| `mb_substr` | 1486ms | 1489ms | +0.2% |
| `preg_match_all`（pcre.jit=1） | 959ms | 973ms | +1.4% |
| `preg_replace`（pcre.jit=1） | 738ms | 780ms | +5.7%（慢） |
| `preg_match_all` / `preg_replace`（pcre.jit=0） | 19151 / 18987ms | 19205 / 18994ms | +0.3% / 0.0% |
| `gzcompress` / `gzuncompress` | 392 / 389ms | 387 / 385ms | -1.3% / -0.9% |

结论：当前 GCC `-flto=auto -ffat-lto-objects` 对 PHP 8.6 没有整体性能加速，官方 VM 基准
约慢 1%，个别库路径（mbstring / JSON / PCRE）有正负 3~7% 分化；不能据此默认开启 PHP
Product LTO。脚本和记录见 `tests/ci/history/20261224-1015-php-lto-bench/`。

PHP 8.6.1 的 configure 仍显示
`checking whether to enable global register variables support... yes`，证明全局寄存器
保持开启；方案 B 的旧版本同样未关闭 global registers。

## 6. 未覆盖与后续

- Clang LTO / Zend TAILCALL VM 未验证，后续 Clang 方案再接；方案 B 当前只适用于
  GCC 配方，接入 Clang LTO 时需按编译器族区分是否追加固定寄存器参数；
- 未实测非 x86_64 架构（aarch64 / i386 / ppc64 / riscv64 仅按上游映射写入）；
- PHP Product Bundle 仍默认关闭 Product LTO，未改变默认安装行为；
- 已测 8.6 最小 CLI、8.6 默认组件 `--static`、8.6 shared 扩展、7.4/8.4/8.5 最小 CLI、
  8.5 最小 `--lto --static`（uuid 静态折叠）和 8.6 `--lto --static` 官方测试；
  未测 7.4～8.4 的 `--static` / 官方测试、8.0～8.3 全系列构建。

后续修改 PHP recipe 或 LTO 注入路径时，至少重跑最小 CLI 的 `--lto` / `--no-lto`
和 8.6 shared 扩展用例，并确认 Product LTO 关闭时链接命令不含 `-ffixed-*`。
