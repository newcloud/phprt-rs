# Build Flow 与 Kind 分离

状态：方案，未实现。

本文只回答一个问题：

> **怎样把“这个节点是什么角色”（Kind）和“这个节点的源码怎么变成安装产物”（Build Flow）分开，让执行器不再根据文件名猜构建行为。**

本文不新增产品入口，不改命令行，不引入通用构建框架，也不重新设计 recipes DSL。
落地后要同步的现行文档见第 10 节。

---

## 1. 现状

### 1.1 Kind 现在承担两类职责

`src/recipe.rs` 的 `enum Kind { Dep, Component, Product, Tool }` 只描述角色，但
`src/build.rs` 里 Kind 同时决定了构建命令怎么生成。

| 职责 | 位置 | 属于 Kind | 说明 |
| --- | --- | --- | --- |
| 拓扑角色、needs 展开、fold/standalone 顺序 | `plan.rs::children` / `resolve` | 是 | 角色 |
| 安装前缀（`deps/`、`build/tools/`、产品树） | `build.rs` 前缀选择 | 是 | 角色 |
| 链接环境、profile env、tool env | `build.rs` 环境拼装 | 是 | 角色 |
| 产物基准目录（`prefix.join`） | `build.rs` 产物归一 | 是 | 角色 |
| 签名组成（tool 签名 / 普通签名）、rpath 部署 | `build.rs::signature`、`deploy_libs` | 是 | 角色 |
| **构建命令怎么来** | `build.rs` 的 `match target.kind` | **否** | 构建方式 |
| **工作目录语义、清理方式** | `work_dir()`、`clear_make()` | **部分** | 构建方式 |

`src/build.rs` 里那个 `match target.kind` 就是耦合点：

- `Dep`：`render::dep_configure` + `program_commands`
- `Tool`：`configure` 展开 + `make`
- `Product`：`product_configure_args` + `make`
- `Component`：`component_commands`（产品的 `profile.modes[].steps` 模板）

也就是说：**Kind 直接选择了构建流程**。同一个 `Dep` 想用 CMake，只能把 CMake 命令
塞进 `configure`/`make` 字符串里，Rust 侧完全不理解它是什么。

同一套命令拼装逻辑在 `src/render.rs` 里又写了一遍（`plan` 展示用），两份实现已经
各自演化，存在分叉风险。

### 1.2 Build Flow 现在是“字符串约定”

`Target` 的 `configure: Vec<String>` 和 `make: Vec<String>` 没有类型语义：
`configure[0]` 被当成程序名，其余是参数；`make` 的每一项原样交给 `sh -c`。

结果是 Autoconf 和 CMake 的区别只存在于字符串内容里：

```python
# zlib（Autoconf）
configure = ["./configure", "--prefix={prefix}"]
make      = ["make", "make install"]

# libzip（CMake）
configure = ["cmake", "-S", "{build}", "-B", "{build}",
             "-DCMAKE_INSTALL_PREFIX={prefix}", ...]
make      = ["cmake --build {build}", "cmake --install {build}"]
```

12 个 CMake 依赖重复了同一段骨架参数，Rust 侧没有任何地方知道“这是 CMake”。
厂商差异只能靠字符串兜底：ICU 用 `["sh", "-c", "cd source && exec ./configure ..."]`，
LuaJIT 直接只有 `make`，FrankenPHP 只有 `make`（xcaddy）。

### 1.3 执行器只能猜

因为声明里没有清理方式，`crates/build/src/lib.rs` 只能在签名变化时按文件名推断：

```rust
if !sig_ok && step.cwd.join("Makefile").is_file() {
    ui.start(index, "清理", Some("参数变化，make distclean"));
    let _ = clear_make(&step.env, &step.cwd, &mut log);
}
```

`clear_make` 里再判断一次：

```rust
let cache = cwd.join("CMakeCache.txt");
if cache.is_file() {
    // 删 CMakeCache.txt 和 CMakeFiles
}
```

这是典型的隐式猜测：

- 名字里有 `Makefile` 不等于可以用 `make distclean`（LuaJIT、lua-resty 就不是）；
- 名字里没有 `CMakeCache.txt` 不等于不需要清理；
- 猜错时 `make distclean` 失败被忽略，没人知道清理没生效。

