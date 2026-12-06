# 构建方式选择与 PHP 静态编译支持方案

状态：方案，未实现。

## 一、问题

当前 phprt 已经把构建流程声明为 Autoconf、CMake、Script 三种 Build Flow。

但目前 `artifacts` 是 Target 级别的固定列表，没有表达不同构建方式对应不同产物的能力。

例如 OpenSSL：

- 动态库构建产生 `libssl.so`、`libcrypto.so`。
- 静态库构建产生 `libssl.a`、`libcrypto.a`。

为了支持 PHP 静态编译，需要区分「依赖库的构建方式」和「PHP 产品自身的构建目标」，
不能把 PHP 依赖静态链接和 PHP 自身生成静态库混为一谈。

## 二、三个「static」拆开

讨论里出现过三个含义不同的「static」，必须先拆开，否则 state 存什么、签名怎么算都会乱。

| 维度 | 现状 | 回答的问题 |
| --- | --- | --- |
| ① 组件挂载方式 | `ComponentState.mode` 已有（`static`=fold 编进本体 / `shared`=standalone 独立 .so） | 扩展编进 php 本体，还是独立 `.so` |
| ② dep 构建方式 | `DepState` 没有这个字段，本方案新增 | dep 产 `.a` 还是 `.so`（还是 both） |
| ③ php 链接方式 | 全新，目前不存在 | php 二进制链接某个 dep 时静态链还是动态链 |

维度③才是「PHP 静态编译」真正的落点。本方案对它的实现方式是：**让相关 dep 静态构建
（只产/只装 `.a`），链接层不改**。php 链接 dep 靠 `dep_configure` 传的 `--with-xxx={dep:xxx}`
前缀，只要 `prefix/lib` 里只有 `libxxx.a`，php 的 configure 脚本生成的 `-lxxx` 自然命中
`.a`，不需要在链接层注入 `-Wl,-Bstatic`。

刻意**不**做 `-Bstatic` / `-Bdynamic` 自动包裹：它影响后面所有 `-l`、配对位置脆弱，
而且需要 phprt 感知「php 链接了哪些 dep、哪些要静态」，复杂度和出错面远高于「dep 静态构建」。

## 三、Recipe 声明构建方式

在现有 Autoconf、CMake、Script Build Flow 中增加 `shared` 和 `static` 两种构建方式声明。

不提供隐式默认参数。每个 Build Flow 显式声明项目支持的构建方式及其参数和产物；不同
项目的参数可能不同，因此不由 phprt 自动猜测。

### 产物分成两层：基础产物 + 按方式的产物

`artifacts` 目前是 Target 级别的固定列表，用于构建后的产物存在性检查，也承载了
「头文件、pkg-config、bin」这类**不随构建方式变**的产物。这些不能塞进 shared / static，
否则会丢掉模式无关产物的表达能力。

因此保留 Target 级的 `artifacts` 作为**基础产物**——它就是
`dep(...)` / `tool_target(...)` / `product(...)` 上现有的 `artifacts` 参数，不搬进
`build = autoconf(...)` 声明里；shared / static 在 `build` 声明里各自写**按方式的额外
产物**。最终产物 = 基础产物 ∪ 选中方式的产物。不参与 shared / static 选择的依赖
（纯静态库、纯 header 依赖、工具）继续用基础 `artifacts`，零迁移负担。

### 1. Autoconf

```python
build = autoconf(
    script = "./configure",
    configure = [
        "--prefix={prefix}",
        "--libdir={prefix}/lib",
    ],
    make = [
        "make",
        "make install",
    ],

    # 基础产物（如头文件）不在 build 里，写在 dep(...) 的 artifacts 参数上

    shared = {
        "on": ["--enable-shared"],
        "off": ["--disable-shared"],
        "artifacts": [
            "lib/libssl.so",
            "lib/libcrypto.so",
        ],
    },

    static = {
        "on": ["--enable-static"],
        "off": ["--disable-static"],
        "artifacts": [
            "lib/libssl.a",
            "lib/libcrypto.a",
        ],
    },
)
```

`on` 和 `off` 都是 Recipe 主动声明的参数列表。空列表（或没写该字段，二者等价）表示
「不追加任何参数」；`off` 为空表示该方式不选时不追加关闭参数。

### 2. CMake

CMake 同样主动声明：

