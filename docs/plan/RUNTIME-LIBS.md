# 给产品运行时加一个不被链接的库（如 FFI 加载的 libvips）

状态：讨论中，未定方案。本文只记录问题、已查明的事实、测试版做了什么和讨论中的方式；
第 5 节的写法都还没确认。

## 1. 问题

PHP 的 FFI 在运行时用 `dlopen` 加载库（php-vips 调用
`FFI::cdef(..., "libvips.so.42")`）。这个库不被产品或任何扩展链接，phprt 现在没有办法
把它装进实例：

- 依赖只能由产品、组件、feature 的 `needs` 引入；没有消费者就推导不出变体，也不进运行时
  库目录。
- `--dep` 是约束，不引入东西。`--dep glib=2.86` 指向没人用的依赖时，现在既不报错也不安装
  （`src/main.rs` 第 5103～5137 行只校验名字和版本线）。

FFI 要引入哪个库是用户的事，和库属于哪个产品无关；这个能力属于构建内核，PHP 只是第一个
例子。

## 2. 已查明的事实

- **FFI 能找到 phprt 的库**：`bin/php` 带 `DT_RPATH $ORIGIN/../lib/phprt`（链接用
  `--disable-new-dtags`）。glibc 的 `dlopen` 按主程序的 `DT_RPATH` 搜索，`FFI::cdef` 只写
  库名就能命中 `lib/phprt` 里的库（libsodium 实测，`LD_DEBUG=libs` 确认）。被加载库自己的
  `DT_NEEDED` 也会用主程序的 `DT_RPATH`。
- **`--static` 和这件事无关**：`--static` 只管链接进 `bin/php` 的东西，`bin/php` 仍是动态
  可执行文件（`file` 显示 dynamic），`dlopen` 照常可用。
- **product-local**：`lib/phprt` 的内容来自 `runtime_deps()`（`src/build.rs`
  `runtime_deps`），即产品和 standalone 组件的链接闭包，只收 shared 变体。
- **shared-opt**：不复制库，入口产物的 RPATH 只指向自己共享闭包的 opt 前缀。不被链接的库
  不会出现在任何 RPATH 里，`dlopen` 找不到。
- **shared-opt 下 remove 删不掉**：opt 是共享存储，`bin/php` 复用不重链，追加的 RPATH 条目
  和 opt 里的库都还在，FFI 仍能加载。这是 shared-opt 的性质，不处理。
- **依赖隔离的缺陷**（测试版暴露）：
  - meson 只把 `-Wl,-rpath` 开头的参数认作用户 rpath（meson 1.13.1
    `mesonbuild/build.py` 第 2127 行），phprt 原来合写成
    `-Wl,--disable-new-dtags,-rpath,...`，安装时被 depfixer 删掉
    （`scripts/depfixer.py` 第 641～645 行）。已改成两个参数。
  - dep 自己的 RPATH 不含自己的 `lib`，同包库单独 `ldd` 时落到系统同名库（glib 的
    `libgio` → `/lib64/libglib-2.0.so.0`，openssl 的 `libssl` → `/lib64/libcrypto.so.3`）。
    以前审计只查入口产物，没暴露。修复进行中。

## 3. 测试版（未提交）

为了验证机制，先做了「类组件」形式：

- 组件 recipe 字段 `runtime_libs = ["libvips"]`：这些 dep 和产品一起求解、共用依赖槽，固定
  shared，不参与编译链接。
- 组件 `packages/components/php/vips/`（`needs = [component("ffi")]`），`add php@8.5 vips`。
- product-local 复制进 `lib/phprt`；shared-opt 把闭包的 opt `lib` 追加到 `bin/php` 的
  RPATH；审计对这些库也跑 `ldd`。
- 新 dep：libvips 8.19.0（meson）、expat 2.11.0；glib 的 `glib-mkenums` /
  `glib-genmarshal` 改标成 `devel` 一起安装。
- 三种情况（product-local、shared-opt、`--static`）FFI 都能输出 `8.19.0`。