---

## 2. 设计方向

一句话：

> **Recipe 声明“用哪种构建方式 + 该方式的参数”；Rust 的 Build Flow 实现负责解释声明并产出明确的构建操作；Executor 只执行操作。**

三个约束：

1. Kind 只描述角色。拆分后 Kind 不再参与“生成哪些构建命令”。
2. 同一个 Kind 可以用不同 Build Flow；同一个 Build Flow 可以服务不同 Kind。
3. 不为“不变的行为”发明新机制：能复用 `configure` / `make` 语义的地方就复用。

---

## 3. 职责划分

| 层 | 负责 | 不负责 |
| --- | --- | --- |
| Kind（角色） | 前缀、依赖环境、工具解析、排序、签名组成、产物基准、部署 | 构建命令 |
| Build Flow（构建方式） | configure / build / install 命令骨架、flow 参数合并、清理操作 | 角色、依赖关系、产物名 |
| Recipe | 选哪个 flow、flow 的可变参数、产物模式 | 命令骨架、清理方式 |
| Executor | 顺序执行 `Cmd`、执行显式 `clean`、失败处理、产物校验、签名落盘 | 判断“这是不是 Makefile/CMake 项目” |

产物（`artifacts`）仍由 recipe 声明：产物名和包内容强相关，flow 猜不出来。flow 只
决定“产物相对哪个前缀”，而前缀属于 Kind。

---

## 4. 契约

### 4.1 Recipe 声明

新增一个字段 `build`，值是 flow 对象。它替代 `configure` 与 `make` 这一对字符串：

```python
# Autoconf
build = autoconf(
    configure = ["--prefix={prefix}", "--disable-static"],
)

# Autoconf 的厂商变体：脚本名不同
build = autoconf(
    script = "./Configure",                 # 默认 "./configure"；可在 target(ctx) 里动态计算（如 openssl）
    configure = ["--prefix={prefix}", "no-shared"],  # 不含脚本名（见下方规则）
)

# CMake：骨架由 Rust 提供，这里只写额外参数
build = cmake(
    configure = ["-DBUILD_SHARED_LIBS=ON", "-DBUILD_TOOLS=OFF"],
)

# CMake 的构建目录不是源码目录时显式声明
build = cmake(
    build_dir = "{build}/aom-build",
    configure = ["-DCONFIG_AV1_ENCODER=1"],
)

# 通用逃生口：今天的 configure / make 原样搬进来
build = script(
    configure = ["sh", "-c", "cd source && exec ./configure --prefix={prefix} ..."],
    make = ["cd source && make", "cd source && make install"],
    clean = [],                             # 必填；空列表表示不清理
)
# 例：icu、watcher 无顶层 Makefile → clean=[]
# 例：autoconf 依赖通常 clean=["make distclean"]（由 autoconf flow 固定生成，不在 recipe 写）
```

三个 flow 的字段：

| flow | 字段 | 含义 |
| --- | --- | --- |
| `autoconf` | `script` | configure 脚本名，默认 `./configure`；`./Configure`、`./config` 用它（可由 `target(ctx)` 动态计算）。 |
| | `configure` | 追加到 configure 命令的参数（见下方规则）。 |
| `cmake` | `build_dir` | 构建目录，默认 `{build}`；aom 用 `{build}/aom-build`。支持的占位符与 `configure`/`make` 一致（至少 `{build}`、`{prefix}`、`{source}`、`{tree}`、`{dep:...}`），由现有 `render::expand` 展开。 |
| | `configure` | 追加到 `cmake` 的 `-D...` 参数。 |
| `script` | `configure` | 程序名 + 参数，语义与今天的 `configure` 完全一致。 |
| | `make` | shell 行，语义与今天的 `make` 完全一致。 |
| | `clean` | 清理命令，必填；空列表表示不清理。 |

`clean` 不开放给 `autoconf` / `cmake`：清理方式由 flow 决定（见 4.4）。需要自定义
清理的项目归 `script`，`clean` 必须写出来（可为空列表），不设默认值。

### 4.2 Rust 侧结构