```python
build = cmake(
    configure = [
        "-DCMAKE_BUILD_TYPE=Release",
        "-DCMAKE_INSTALL_LIBDIR=lib",
    ],

    shared = {
        "on": ["-DBUILD_SHARED_LIBS=ON"],
        "off": ["-DBUILD_SHARED_LIBS=OFF"],
        "artifacts": ["lib/libfoo.so"],
    },

    static = {
        "on": ["-DBUILD_SHARED_LIBS=OFF"],
        "off": ["-DBUILD_SHARED_LIBS=ON"],
        "artifacts": ["lib/libfoo.a"],
    },
)
```

注意：`BUILD_SHARED_LIBS` 是**互斥开关**，shared / static 二选一。要同时产两种库的
CMake 项目通常需要两个独立开关或分两次 configure，这属于第六节的 `shared+static`
（待定）范畴，第一阶段不涉及。

### 3. Script

Script 没有统一的构建系统，完全由 Recipe 声明：

```python
build = script(
    configure = [
        "./configure",
        "--prefix={prefix}",
    ],
    make = [
        "make",
        "make install",
    ],
    clean = [],

    shared = {
        "on": ["--enable-shared"],
        "off": ["--disable-shared"],
        "artifacts": ["lib/libfoo.so"],
    },

    static = {
        "on": ["--enable-static"],
        "off": ["--disable-static"],
        "artifacts": ["lib/libfoo.a"],
    },
)
```

Script 的 `on` / `off` 参数用于其 configure 命令。没有 configure 阶段的特殊 Script 流程，
构建方式参数应由该流程自己的命令声明消费。

### 4. 声明约束

- `shared`、`static` 分别代表两种独立的构建能力。
- Recipe 只声明项目实际支持的能力；不支持某种方式就不声明该字段。
- 用户选择了未声明的构建方式，解析阶段必须报错。
- 不提供 Autoconf、CMake 的隐式参数。
- 基础 `artifacts` 始终存在；shared / static 的 `artifacts` 是选中后的追加产物。

## 四、构建方式的选择权：bundle / CLI / state

Recipe 只声明能力，不决定用户使用哪种方式。构建方式由使用层决定，并按
「结果」和「意向」分开记录。

### dep_build_type 的取值

| 取值 | 含义 |
| --- | --- |
| `shared` | 动态库（默认） |
| `static` | 静态库 |
| `shared+static` | shared 构建时同时产 static 库（**待定**，见第六节） |

### bundle：静态默认值（可提交）

- 组件：`[default_components]` / `[component_presets]` 里写 `mode = "static"`，逐组件。
  麻烦，但 bundle 是「团队共享的显式默认」，显式就该麻烦。
- dep：新增 bundle 键 `dep_build_type = "static"`，作为 dep 的全局默认。

### CLI：一次性意向 + 逐条覆盖

- `--static`：能力感知的全局意向，见第五节。
- 逐条覆盖（如 `--component 'curl=mode:shared'`）在 `--static` 展开之后生效。

### state：结果与意向分离

- **结果**：`DepState` 增加 `build_type` 字段（实际装成什么），`ComponentState.mode` 已有。
  供 `--lock` 精确复现，参与构建签名。
- **意向**：state 顶层增加 `default_static = true` 之类的标记，记录「上次 install 用了
  `--static`」，只用于后续 `add` / `remove` 的默认 mode。

意向**不是硬约束**：`add php@8.5 ffi` 默认 static，`add php@8.5 ffi=mode:shared` 显式覆盖。
它和现有 `default_mode` 是同一种东西——「默认值的又一个来源」。意向**不进 scheme 指纹**
（只影响未来 add 的默认，不描述「已装内容是什么」），否则 `add` 一个新组件就让整个
scheme 变，触发不必要的重装判断。

## 五、`--static` 的展开语义

`--static` 是一个「能力感知的全局意向」，解析时**展开成逐条选择**，不作为一个 token
到处传：

1. 有 `static` 能力的 dep → `build_type = static`（static-only，只产/只装 `.a`）。
2. 有 fold（static）能力的组件 → `mode = static`（fold 编进本体）。
3. 没声明 static / fold 能力的，保持现状（动态）。
4. **不碰 php 自身的 `libphp.a`**：embed SAPI 仍由第八节显式声明决定，`--static` 不触发它。

