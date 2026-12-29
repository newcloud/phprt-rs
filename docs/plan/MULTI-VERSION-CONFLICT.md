# 同一运行时里同一个库的多版本冲突

状态：方案，未实现。本文只记录问题、已查明的事实和已确认的方向，不定具体方案；
声明方式、检查范围、提示怎么生成都在第 5 节列为待讨论。

## 1. 问题

一个产品的运行时里，同一个库可能出现两个版本：产品或组件自带一份（bundled），依赖
闭包里又有 phprt 编的一份（managed）。这是所有共用库的程序都会遇到的问题，不只是
PHP。按构建内核的通用能力考虑，和新增 `meson` 构建方式同一个思路：PHP 和 pcre2
只是第一个碰到的例子。

| 产品 | 自带的库 | 第二份从哪来 |
| --- | --- | --- |
| PHP（内置 pcre2 时） | `ext/pcre/pcre2lib/`：7.4 / 8.0 是 10.35，8.1 是 10.39，8.2 是 10.40，8.3 是 10.42，8.4～8.6 是 10.44 | enchant → libenchant → glib → `dep:pcre2` 10.49；FFI 加载的 libvips 同理 |
| GreatSQL | bundle `[dep_sources]` 里 `lz4` / `protobuf` / `rapidjson` / `editline` 是 `bundled` | 闭包里别的依赖也要这些库时 |

## 2. 已确认的方向

已做：PHP 各系列默认用外置 pcre2（`needs = ["pcre2"]` + `--with-external-pcre`），
`dep:pcre2` 带 `--enable-jit`；php@8.5 默认和 `--static` 已实测（`tests/ci/history/20261229-php-external-pcre/`）。
未做：和内置同版本的旧线、内置 / 外置切换、其他系列实测、冲突报错。

- 默认用外置 pcre2，默认动态链接；`--static` 时静态。
- pcre2 默认用最新版本（10.49）；补上和各系列内置同版本的旧线，用于万一不兼容时切换。
  外置后各系列都要测试。
- 内置 / 外置要能切换。
- 出现多版本冲突时直接报错，不提供跳过参数；报错必须给出能执行的处理方式，例如改用
  外置 pcre2、指定和内置相同的版本。
- 做成通用机制，不针对某个产品或某个库写死，也不放进某个产品的 domain。
- pcre2 开 JIT 对 nginx 没有影响，所以 JIT 不做成 feature（见 3.4）。

## 3. 已查明的事实

### 3.1 PHP 内置 pcre2

- `main/php_compat.h` 在 `HAVE_BUNDLED_PCRE` 时把内置 pcre2 改名成 `php_pcre2_*`，
  共 69 条，用来避免和外部 pcre2 撞名。
- 有 8 个函数没改名，`bin/php` 用原名导出（PHP 8.5.14，`nm -D` 实测）：

  ```text
  pcre2_converted_pattern_free_8          pcre2_pattern_convert_8
  pcre2_get_match_data_heapframes_size_8  pcre2_set_max_pattern_compiled_length_8
  pcre2_get_match_data_size_8             pcre2_set_max_varlookbehind_8
  pcre2_maketables_free_8                 pcre2_set_substitute_callout_8
  ```

- 静态：`libpcre2-8.a` 的 `pcre2_context.o` 同时定义 glib 要用的
  `pcre2_compile_context_create_8` 和 `pcre2_set_max_varlookbehind_8` 等，拉进来就和
  PHP 的重复（按 `nm` 推断，没有重跑链接确认）。
  [enchant-接入方案.md](enchant-接入方案.md) 第 5 节记录的冲突符号是 `pcre2_compile_8`，
  PHP 里没有这个名字，那条记录不准。
- 动态：其他库调用这 8 个函数时绑到 PHP 内置的版本。glib 2.86.5 的 `glib/gregex.c`
  没用到它们，pcre2 10.49 内部也不调用。
- 外置时的差异：
  - JIT：内置默认开（`ext/pcre/config0.m4` 第 112～113 行）；外置看库是否支持
    （第 28～55 行），而 phprt 的 pcre2 现在没开 JIT（pcre2 10.49 `configure.ac`
    第 232～235 行默认关）。
  - 头文件：`php_pcre.h` 改为包含外部 `pcre2.h`（第 20～24 行）。apcu、pcov、xhprof、
    7.4～8.4 的 opcache 用到 `php_pcre.h`；standalone 组件现在只拿到自己的依赖闭包
    （`src/build.rs` 第 580 行 `link_closure`）。
  - 编译期限制：已核对和 pcre2 configure 默认值一致（MATCH_LIMIT、HEAP_LIMIT、
    PARENS_NEST_LIMIT、LINK_SIZE、换行、MAX_VARLOOKBEHIND）。
  - LTO：外置后 pcre2 归 Build Environment LTO，不再归 `--lto`。