测试版的限制：每个库都要写一个组件包，用户能装什么受限于有没有这个包。

## 4. 类组件包还是不写包（已定：不写包）

- 写成类组件包：读包就能知道「这个库可以单独装进运行时」，但限制了用户只能装有包的库。
- 不写包：任何 dep 都能装。已选这个，测试版 vips 组件已删除，dep 包里也不加声明。

## 5. 讨论中的方式（未确认）

- **CLI**：和产品一起编用独立参数 `--runtime-lib`，不放进组件列表，见 §5.2。
- **版本**：不写 `version:` 时用 bundle `[deps] libvips` 的默认线；闭包里其他库照常用
  `--dep` 约束。
- **`--dep` 指向没人用的依赖时报错**：要做，提示改用 `--runtime-lib`，让用户区分两种用法。
- **dep 包不声明（已确认）**：不加「适合作为 runtime-lib」之类的字段；任何有 shared 产物的
  dep 都能 `--type=runtime-lib` / `--runtime-lib` 安装。
- **展示（已确认）**：`show <实例>` 在组件表之后单独打印一张 runtime-lib 表，不并进组件表。
  列为 `runtime-lib`、`version`、`path`，不加 status、SONAME。`path` 是库文件实际所在位置，
  product-local 下如 `<tree>/lib/phprt/liblmdb.so`。只列根库，不列它的闭包；没有
  runtime-lib 时不打印。shared-opt 下 `path` 显示 opt 里的真实路径，如
  `.phprt/opt/lmdb-0.9.36-1528d040/lib/liblmdb.so`（已确认）。
- 测试版的 `vips` 组件已删除（2026-12-29）。

## 5.1 两种用法（讨论中）

需求分成两种，都还没定写法：

1. **直接把 lib 装到 opt 下，不带产品。**（已实现，见 `docs/manual/USER.md` §4.9）
   - 来源：测 lmdb、libaio、libtirpc 时，只能借 php 或整个 greatsql 来编（见
     [RPATH-INJECTION.md](RPATH-INJECTION.md) 第 6 节）。dep recipe 本来就不写产品关系，
     构建工具用 `defs.star` 的 `dep()` 基线，所以单独编 dep 在内核里成立。
   - 只装进 opt，不复制，不生成入口。
   - 待定：CLI 形式；没有产品 bundle 时版本线、feature 默认值、Platform Bundle
     `[dep_options]` 从哪取；state 记在哪；装完的检查（自身 `ldd`，加 RPATH 含自己的
     `lib`，否则 lmdb 1.0 这类只依赖 libc 的库查不出来）。
2. **在一个产品里同时编一个 lib（第 5 节的 `--runtime-lib`）。**（已实现，见 `docs/manual/USER.md` §4.10）
   - 和产品一起求解、共用依赖槽，固定 shared，不参与链接。
   - product-local 下复制进 `lib/phprt`；shared-opt 下把它闭包的 opt `lib` 追加到入口
     RPATH。测试版 `runtime_libs` 已按这个做过。
   - 待定项见第 5、6 节。

### 5.2 CLI（已确认；已实现的部分见 `docs/manual/USER.md` §4.9 / §4.10，§5.5 的改动未实现）

单独装到 opt 用 `install --type=runtime-lib <包>@<线>`；`--type` 默认 `product`（已确认），现有命令不变；和产品一起编用参数 `--runtime-lib`（已确认的名字），
不写进 `--component`，也不叫 `--lib`（读起来像依赖，和 `--dep` 分不清）。

```bash
# 单独装到 opt
phprt install --type=runtime-lib lmdb               # Platform Bundle [deps] 有主线时可省略
phprt install --type=runtime-lib lmdb@0.9
phprt install --type=runtime-lib lmdb@1.0 --static
phprt install --type=runtime-lib libvips --dep glib=2.86  # 闭包里的其他库照常用 --dep 约束
phprt plan --type=runtime-lib lmdb@1.0              # 算出 opt 前缀和 build_id，不构建

# 和产品一起编
phprt install php@8.5 --runtime-lib libvips@8.19
phprt add php@8.5 --runtime-lib libvips@8.19
phprt remove php@8.5 --runtime-lib libvips
```