新增 `src/flow/mod.rs`，输入是 recipe 声明 + 现有渲染上下文，输出是中性计划：

```rust
pub enum BuildFlow {
    Autoconf(AutoconfFlow),
    Cmake(CmakeFlow),
    Script(ScriptFlow),
}

pub struct AutoconfFlow { pub script: String, pub configure: Vec<String> }
pub struct CmakeFlow { pub build_dir: String, pub configure: Vec<String> }
pub struct ScriptFlow { pub configure: Vec<String>, pub make: Vec<String>, pub clean: Vec<String> }

pub struct FlowPlan {
    pub configure: Option<Cmd>,
    pub build: Vec<Cmd>,
    pub install: Vec<Cmd>,
    pub clean: Vec<Cmd>,
}
```

- `explain(flow, ctx) -> FlowPlan` 是唯一实现；`src/build.rs` 与 `src/render.rs` 都调用它。
- 占位符展开、feature 参数、组件追加参数仍在现有位置完成，结果作为 `configure`
  参数传进 flow；flow 不重复实现 feature 逻辑。
- `FlowPlan` 产出的 `Cmd` 复用 `phprt_build::Cmd`，Executor 不需要新类型。

各 flow 的固定骨架：

| flow | configure | build | install | clean |
| --- | --- | --- | --- | --- |
| `autoconf` | 见下方“program/args 规则” | `make` | `make install` | `make distclean` |
| `cmake` | `cmake -S {build} -B {build_dir} -DCMAKE_INSTALL_PREFIX={prefix}` + 参数 | `cmake --build {build_dir}` | `cmake --install {build_dir}` | 删 `{build_dir}/CMakeCache.txt`、`{build_dir}/CMakeFiles` |
| `script` | 声明的程序 + 参数 | 声明的 `make` 行 | 同 `make` 行 | 声明的 `clean` |

`cmake` 骨架只放这 3 项。`CMAKE_INSTALL_LIBDIR`、`CMAKE_BUILD_TYPE`、
`BUILD_SHARED_LIBS` 等留在 recipe：前两项 12 个依赖都写了，但 `BUILD_SHARED_LIBS`
有例外（libjpeg-turbo 用 `-DENABLE_SHARED=ON` / `-DENABLE_STATIC=OFF`），
`CMAKE_INSTALL_INCLUDEDIR` 也只有它有。骨架一旦包含可选项，就会变成看不见的
默认值。

#### autoconf 的 program/args 规则

`AutoconfFlow { script, configure }` 中的 `configure` 是 recipe 写的参数列表（已完成
占位符展开与 feature/额外参数拼装）。flow 解释器按以下规则生成 `configure` 命令，
保持与当前 `build.rs` / `render.rs` 一致：

1. 若 `configure` 为空（如部分产品节点把参数全部放在别处，或 `configure = []` 但
   仍需跑脚本的场景需结合 H 类实际）：产出 `Cmd::Program { program: script, args: [] }`。
   例如 php 把 `./configure` 补在代码里、recipe 只给 args 的情况，迁移时 `script`
   用默认 `./configure`，`configure` 只含参数，flow 产出 `Program { program: "./configure", args: configure }`。
2. 若 `configure` 非空且 `configure[0] == script`（字符串相等）：`program = configure[0]`，
   `args = configure[1..]`（nginx/dep 常见写法）。
3. 若 `configure` 非空但 `configure[0] != script`：按当前行为，`program = script`，
   `args = configure`（整段当参数）。这用于“recipe 只写参数、不写脚本名”的路径。

说明：`script` 可由 `target(ctx)` 在 recipe 里动态计算（如 openssl 按版本线选择
`./config`/`./Configure`），与今天把脚本名放在 `configure[0]` 的做法等价。

### 4.3 feature 参数的位置

feature 只产出 configure 参数，不产出命令、环境或步骤，所以 flow 和 feature 不重叠。
`Feature` 的字段只有 `needs` / `configure` / `configure_options` / `disable` /
`requires`，没有任何“追加一条命令”的入口。

参数向量仍按今天的顺序拼装，flow 只做两件事：接在自己的前缀参数之后，把它变成
`Cmd`。