展开后逐条覆盖（`--component ...=mode:shared`）再套用，走现有 `default_mode` 优先级，
不引入新的优先级层。

## 六、同时产出两种库：`shared+static`（待定）

`dep_build_type = "shared+static"` 表示「shared 构建时同时产 static 库」。它的配套机制是
在 `shared` 声明里写 `also_static = True` 表示项目支持这种同时产出。

```python
shared = {
    "on": ["--enable-shared"],
    "off": ["--disable-shared"],
    "artifacts": ["lib/libssl.so", "lib/libcrypto.so"],
    "also_static": True,   # 选 shared 时也同时产 static 库（OpenSSL 支持）
},
static = {
    "on": ["--enable-static"],
    "off": ["--disable-static"],
    "artifacts": ["lib/libssl.a", "lib/libcrypto.a"],
},
```

规则：`shared+static` 只对声明了 `also_static` 的项目生效，否则解析阶段报错。

**权衡（当前不做决策）：**

- 砍掉的理由：dep 装在 `.phprt/<产品>-<版本>/deps/` 是**产品私有**的，没有跨产品共享；
  产品内「同一 dep 同时被 fold 组件和 standalone 组件消费」罕见，且 php 本体静态链
  某库的符号、standalone .so 又动态链同一库会**符号重复/冲突**；「预先产 both 避免重编」
  也不成立（build_type 变化本来就必须重编 + 清前缀）。所以它在当前模型下接近鸡肋。
- 保留的理由：它保留了「用户主动选择 both」的灵活性，是将来**跨产品共享 dep**
  （同一份 openssl 同时给 php 和 nginx）时的答案。

**结论：本节暂不做砍 / 留的决策。** 第一阶段只实现 `shared` / `static` 两值；`shared+static`
连同 `also_static` 留在方案里，标注待定，进入第一阶段实现。将来做跨产品共享 dep 时再定。

## 七、解析阶段：参数、产物与构建签名

解析阶段（版本线求解在 `src/bind.rs`、依赖边与拓扑在 `src/plan.rs`，即本文里的
「Resolver」这一职责）根据以下信息确定最终构建结果：

1. Recipe 声明的 shared / static 能力。
2. Bundle、CLI、State 最终选择的 `dep_build_type`。

例如 OpenSSL 选择 `shared`：configure 参数 `--enable-shared --disable-static`，产物 =
基础 + `libssl.so`、`libcrypto.so`；选择 `static`：`--disable-shared --enable-static`，
产物 = 基础 + `libssl.a`、`libcrypto.a`。

最终生成的 FlowPlan 只包含已经确定的构建参数和命令；artifacts 由构建层（`src/build.rs`）
按「基础 ∪ 选中方式」合并。Executor 不需要知道 shared / static，只负责执行命令和检查产物。

### 构建签名：build_type 必须「物化」到 Target

`build_type` 的变化必须触发重编，不能只靠「configure 参数恰好不同」间接推导，更不能靠
「产物已有」跳过。

机制：解析阶段把选中的 on / off 参数**写回 `Target.build.xxx.configure`**。现有的
`inputs_digest` 会序列化整个 Target（`serde_json::to_string(Target)`），于是 build_type
一变，configure 参数变，`inputs_digest` 自动变 → 重编。不需要单独加签名分支。

`build_type` 进 `inputs_digest`（构建参数指纹），**不进 `scheme`**（scheme 是纯用户输入，
build_type 是展开后的结果）。

必须重编的边界：`build_type` 从 shared → static 时，prefix 里残留的 `.so` 会让 php 链接
时 `-lcurl` 优先命中动态库，导致「看起来静态编译、实际链的还是 .so」。所以 build_type
变化一律重编 + 清理 dep 前缀，没有「产物已有就跳过」的空间（见 `STATIC-LTO.md` §9）。

## 八、PHP 自身的 libphp.a 单独处理

PHP 依赖使用静态库，不代表 PHP 自身一定要生成 `libphp.a`。PHP 自身是否生成静态 Embed
库，属于 PHP 的 SAPI 构建目标。

当前 PHP 已经使用 `domain = { "sapi": { ... } }`，`BuildTarget`（`src/recipe.rs`）已支持
`flags` / `disable_flags` / `artifacts` / `requires` / `on_fail` / `post_install` /
`verify` / `verify_modules` / `entry` / `entry_template` / `config`。