- **版本**：单独装时，不写 `@线` 用 Platform Bundle `[deps]` 的主线；Platform 没配这个
  槽又没写 `@线` 时报错，不默认取最新线。单独装要用到的 dep 都在 Platform Bundle
  `[deps]` 里配主线。bundle 的线不是强制，可以用 `@线` 指定别的线。和产品一起编时写
  `--runtime-lib <包>@<线>`；不写线时的取法待定。
- **形态**：已被 §5.5 取代（`--lib-variant` / `--deps-variant`）。
- **remove**：不删 opt（opt 没有 GC，也没有引用计数）。产品里的 `remove --runtime-lib` 只删
  product-local 下 `lib/phprt` 里因它复制进来的动态库。单独装没有 `remove`。
- **单独装没有 state**：不写 `.phprt/state`，没有 `scheme`、`--lock`、`update`、`remove`。
  构建记录就是 opt 条目里已有的 `build.json`（身份、工具、命令、环境、产物、依赖
  build_id，`src/build.rs` 第 2359 行）。
- **复用 opt**：是否复用由编译时的 build_id 决定，和现有 dep 一样，不另做规则。测试要
  重编时清空 opt 下的旧条目。
- **`--dep`**：只做约束；指向没人用的依赖时报错，提示改用 `--runtime-lib`。
- **`--type` 和包对不上时报错（已确认）**：提示不是固定格式，按名字去 packages 里查
  product 包和 dep 包是否存在，列出能执行的命令。例如 `install libvips@8.19` 找不到
  产品 libvips、但有 dep 包 libvips 时，提示 `phprt install --type=runtime-lib libvips@8.19`；
  反过来 `--type=runtime-lib php@8.5` 提示去掉 `--type`。两类都没有时报包不存在。
- **`--type` 的命令范围（已确认）**：`--type=runtime-lib` 只用于 `install` / `plan`；
  `show` / `remove` / `scheme` / `add` / `update` 写 `--type=runtime-lib` 报错（单独装没有
  state）。不写 `--type` 时都是 `product`。
- **主线补丁检查（已确认）**：`install --type=runtime-lib` 和产品 install 一样，在会下载或
  编译时先询问是否检查上游主线补丁（USER.md §12.1，`src/main.rs` 第 2681 行），只查本次
  闭包用到的库；`--no-refresh` / `--offline` / 非交互环境跳过，`--refresh` 强制检查。
- **值只写包名（已确认）**：`--type=runtime-lib` / `--runtime-lib` 的值是 `<包>@<线>`，
  去掉 `槽@包@线`。根包就是用户点名的包，不按 Platform 换 provider：`zlib@1.3` 装 zlib
  包，要 zlib-ng 写 `zlib-ng-compat@2.3`，不加 `--provider` 参数。闭包里其他槽照常按
  `--dep` > Platform `[deps]` > 唯一可用线选，provider 替换和产品安装一致。
- **不写线且 Platform 主线是别的包时报错（已确认）**：`install --type=runtime-lib zlib`
  时 Platform `zlib = "zlib-ng-compat@2.3"` 指的是另一个包，报错并列出两种可执行写法
  （`zlib@<线>` 和 `zlib-ng-compat@2.3`）。
- **根库的槽已在产品闭包里时报错（已确认）**：产品闭包已经有这个槽，就不能再用
  `--runtime-lib` 带它，不管绑的是同一个包还是别的包。例如产品用 zstd 时
  `--runtime-lib zstd@1.6` 报错；产品的 zlib 槽是 zlib-ng-compat 时 `--runtime-lib zlib@1.3`
  也报错。提示改用 `--dep`（如 `--dep zlib=zlib@1.3`）。根库自己的闭包和产品共用的槽
  （如 libvips 需要的 zlib）照常一起求解，不算冲突。