```text
autoconf:  [script] ++ recipe.configure ++ feature_args
cmake:     [cmake, -S, {build}, -B, {build_dir}, -DCMAKE_INSTALL_PREFIX={prefix}]
           ++ recipe.configure ++ feature_args
script:    recipe.configure ++ feature_args
```

`feature_args` 继续由现有函数生成，逻辑一行不改：

| 函数 | 生成顺序 |
| --- | --- |
| `render::dep_configure` | base → 每个 feature（`BTreeMap` 字母序）：启用取 `configure`，未启用取 `disable` |
| `render::component_configure` | component.configure → 启用 feature 的 `configure` → `dep_configure` 声明的 flag |
| `render::product_configure_options` | 同一选项的多个值合并成一条参数（nginx 的 `--with-ld-opt`） |
| `render::product_configure_flags` | fold 组件的 `configure` + profile 模板 + sapi flag |

三条不变式，实现时必须守住：

1. **feature 参数永远在最后。** CMake 对同一个 `-D` 取最后一次出现的值，Autoconf
   的 `--enable-x` / `--disable-x` 也是后者生效。把 feature 参数放在 flow 骨架
   前面会反转覆盖关系。
2. **feature 遍历保持 `BTreeMap` 字母序**，不要改成声明顺序。顺序变化会让同时出现
   enable 和 disable 的配方翻转结果。
3. **`dedupe` 只保留在产品路径。** dep 路径今天不去重；给 dep 加去重会让 feature
   的覆盖参数被前面的同名参数吃掉。

feature 参数是 flow 方言：Autoconf 写 `--enable-cares`，CMake 写
`-DENABLE_OPENSSL=ON`。这一点今天已经存在，本方案不改变，也不做自动转换；
flow 与 feature 写在同一个 recipe 里，作者能看到两者是否匹配。

### 4.4 Executor 契约

`phprt_build::Step` 增加一个字段：

```rust
pub struct Step {
    // ...
    /// 签名变化时先执行；失败忽略（清理是尽力而为）。
    pub clean: Vec<Cmd>,
}
```

`run_one` 里删掉 `Makefile` 判断，改成：

```rust
if !sig_ok && !step.clean.is_empty() {
    ui.start(index, "清理", Some("参数变化，清理旧构建"));
    run_clean(&step.env, &step.cwd, &step.clean, &mut log);
}
```

`clear_make` 重命名为 `run_clean`，只保留“执行命令、失败忽略”的机制，不包含任何
文件名判断。CMake 的清理命令由 `cmake` flow 生成，不再由 Executor 探测。

补充说明：

- `script.clean=[]` 表示签名变化时不执行任何清理动作。这与当前对部分节点的“尝试
  跑 `make distclean` 但失败被忽略”的行为不同：新方案更明确，不再产生无效的失败
  日志。E 类（luajit、lua-resty-core、lrucache）迁移后写 `clean=[]` 即可。
- `clean` 只清理构建产物与缓存（如 `make distclean`、删除 `CMakeCache.txt` 等），
  **不回滚 `prepare` 产生的源码修改**（如 fold 组件的 `prepare`、`sh -c` 中对源码树的
  改动）。若某节点需要回滚 prepare，应在 `script.clean` 中显式写出，或保证 prepare
  幂等。

---

## 5. 现有 configure 声明分类

对 91 个 recipe（37 dep / 5 tool / 12 product / 37 component）逐条统计，`configure`
的写法分成 8 类。这一节回答“按类别看，方案会不会改出 bug”。

| 类别 | 数量 | 例子 | 今天的写法 | 迁移目标 |
| --- | --- | --- | --- | --- |
| A 标准 autoconf | 24 | zlib、c-ares、pcre2、nginx、autoconf | `configure[0]` 是 `./configure` | `autoconf(configure=[...])` |
| B 厂商脚本名 | 1 | openssl | `./config`（1.1.1）/ `./Configure`（3.x） | `autoconf(script=...)` |
| C CMake | 12 | libzip、brotli、aom | `configure[0]` 是 `cmake` | `cmake(configure=[...])` |
| D 自定义 shell | 2 | icu、watcher | `sh -c` 进子目录 / 直接 `g++` | `script(...)` |
| E 只有 make | 3 | luajit、lua-resty-core、lrucache | 没有 `configure` | `script(make=[...], clean=[])` |
| F 无构建 / 预编译 / 宿主 | 3 | go、perl、xcaddy | 无命令 / `go install` | `prebuilt` / 豁免 / `script` |
| G 组件参数 | 37 | gd、curl、swoole | `--with-*` / `--enable-*`，不是命令 | 不改 |
| H 产品特例 | 9 | php ×8、frankenphp | args-only / 无 `configure` | `autoconf` / `script` |