### 3.2 版本

- Unicode 数据随 pcre2 版本变：10.35 是 Unicode 13，10.44 是 15，10.45 是 16，
  10.48 是 17（pcre2 `ChangeLog`）。`\w`、`\p{L}` 能匹配的字符会变。
- 10.48 及以前有越界写漏洞（`ChangeLog` 10.49 第 1 条），触发条件是
  `pcre2_jit_stack_create()` / `pcre2_jit_stack_assign()`，PHP `php_pcre.c` 第 232、
  340 行调用了这两个函数。各系列内置的 pcre2 都在受影响范围内。

### 3.3 别人怎么做

- 发行版的 PHP 都用外置 pcre2：Fedora 43 `php.spec` 第 874 行、Debian 13
  `debian/rules` 第 193 行、FreeBSD ports `lang/php85`。
- php.internals 2026-12-23 的 [Unbundling PCRE2](https://externals.io/message/133532)：
  Remi Collet 支持「能拆的都拆」；Bob Weinand 反对，理由是 pcre2 小版本的 bug 修复会
  改变复杂正则的行为，内置能保证同一个 PHP 小版本行为不变。
- Spack：一个链接 / 运行范围里同一个包只允许一个节点（`concretizer:duplicates` 默认
  `minimal`）；包自带的副本去掉、改用 Spack 编的（qt-base 的 `vendor_deps_to_remove`、
  `FEATURE_system_pcre2`，mysql 的 `WITH_LZ4=system`）。Spack 的 php 包不声明 pcre2，
  没有处理这个问题。

### 3.4 nginx

phprt 编 nginx 不传 `--with-pcre-jit`，它只管 nginx 自己编 pcre 的情况
（`auto/lib/pcre/conf` 第 64～67 行）。用 PCRE2 时只看 `pcre_jit` 指令，默认 off
（`src/core/ngx_regex.c` 第 755 行）；打开时才检查库是否支持 JIT（第 776～781 行）。

### 3.5 phprt 现状

- 依赖来源按槽全局解析（`src/dep_source.rs` 第 84～125 行，对所有消费边取交集）。
  一个消费者要 `bundled`、另一个只接受 `managed` 时报来源冲突；这不是版本检查，也
  表达不出「产品用自带的、别的库用 phprt 编的」。
- `bundled` 等价于没有这个依赖（`docs/manual/USER.md` 第 570 行），phprt 不知道产品
  自带了这个库，也不知道版本。GreatSQL 的内置版本只写在注释里
  （`packages/product/greatsql/package.toml`：「24.4 与源码包内置的 protobuf 同版本」）。
- `conflicts()` 只能表达组件和父产品之间的事实（`packages/defs.star` 第 628～643 行）。
- 产品 feature 可以带 `needs` 和 `configure`（nginx 的 `xcrypt`），能用来切换内置 /
  外置。
- `--dep <槽>=<线>` 能指定版本，但 pcre2 只有 10.49 一条线。

## 4. 涉及的现有内容

- [COMPONENT-LIMITS.md](COMPONENT-LIMITS.md)：enchant 只支持 shared 的取舍，依据是
  「不为一个扩展改 PHP 的 pcre 来源」；外置成为默认后，这条依据不再成立。
- [enchant-接入方案.md](enchant-接入方案.md)：第 5 节的冲突符号要更正。
- `packages/product/php-*/ext/enchant.star`：现在是 `modes = ["shared"]`。

## 5. 待讨论

- 内置 / 外置用什么切换：产品 feature，还是依赖来源。
- 内置库和它的版本在哪里声明、什么形态；版本是否要在解压源码后和源码里的实际版本
  核对。
- 检查的范围：「一个产品的运行时」怎么界定（产品、组件、它们的依赖闭包）。
- 哪些组合算冲突：版本不同；版本相同但进同一个链接单元（`--static`、组件编进产品）。
  后者是否冲突取决于库的事实（是否改名），由谁声明。
- 处理方式怎么从数据算出来：改用外置、指定同版本（catalog 要有这条线，且满足闭包里
  所有消费者的约束）、去掉引入第二份的组件；`install` / `add` / `update` / `plan` 怎么
  给出命令；`plan --json` 怎么输出。
- GreatSQL 现有的 `bundled` 依赖要不要纳入同一机制。
- system 和 managed 混用（同一个库一份系统的、一份 phprt 编的）要不要纳入。

## 6. 验证方向

- 8 个 PHP 系列 × {10.49, 同期版本线} × {shared, `--static`}：构建通过，`preg_match`
  和 JIT（`pcre.jit=1`）可用。
- 外置后 `php@8.5 --static --component 'enchant=mode:static'` 能构建。
- 内置 pcre2 + enchant：报错，并给出可执行的处理方式；按给出的方式执行能通过。
- nginx@1.31 用开了 JIT 的 pcre2：默认行为不变。