- **`--type=runtime-lib` 下报错的参数**：已被 §5.5 的参数归类取代。
- **`--runtime-lib` 可重复写（已确认）**，和 `--dep` 一样。
- **和产品一起装写进 state（已确认）**，`scheme` 导出时带上 `--runtime-lib`。
- **和产品一起装不写线（已确认）**：产品 bundle `[deps]` > Platform `[deps]`，都没有报错。
- **`remove` 区分组件和 runtime-lib（已确认）**：`remove php@8.5 swoole` 删组件不变；
  `remove php@8.5 --runtime-lib libvips` 删 runtime-lib，可重复。组件名改为可选，和
  `--runtime-lib` 二选一，都写或都不写报错。删 runtime-lib 不重编，按 state 重算 `lib/phprt`
  需要的文件，只删没人用的，再更新 state。shared-opt 下只更新 state，打印一行说明 RPATH
  没变。`--no-backup-php-ext-ini` 和 `--runtime-lib` 同写报错。
- **和产品共用依赖、`--static` 是否传给 runtime-lib、冲突处理**：移到
  [RUNTIME-LIB-SHARED-DEPS.md](RUNTIME-LIB-SHARED-DEPS.md) 单独讨论。
- **产品里写 `variant:static` 报错**：库不被链接、靠 `dlopen` 加载，静态库无法使用；
  `variant:` 只对单独装有意义。
- **产品里 `remove --runtime-lib` 的删除范围**：重新计算 `runtime_deps` 后，只删不再被任何闭包
  用到的文件（如 glib 仍被其他组件用到就保留），不按 lib 的闭包整个删。
- **根库写 `--dep`**：已被 §5.5 取代（根库配置不写在 `--dep` 里）。
- **组件 `runtime_libs` 字段**：已删除（recipe 字段、运行时库组件、`catalog = "<别的包>"`
  共用源码段）；复制进 `lib/phprt`、写 RPATH 的内部代码改给 `--runtime-lib` 用。

### 5.5 参数归类与根库配置（已确认，未实现）

安装目标是 product 还是 runtime-lib，只决定装到哪（product-local 复制 / 只进 opt）和有没有
state（product 能 add / remove / update / scheme）。参数能不能用看目标自己声明了什么，
不按目标类型列拒绝清单。

| 类 | 参数 | product | runtime-lib |
|---|---|---|---|
| ① 按目标声明 | `--feature` | 产品 feature | 根库 feature，如 `--feature apps` |
| | `--sapi`、`--thread-safety`、`--modules`、`--configure`、`--php-path` | 产品声明了段 / 输入才能用 | dep 没有这些段 / 输入，报错同产品：`dep:<名> 没有声明 sapi 段` |
| | `--component`、`--disable-default-component` | 产品的组件 | dep 没有组件，报错 |
| | `--static` | 「要一个静态的产品」：依赖用静态库、能 fold 的组件编进本体，不改名 | 不明确，报错并提示 `--lib-variant` / `--deps-variant` |
| | `--lib-variant shared\|static` | 产品不声明，报错 | 根库自己的库产物形态，取 dep recipe 声明的 variant |
| | `--deps-variant shared\|static` | 不开放，报错（产品用 `--static`，两边写法分开，已确认） | 闭包里依赖的形态；单个依赖例外用 `--dep <槽>=variant:` |
| ② 依赖闭包 | `--dep` | 同 | 只写根库的依赖；写根库自己报错 |
| ③ 构建策略 | `--strip` / `--lto` | 作用于产品 | 作用于根库 |
| | `--*-build-environment`、`--linker`、`--toolchain`、`--image` / `--instance` / `--instance-name` | 同 | 同（不记录） |
| ④ 下载 | `--downloads`、`--offline`、`--refresh`、`--no-refresh` 等 | 同 | 同 |
| ⑤ 依赖 state / 安装树 | `--reinstall`、`--reset`、`--lock`、`--no-backup-php-ext-ini`、`--runtime-lib` | 可用 | 报错 |
| ⑥ 全局 | `--root`、`--opt-dir`、`--global`、`--prefix`、`--parallel` 等 | 同 | 同 |