### 5.1 A 类：标准 autoconf（24 个）

低风险，但有一个必须实现的兼容规则：**`configure` 的首项是程序名**。

现状里 dep 和 nginx 把 `./configure` 写在 `configure` 列表第一项，php 是 args-only。
方案的 `autoconf` flow 把程序名移到 `script` 字段，所以迁移规则是：

- 若 `configure[0]` 等于 `script`（默认 `./configure`），剥离首项；
- 否则整段当参数。

漏掉剥离会让命令变成 `./configure ./configure --prefix=...`，报错很直接，不会静默。

### 5.2 B 类：厂商脚本名（1 个）

openssl 的脚本名在 `target(ctx)` 里按版本线切换（`./config` / `./Configure`）。
flow 声明必须允许运行时表达式，不能要求字面量。迁移时同时删掉 `configure` 首项，
否则 `./Configure` 会变成默认 `./configure` 的参数。

### 5.3 C 类：CMake（12 个）

这一类的“骨架一致”假设不成立，有三处差异：

1. **aom 用 `-B {build}/aom-build`**，`cmake --build` / `--install` 也是这个目录。
   固定 `-B {build}` 会把构建目录改了，aom 直接失败或产物路径变化。所以 `cmake`
   flow 必须有 `build_dir` 参数。
2. **libjpeg-turbo 用 `-DENABLE_SHARED=ON`**，没有 `BUILD_SHARED_LIBS`。骨架里塞
   `-DBUILD_SHARED_LIBS=ON` 会引入未验证的默认值。
3. **libtiff 的 `-DCMAKE_PREFIX_PATH={dep:jpeg};{dep:zlib}`** 是分号拼接的单参数，
   由 `{dep:}` 展开后保持原样，flow 不能按逗号或空格再切分。

另外，今天 aom 的 CMake 缓存（在 `{build}/aom-build/`）其实**从来没被清理过**：
`clear_make` 只看 `cwd/CMakeCache.txt`。新方案按 `build_dir` 清理反而修掉这个旧
问题，不算回归。

### 5.4 D 类：自定义 shell（2 个）

- icu：`configure = ["sh", "-c", "cd source && exec ./configure ..."]`，`make` 也带
  `cd source`。源码包顶层没有 `configure`，也没有 `Makefile`。
- watcher：`make` 里直接 `g++ -shared` 加两条 `install`，没有 `configure`。

两者归 `script` 后是逐字搬运，命令文本不变。风险只在“别把 `configure` 当 autoconf
参数去解释”，`script` 的语义本来就是“原样执行”。

### 5.5 E 类：只有 make（3 个）

- luajit：`make -j1 PREFIX={prefix} install`。源码顶层有 `Makefile`，但**只有
  `clean`，没有 `distclean`**。
- lua-resty-core / lrucache：`make install PREFIX=...`。`Makefile` 里同样没有
  `distclean`。

所以今天 Executor 对这三个节点签名变化时会尝试 `make distclean` 且失败被忽略，
实际上没有清理效果。迁移成 `script(clean=[])` 后，签名变化时不再尝试该无效清理，
行为更明确（不是“完全等价”的静默 no-op，而是显式不清理）。

这条不能靠推断：`clean` 必须逐项确认。凡是今天真正依赖 `make distclean` 的
autoconf 依赖，迁移时保留；没有该 target 的写空列表。

### 5.6 F 类：无构建 / 预编译 / 宿主（3 个）

- go：`prebuilt = True`，解压即安装。
- perl：`catalog` 里没有条目，只做 `feature_checks`，不下载不编译。
- xcaddy：没有 `url`，`make` 里是 `go install`，工作目录是安装前缀而不是源码目录。