因此不需要把 PHP 的 `libphp.a` 塞进依赖库的 Build Flow。例如：

```python
domain = {
    "sapi": {
        "embed": {
            "flags": ["--enable-embed=static"],   # 概念示例，以 PHP 上游为准
            "artifacts": ["lib/libphp.a"],
        },
    },
}
```

`--static` 不触发 embed SAPI；`phprt install php@8.5 --sapi cli,embed` 才显式产出 `libphp.a`。
PHP 本身的 `bin/php` 仍属于产品基础 artifacts。

## 九、对现有代码的修改范围

### 1. `src/flow/mod.rs`

扩展现有 `AutoconfFlow` / `CmakeFlow` / `ScriptFlow`，增加统一的构建方式声明结构：

```rust
pub struct BuildType {
    pub on: Vec<String>,
    pub off: Vec<String>,
    pub artifacts: Vec<String>,
    /// 仅 shared 有意义；随 `shared+static` 一起待定，第一阶段不实现。
    pub also_static: bool,
}
```

三个 Flow 分别保存 `shared: Option<BuildType>`、`static: Option<BuildType>`。

Starlark 里仍用 `static` 作为字段名，Rust 侧通过 serde rename 处理关键字。

`explain()` 接收解析阶段确定的选择，把 on / off 参数追加到 configure；`explain()` 只返回
命令（configure / commands / clean），**不返回 artifacts**——artifacts 的合并（基础 ∪ 选中
方式）在构建层做。

### 2. `recipes/defs.star`

`autoconf()`、`cmake()`、`script()` 接收 `shared`、`static` 参数。不提供默认参数。

### 3. `src/recipe.rs`

- 检查 on / off、artifacts 合法性。
- 对用户选择的构建方式进行能力检查（选了未声明的就报错）。
- 解析阶段把选中的 on / off 物化到 `Target.build`。

### 4. `src/build.rs`

- Dep 最终 artifacts = 基础 `target.artifacts` ∪ 选中方式的 artifacts。
- Product 仍合并：产品基础 artifacts + Fold Component artifacts + 已选 SAPI artifacts。
- build_type 变化时清理 dep 前缀（删旧 `.so`），再重编。

### 5. Bundle / CLI / State

- Bundle：`dep_build_type` 默认值。
- CLI：`--static` 展开 + 逐条覆盖。
- State：`DepState.build_type`（结果）+ 顶层 `default_static`（意向，不进 scheme）。

## 十、迁移现有 Recipes

按实际项目能力迁移构建参数和 artifacts。

- OpenSSL：保留 `make install_sw`，分别声明动态和静态产物。
- libzip：检查实际 CMake 选项，不要直接假设 `BUILD_SHARED_LIBS` 能控制静态库产物。
- ICU、zlib、curl 等：按上游真实构建选项声明。
- 不支持静态构建的依赖不声明 static。
- 不参与选择的依赖（纯 header、永远静态库、Tool）保留现有基础 `artifacts`，零迁移。
- Tool 和 Product 的现有构建流程不因 Dep 的构建方式选择而改变。
- PHP SAPI 的 flags / artifacts 机制继续保留，单独声明 Embed 静态库产物。

## 十一、最终设计边界

1. 三个「static」分开：组件挂载方式（已有）、dep 构建方式（新增）、php 链接方式（
   dep 静态构建实现，不碰链接层）。
2. Recipe 声明支持的构建方式、参数和产物；基础产物与按方式的产物分开。
3. Bundle、CLI、State 决定 dep 构建方式；state 里「结果」与「意向」分离。
4. `--static` 是能力感知的全局意向，展开成逐条选择，不碰 `libphp.a`。
5. 解析阶段把选择物化到 Target；build_type 进 `inputs_digest`、不进 `scheme`。
6. Build Flow 只产出命令；构建层合并最终 artifacts。
7. Executor 只执行命令和检查最终产物。
8. PHP 自身的 `libphp.a` 由 PHP SAPI 声明决定，与依赖库的 static / shared 选择独立。

## 十二、待定决策点

1. **`shared+static` 砍还是留**：见第六节。第一阶段只做 `shared` / `static` 两值；
   砍掉省复杂度，留着保留「主动选 both」的灵活性。留到「跨产品共享 dep」时再定。