根库配置从 `--dep` 分开：版本写 `<包>@<线>`，feature 写 `--feature`，形态写 `--lib-variant`。
`--dep` 写根库自己时报错并给出新写法：

```text
error: --dep openssl 写的是本次安装的库本身；根库的配置不写在 --dep 里：
  版本:     phprt install --type=runtime-lib openssl@<线>
  feature:  --feature apps
  形态:     --lib-variant static
--dep 只写 openssl 的依赖（如 --dep zlib=...）
```

`--lib-variant` 只管根库的库产物（`.so` / `.a`），不管 `bin`；`bin` 怎么链接自己的库由上游
决定。例如 openssl 的 static 变体加 `no-shared`（`openssl-3.5+.star` 第 57～60 行），上游只产
`.a`，`bin/openssl` 只能静态链接自己的库。

```bash
phprt install --type=runtime-lib openssl@3.5                                            # libssl.so，libz.so
phprt install --type=runtime-lib openssl@3.5 --lib-variant static                       # libssl.a，libz.so
phprt install --type=runtime-lib openssl@3.5 --lib-variant static --deps-variant static # libssl.a，libz.a
phprt install --type=runtime-lib openssl@3.5 --deps-variant static                      # libssl.so 里带 zlib
```

最后一行（根库 shared、闭包 static）这次就做（已确认）：
- static 变体的 dep 已统一加 `-fPIC`（`src/build.rs` 第 2378～2388 行 `add_static_pic`，注释
  「静态库要能链进共享库」）；闭包 opt 前缀里只有 `.a`，链接器经 `-L` 只能找到它，和产品
  `--static` 同一个机制。
- 要改的是 `lib_variant_requests`：现在根库和闭包同一个形态，改成根库按 `--lib-variant`、
  闭包按 `--deps-variant`。
- 安装后检查加一条：闭包里 static 依赖提供的 SONAME 不能出现在根库产物的 `DT_NEEDED` 里
  （上游绕过 opt 的 `.a` 去链系统 `libz.so` 时报错，不静默退回动态）。

和产品一起装时 `--runtime-lib` 值上的属性（已确认）：只能写 `feature:` 和 `deps-variant:`，
其他一律报错并说明原因：

| 属性 | 原因 |
|---|---|
| `version:` | 和 `@线` 重复 |
| `lib-variant:` / `variant:` | 根库固定 shared，`dlopen` 只能加载 `.so` |
| `source:` | 根库必须由 phprt 构建，`bundled` / `system` 没意义 |
| `provider:` | 值本身已经是包名 |
| `dep:x[...]` | 闭包和产品一起求解，一个依赖只有一个结果，约束写 `--dep` |

`add php@8.5 --runtime-lib <包>@<线>` 保留（已确认）：product 有 state，能持续 add / remove /
update / scheme；add 和 remove 对称，都只重新整理运行时布局、不重编产品。`update` 保留 state
里的 runtime-lib（产品目标的 `runtime_libs` 来自 `project.runtime_libs`，和本次命令写没写
`--runtime-lib` 无关）；`--reset` 清空（`reset_to_defaults`），和「按默认配置重装」一致。

开发时一起修：
- `libinstall::check_static` 只查 `lib` 下 `.a` / `.so`，不查 `bin`；static 条目的 `bin`
  动态 ELF 也要过 RPATH / ldd 检查。
- 撤掉没被要求的报错：`plan --json`、`add` / `remove --runtime-lib` 拒绝 `--force`、
  `remove --runtime-lib <包>@<线>` 写线报错。
- review 结论：`ensure_runtime_lib` 不再用字符串替换改写报错；`remove` 不用 `#[arg(skip)]`
  字段传参；组件名位置参数改 `Option` 并由 clap 表达二选一；三处 `runtime_lib` 参数合成一个
  参数组；buildenv 不反查 CLI 命令；`append_runtime_lib_scheme` 的注释补出处
  （`src/marker.rs` inputs 指纹序列化整个节点，含产品 `runtime_libs`）。