“`build` 必填”必须豁免前两类，否则要给它们写假声明。xcaddy 归 `script`，但
`work_dir` 的特殊处理仍留在 Kind / 角色层，flow 不假设“工作目录一定是源码”。

### 5.7 G 类：组件参数（37 个）——最高风险

37 个组件的 `configure` 是 PHP 的 configure 参数，不是命令：

```python
# recipes/components/php/zip.star
configure = ["--with-zip={dep:libzip}"]
```

它有两种去向：

- fold：追加到产品的 `./configure`；
- standalone：作为 `{flags}` 填进产品 profile 的 `steps` 模板。

**如果实现时用“`configure` 非空就走 flow”来分派，这 37 个组件会把
`--with-zip={dep:libzip}` 当程序名执行，全部崩掉。**

防护有三层：

1. `Target::validate` 拒绝 `Kind::Component` 声明 `build`；
2. flow 分派只对 Dep / Tool / Product 生效，Component 走现有 `profile.steps`；
3. 阶段 0 的 `plan` 逐字对比会立刻暴露。

### 5.8 H 类：产品特例（9 个）

- php ×8：`configure` 是 args-only，程序名由代码补 `./configure`。
- frankenphp：`configure = []`，只有 xcaddy 的 `make`。

产品节点比 dep 多三段逻辑，flow 不能接管：

1. 参数顺序：recipe `configure` → `configure_options` → 组件 / sapi flags →
   `dedupe()`；
2. fold 组件的 `prepare` 命令（`folded_prepare_commands`）；
3. 产物收集：fold 组件产物 + 选中 sapi 的产物。

flow 只负责把“第一段 + 程序名”变成 `Cmd`，其余留在 `build.rs`。另外 `configure`
为空时必须跳过 configure 命令，不能默认跑 `./configure`（frankenphp 就是这种）。

### 5.9 feature 参数不是统一方言

`zlib-ng-compat` 的 `native-instructions` feature 写的是：

```python
feature(configure = ["-march=native"])
```

这是编译器参数，不是 configure 参数，今天会被原样追加到 `./configure` 后面。
它说明 feature 的参数是**不透明字符串**，flow 不能按 `--` / `-D` 前缀做校验或
自动转换，否则现有 recipe 会先被自己的规则判错。

---

## 6. 与 Kind 的正交性

现有 recipes 已经证明两个维度独立：

| | `autoconf` | `cmake` | `script` | `phpize`（未迁移） |
| --- | --- | --- | --- | --- |
| Dep | zlib、sqlite、pcre2、libxml2、openssl（`./Configure`） | libzip、libjpeg-turbo、brotli 等 12 个 | luajit、lua-resty-core、icu | — |
| Tool | autoconf、patchelf | — | xcaddy（`go install`）；go 是 `prebuilt`，perl 是宿主工具 | — |
| Product | php、nginx | — | frankenphp（xcaddy） | — |
| Component | — | — | 产品 `profile.modes[].steps` | php 扩展（standalone） |

`fold` 组件不产生独立 Step，`build` 声明被忽略；这是策略层行为，不属于 flow。

---

## 7. 已定决策

以下 4 点是评审时提出的分歧，这里直接给出结论。

### D1 签名会变，接受一次性重编

阶段 0 要求 flow 解释器输出与现在的命令文本**逐字相同**，因此阶段 0 不改变任何
签名，不会触发重编。

阶段 1 起迁移 recipe 时会删掉重复的骨架参数（例如 CMake 每个依赖少两行），命令
文本变化，`signature()` 结果随之变化，已有构建树会重编一次。

**不为保持签名不变而保留冗余参数**：签名本来就该反映实际命令，伪造或兼容签名会
让“改了什么才重编”这个不变量失真。

### D2 CMake 骨架保持最小，构建目录可声明

`cmake` flow 的骨架只放三项：

```text
cmake -S {build} -B {build_dir} -DCMAKE_INSTALL_PREFIX={prefix}
```

`build_dir` 默认 `{build}`，aom 显式写 `{build}/aom-build`。骨架里不再放
`CMAKE_INSTALL_LIBDIR`、`CMAKE_BUILD_TYPE`、`BUILD_SHARED_LIBS`：`BUILD_SHARED_LIBS`
在 libjpeg-turbo 上不成立（它用 `-DENABLE_SHARED=ON`），收进骨架等于给所有依赖塞
隐性默认值。

保持源码内构建（默认 `build_dir = {build}`），不统一改成 out-of-source。理由：
目录布局牵连产物路径、`copy_from`、清理策略和现有构建树，属于另一件事；把
Build Flow 抽出来时顺手改布局，会让行为变化和结构调整混在同一次提交里，无法用
diff 验证“只改了组织方式”。

清理命令跟着 `build_dir` 走，顺带修掉 aom 的缓存从来没被清过的问题。

### D3 工具不由 flow 自动注入

`tools = ["cmake"]` 继续由 recipe 声明，flow 不自动补工具。

理由：工具解析影响签名、宿主探测、bundle 覆盖和 `build/tools/` 安装，是独立机制。
flow 自动加工具会让同一份 recipe 在不同 flow 下得到不同工具集合，超出本次边界。

只加一条低成本校验：选了 `cmake` 但 `tools` 里没有 `cmake` 时在加载期报错。
现有 12 个 CMake 依赖都写了 `tools = ["cmake"]`，不会误伤。

### D4 `script` 是唯一逃生口

`autoconf` 和 `cmake` 不提供 `extra_steps` / `extra_env` / 自定义清理这类后门。
所有“不符合骨架”的情况统一用 `script`：

- ICU：`sh -c "cd source && exec ./configure ..."`
- watcher：`make` 里直接 `g++ -shared` 加 `install`
- LuaJIT：只有 `make -j1 PREFIX={prefix} install`
- lua-resty-core / lrucache：安装 Lua 文件
- xcaddy：`go install ...`（无 `url`，工作目录为安装前缀）
- FrankenPHP：xcaddy 生成的 `make` 行

`script` 的 `configure` / `make` 语义与今天完全一致，因此这几项迁移后命令文本不变。

### 补充决策

- **D5 `flow` 的缺省值**：迁移期 `build` 缺省为 `script`，行为不变；迁移完成后
  `build` 必填，`Target::validate` 拒绝没有 `build` 的 Dep/Tool/Product。分两步，
  避免一次改完全部 recipes。
- **D6 `prebuilt` 不做成 flow**：它描述“来源是官方预编译包”，是 Tool 的来源属性，
  保留现状；`prebuilt = True` 的工具不允许声明 `build`。
- **D7 Component 的 `profile.modes[].steps` 本次不动**：组件构建方式已经由产品
  profile 声明，属于“flow 由产品声明”的现有形态；收敛到 `phpize(...)` 另开提案。
- **D8 `artifacts` 留在 Target**：flow 不推断产物名，只负责命令与清理。
- **D9 `features` 不挪进 `build`**：feature 不只影响命令参数，还影响 `needs` 依赖边、
  `requires` 可用性、产品 feature 的 `configure_options`，属于求解输入。flow 只接收
  “已经算好的追加参数”，不读 `features`。
- **D10 `script` 的 `clean` 必填，没有默认值**：今天 `make distclean` 的猜测对不同
  项目结果不同（autoconf 真清理、CMake 失败、luajit / lua-resty / icu / watcher 多为
  失败被忽略的 no-op）。任何默认值都会悄悄改变某类节点的行为，所以迁移时按当前实际
  行为逐项写；迁移到显式 `clean=[]` 后不再尝试无效清理，比之前更明确。
- **D11 Component 禁止 `build`**：37 个组件的 `configure` 是 PHP 参数，不是命令；
  允许 `build` 会让分派逻辑把它们当脚本执行。`Target::validate` 直接拒绝。
- **D12 产品参数合并留在 flow 外**：`recipe.configure → configure_options →
  组件 / sapi flags → dedupe` 的顺序、以及 fold 组件的 `prepare`，都由 `build.rs`
  处理；flow 只接收最终的第一段参数和程序名。
- **D13 `build` 必填的豁免**：`prebuilt = True` 的工具和宿主工具（无 `url` 且无
  `make`，如 perl）不要求 `build`；需求里没有构建步骤可声明。