- `packages/dep/libvips/libvips.star` 第 1 行注释还写着 component:vips 的 runtime_libs。

### 5.3 安装后检查（单独装已实现；产品构建里的 dep 未接入）

检查对象是 dep 的 opt 前缀本身，不是产品入口；所以它不只服务 `--type=runtime-lib`，产品构建里的每个
dep 也同样适用（即 [RPATH-INJECTION.md](RPATH-INJECTION.md) §5.1）。只在这次真正编译
时做；复用的 opt 条目不再检查（测试时清空 opt 即可重查）。

shared 变体，对前缀下 `lib`、`lib64`、`bin` 里每个动态 ELF：

1. **RPATH 含自己的 `lib`**（有 `lib64` 时也含）：读 `DT_RPATH`，不跑 `ldd`。这条专门
   抓 lmdb 1.0：它只依赖 libc，`ldd` 永远解析得对。
2. **不允许 `DT_RUNPATH`**：phprt 链接用 `--disable-new-dtags`，出现 RUNPATH 说明构建
   绕过了注入；RUNPATH 不传递给间接依赖。
3. **直接依赖的 RPATH**：`DT_NEEDED` 里由本次闭包某个 dep 提供的 SONAME，那个 dep 的
   `lib` 必须在 RPATH 里。读 ELF 就能判断，和第 1 条一起给出缺哪个目录。
4. **加载验证**：清空 `LD_LIBRARY_PATH` 跑 `ldd`，闭包里 dep 提供的 SONAME 必须落在该
   dep 前缀；出现 `not found` 报错。
5. **落到系统的库逐条列出**：不报错（libc、libm、libpthread 本来就来自系统）。

static 变体：前缀里有 `.a`、没有 `.so`；没有可 `ldd` 的产物，第 1～5 条不做。

查不出的情况：sqlite 那类「闭包里没有 zlib，却找到系统 `zlib.h` 偷偷链 `-lz`」。
`ldd` 结果是 `/lib64/libz.so.1`，第 4 条只认闭包里的 dep，判不出这是违规。要查得先知道
「哪些 SONAME 是 phprt 有 recipe 能提供的」，而 SONAME 只有编出来才知道，现在没有这份
数据。第 5 条的列表至少让它在输出里可见。

待定：

- 第 1～4 条违规是报错还是告警（原则上是隔离违规，倾向报错）。
- 第 5 条的「系统 SONAME 对照表」要不要做、怎么维护。
- 输出：单独装没有 state，检查结果打印在安装输出里，是否另写进 opt 条目（如
  `build.json` 旁）。

### 5.4 其他待定

- 现在不往 Platform Bundle 加主线；测试单独装时一律写 `@线`。
- 以后加主线时要注意，它会影响产品求解：优先级是 Product > Platform（USER.md 第 683
  行），产品 bundle 没写这个槽时会用 Platform 的线；这条线不在产品 / 组件允许的线里就
  报错（`src/bind.rs` 第 1021～1028 行，SOLVER.md 第 133 行），不再走「自动使用唯一可用
  线」。所以加线后要对所有产品系列跑 `plan` 验证（`recipe_smoke`
  `every_product_series_plans`）。
- 单独装时 feature 默认值取 Platform Bundle `[dep_options]`。
- `show --type=runtime-lib` / `list` 要不要有：没有 state，只能按 `plan` 算出的 build_id 去 opt 找
  `build.json`。

## 6. 待讨论

- 第 5 节每一项的最终写法。
- state 里怎么记录哪些库是根（`remove` 只删根，`scheme` 导出，`update` 保留）。
- `list` 的展示范围。
- 和 [MULTI-VERSION-CONFLICT.md](MULTI-VERSION-CONFLICT.md) 的关系：`--type=runtime-lib libvips` 把
  glib → pcre2 带进同一个运行时，PHP 用内置 pcre2 时就是第二个真实冲突场景。