- **D14 不校验 feature 参数与 flow 的方言**：`zlib-ng-compat` 的 feature 传的是
  `-march=native`，不是 configure 参数。加前缀校验会先把现有 recipe 判错；
  feature 参数按不透明字符串原样追加。

---

## 8. 分阶段落地

每一步都能单独验收，失败可回退。

| 阶段 | 内容 | 行为变化 |
| --- | --- | --- |
| 0 | 新增 `src/flow/`、`build` 字段、`Step.clean`；缺省 `script`；`clear_make` 改为 `run_clean` | 无（命令文本逐字一致） |
| 1a | 只迁 aom，验证 `build_dir` 与清理目录 | 命令文本变，重编一次 |
| 1b | 其余 11 个 CMake 依赖改用 `cmake(...)` | 同上 |
| 2 | Autoconf 系：20 个 Dep（含 openssl 的动态 `script`）+ autoconf/patchelf 工具 + php/nginx 产品 | 同上 |
| 3 | 逃生口收敛：icu / watcher / luajit / lua-resty / xcaddy / frankenphp 显式写成 `script(...)` | 无（文本一致） |
| 4 | `build` 必填（豁免 prebuilt / 宿主工具）；Component 拒绝 `build`（`Target::validate`：`kind == Component && build.is_some()` 报错）；Executor 删除全部文件名判断 | 无 |

阶段 0 的关键验收：用同一份 recipes 分别跑旧代码和新代码的 `plan`，输出必须逐字
相同。

---

## 9. 验收

1. `plan` 输出在阶段 0 与旧实现逐字一致。
2. 阶段 1 之后，每个迁移的依赖 `plan` 输出只少了重复骨架参数，`configure` 的
   有效参数集合不变。
3. `crates/build/src/lib.rs` 中不再出现 `Makefile`、`CMakeCache.txt`、`CMakeFiles`
   字样。
4. 强制改一个构建参数（例如给某个依赖加 `-DFOO=1`），旧构建目录被清理后重编，
   清理方式与 flow 声明一致；luajit / lua-resty 这类 `clean=[]` 的节点不会再尝试
   无效的 `make distclean`。
5. `render::build` 与 `build::run` 生成的命令来自同一个 `FlowPlan`，可通过对比
   断言。
6. **feature 回归**：对所有 dep / component / product recipe，分别用「无 feature」
   「逐个单开」「全开」三种组合，导出 `Vec<Cmd>` 里的参数序列，与改动前逐字对比。
   这是“feature 没受影响”的唯一硬证据。
7. **分类抽样**：第 5 节的 8 类各抽一个节点验证——aom（`build_dir` 为 `{build}/aom-build`，`-B` 与 build/install 一致，签名变化清理该目录下缓存）、openssl（动态 `script`）、nginx（首项 `./configure` 剥离规则）、icu（`sh -c` + `clean=[]`）、luajit（`clean=[]`）、perl（无 `build` 的豁免）、gd 组件（`build` 字段被 `Target::validate` 拒绝）、frankenphp（`configure` 为空时不生成 configure 命令）。
8. 全部产品（php 各系列、nginx、frankenphp）跑一次 `plan` 不报错，组件参数合并
   结果与改动前一致。

---

## 10. 落地后要同步的现行文档

| 文档 | 要改的内容 |
| --- | --- |
| `docs/design/CONTRACT.md` | 第 6.1 节动作契约表；Dep / Tool / Product 字段表新增 `build`，删除 `configure` / `make` |
| `docs/design/RECIPES.md` | 构建方式的声明位置与 flow 可选值 |
| `docs/design/DESIGN.md` | 分层图里补 Build Flow 一层；执行器职责说明 |
| `recipes/defs.star` | 新增 `autoconf` / `cmake` / `script` 构造函数与注释；`dep` / `tool_target` / `product` 的 `configure` / `make` 参数说明 |
| `docs/agents/*` | 如果 agent 操作步骤里出现 `configure` / `make` 写法，同步成 `build` |

`docs/README.md` 的“未实现方案”表在本文落地或删除时同步更新。
