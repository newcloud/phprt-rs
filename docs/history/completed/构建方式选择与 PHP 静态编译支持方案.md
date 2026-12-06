# 构建方式选择与 PHP 静态编译支持方案

状态：已完成（2026-12-07，24e910a）。仅作历史；现行行为见
[manual/USER.md](../../manual/USER.md) §3.2、[design/CONTRACT.md](../../design/CONTRACT.md)
§3 / §3.5、[design/DESIGN.md](../../design/DESIGN.md) 第 7 节。

## 一、问题

当前 phprt 已经把构建流程声明为 Autoconf、CMake、Script 三种 Build Flow。

但目前 `artifacts` 是 Target 级别的固定列表，没有表达不同构建方式对应不同产物的能力。
例如 OpenSSL：动态库构建产 `libssl.so` / `libcrypto.so`，静态库构建产 `libssl.a` /
`libcrypto.a`，两者是不同产物。

为了支持 PHP 静态编译，必须先把三个含义不同的「static」拆开，否则 state 存什么、
签名怎么算、CLI 怎么设计都会乱。

## 二、三个「static」拆开

| 维度 | 含义 | 现状 |
| --- | --- | --- |
| ① 组件挂载方式 | 扩展 fold 编进 PHP 本体，还是 standalone 独立 `.so` | 已有 `ComponentState.mode`（`static`=fold / `shared`=standalone） |
| ② dep 构建方式 | 依赖库构建为 `.a` 还是 `.so` | 本方案新增 `DepState.build_type` |
| ③ php 链接方式 | PHP 二进制链接某个 dep 时静态链还是动态链 | 全新，本方案通过 dep 静态构建 + pkg-config 静态查询实现 |

要点：

- PHP 的 `--enable-xxx` vs `--enable-xxx=shared` 是**维度①**（扩展 fold 还是 standalone），
  phprt 已经用组件 `mode` 建模。
- 依赖库（libcurl、openssl…）产 `.a` 还是 `.so` 是**维度②**，由依赖库自己怎么编决定，
  和扩展是否 fold 无关。
- 维度③才是「PHP 静态编译」真正的落点，但它**不通过链接层注入 `-Bstatic` 实现**，
  而是让相关 dep 静态构建（只产/只装 `.a`）+ pkg-config 静态查询（见第八节）。

## 三、Recipe 声明 shared / static 能力

在 Autoconf、CMake、Script 三种 Build Flow 中增加 `shared`、`static` 两个可选声明。
Recipe 只声明能力，不决定用户用哪种；参数必须按上游真实选项填写，phprt 不猜测。

```python
build = autoconf(
    configure = ["--prefix={prefix}"],
    make = ["make", "make install"],

    shared = {
        "on":  ["--enable-shared"],       # 选 shared 时追加
        "off": ["--disable-shared"],      # 选 static 时追加（若写了）
        "artifacts": ["lib/libssl.so", "lib/libcrypto.so"],
    },
    static = {
        "on":  ["--enable-static"],
        "off": ["--disable-static"],
        "artifacts": ["lib/libssl.a", "lib/libcrypto.a"],
    },
)
```

CMake、Script 同结构。CMake 的 `BUILD_SHARED_LIBS` 是互斥开关，`shared.on` 和
`static.on` 天然二选一，不能同时注入。

### 参数组合

- 选 `shared`：追加 `shared.on` + `static.off`（若写了）。
- 选 `static`：追加 `static.on` + `shared.off`（若写了）。
- `on` / `off` 为空（或没写，等价）表示「不追加参数」。

### 能力声明约束

- 声明了 `shared` 才支持 shared；声明了 `static` 才支持 static。
- 两种都没声明：保持现有 Flow 行为，不由全局偏好接管（纯 header、永远静态库、Tool）。
- 不允许 phprt 自动生成上游参数。
- 显式选择未声明的能力时报错（见第四节软偏好与显式选择的区别）。

### 产物分层

保留 `dep(...)` / `tool_target(...)` / `product(...)` 上的 `Target.artifacts` 作为**基础产物**
（头文件、pkg-config 文件、bin 等不随方式变的产物），不搬进 `build = autoconf(...)` 声明里。

```text
最终 artifacts = Target.artifacts ∪ 选中方式的 artifacts（去重）
```

不参与 shared / static 选择的依赖继续用基础 `artifacts`，零迁移。

## 四、全局 dep_build_type（软偏好）

Recipe 声明的是「能做什么」，用户还需要一个入口表达「这次整体想用哪种」。这两者职责
不同，`dep_build_type` 就是后者——这是本方案的核心设计之一。

### 配置位置

继续用全局 bundle `recipes/bundles/defaults.toml`，增加顶层键：

```toml
# 依赖库默认构建方式：shared（默认，兼容现有行为）或 static
dep_build_type = "static"
```

只在全局层实现，不增加产品级 / 系列级同名键。省略时默认 `shared`，保持现有动态库行为。

### 偏好语义：软偏好，不是强制

`dep_build_type` 是**软偏好**，与 Recipe 能力不一致时退回 Recipe 实际支持的方式，
不让整个求解失败：

| Recipe 声明 | 全局偏好 | 实际选择 |
| --- | --- | --- |
| shared + static | shared | shared |
| shared + static | static | static |
| 只有 shared | static | shared（退回） |
| 只有 static | shared | static |
| 都没声明 | 任意 | 保持现有行为 |

Plan 展示中应能看出每个 Dep 最终采用的方式，避免用户误以为所有依赖都按全局偏好构建。

**软偏好 vs 显式选择**：全局 `dep_build_type` 是软偏好，能力不匹配就退回、不报错；
而显式逐条选择（未来 CLI 的逐 dep 覆盖）是硬要求，选了未声明的能力要报错。两者分开。

## 五、--static CLI 开关

`--static` 是**独立 flag**，不复用 `--dep` / `--component` 语法——用户要的是「一句话把
PHP 静态编译」，不是逐条拼。

```bash
phprt install php@8.5 --static
```

### 展开语义：能力感知的全局意向

`--static` 解析时展开成逐条选择，不作为一个 token 到处传：

1. 有 `static` 能力的 dep → `build_type = static`（static-only，只产/只装 `.a`）。
2. 有 fold 能力的组件 → `mode = static`（fold 编进本体）。
3. 没声明 static / fold 能力的，保持现状（动态）。
4. **不碰 PHP 自身的 `libphp.a`**：embed SAPI 仍由第九节显式声明决定。

展开之后，逐条覆盖（`--component 'curl=mode:shared'`）再套用，走现有 `default_mode`
优先级，不引入新的优先级层。

`--static` 等价于「把全局 `dep_build_type` 本次设为 static + 把可 fold 组件本次设为
fold」，是一次性意向，不回写 bundle 文件；但会作为意向记进 state（见第六节）。

## 六、state：结果与意向分离

### 结果（记「实际装成什么」）

- `DepState` 增加 `build_type: String`（`shared` / `static`），记录实际构建结果。
- `ComponentState.mode` 已有，记录组件实际挂载方式。
- 用途：`--lock` 精确复现、`list --installed` 展示。

旧 state 没有 `build_type` 时用 serde default 兼容，正常解析时按当前偏好重新确定并回写。

### 意向（记「上次用了 --static」）

state 顶层增加 `default_static`，记录「上次 install 用了 `--static`」。它**不是硬约束**，
只作为后续 `add` / `remove` 的默认 mode 来源：

- `add php@8.5 ffi` → 默认 static。
- `add php@8.5 ffi=mode:shared` → 显式覆盖。

意向**不进 scheme 指纹**：它只影响未来 add 的默认值，不描述「已装内容是什么」。
否则 `add` 一个新组件就让整个 scheme 变，触发不必要的重装判断。

为什么需要它：`dep_build_type` 在 bundle 文件里（要提交、团队共享），但 `--static` 是
CLI 一次性意向，没有任何文件持有它；state 是唯一能记住「这个项目上次用了 --static」的
地方。没有 `--static` CLI 才不需要这个字段，有就必须要。

## 七、构建签名：两层，物化 build_type

build_type 变化必须触发重编。当前签名有两层，都在，都要覆盖到：

| 层 | 位置 | 算的是什么 |
| --- | --- | --- |
| `inputs_digest` | `src/marker.rs` | recipe 构建参数 + 选中项，序列化整个 `Target` |
| `signature()` | `src/build.rs` | 实际构建输入：命令、env、artifacts、dep 版本 + dep 签名 |

机制：解析阶段把选中的 on / off 参数**物化写回 `Target.build.xxx.configure`**。于是
build_type 一变，configure 参数变，`inputs_digest`（序列化 Target）和 `signature()`
（commands 变）都会变 → 重编。不需要单独加签名分支，也不需要另建签名系统。

`build_type` 进 `inputs_digest`（构建参数指纹），**不进 `scheme`**（scheme 是纯用户输入）。

### 前缀清理

build_type 从 shared 切到 static 时，旧前缀里的 `.so` 残留会让 php 链接时 `-lcurl`
优先命中动态库，导致「看起来静态、实际链的还是 .so」。所以 build_type 变化一律重编 +
清理 dep 前缀，没有「产物已有就跳过」的空间（见 `STATIC-LTO.md` §9）。

Flow 的 clean 只清源码构建目录（如 `make distclean`），不清安装前缀；前缀清理是构建层
职责，不放进 Executor。

## 八、pkg-config 静态查询（链接期传递依赖）

dep 编成 `.a` 只是第一步，不等于 PHP 链接成功。

### 问题

PHP 的 curl 走 `--with-curl={dep:libcurl}`，`ext/curl/config.m4` 内部用
`PKG_CHECK_MODULES([CURL], [libcurl ...])` 通过 pkg-config 拿链接参数；openssl 7.4 那行
也注释了「走 pkg-config；路径由构建环境注入」。`build_env()` 已经往 `PKG_CONFIG_PATH`
塞每个 dep 的 `lib/pkgconfig` / `share/pkgconfig`。

但 pkg-config 默认查询**不带 `--static`**：

- `pkg-config --libs libcurl` → `-lcurl`。
- `pkg-config --static --libs libcurl` → `-lcurl -lssl -lcrypto -lz`（`Requires.private` /
  `Libs.private`）。

静态 `.a` 不自带依赖，少了后面那串，链接就 undefined symbol。

### 机制：按 dep 粒度的 --static，不是全局

两个方案都被排除：

- ❌ phprt 手工拼 `-lcurl -lssl -lcrypto -lz`：链接顺序、传递依赖一拼就错。
- ❌ 全局把 `PKG_CONFIG` 换成 `pkg-config --static`：把仍是动态的 dep 也错拉进私有依赖。

正确做法：phprt 在 plan 阶段已知道哪些 dep 选了 static，据此给**产品构建**生成一个
pkg-config 包装脚本（放产品构建环境 PATH 里，领先系统 pkg-config），只对 static dep 的
查询注入 `--static`，其它照旧：

- 查询 `libcurl`（static 列表内）→ 加 `--static` → 拿全传递依赖。
- 查询 `libxml2`（动态）→ 原样 → 不受影响。

包装脚本只注入产品构建环境，**不注入 dep 自身构建环境**（dep 构建不需要 --static 作用域）。

### dep recipe 的责任

静态构建的 dep recipe 要保证其 `.pc` 文件 `Requires.private` / `Libs.private` 写对
（上游基本都对；个别不对的由 recipe 声明/修正，和工作 on / off 参数同类）。不能假设
phprt 能自动推导所有传递链接参数。

### 刻意不做的事

- 不搞通用 `-Wl,-Bstatic` / `-Wl,-Bdynamic` 参数生成器。
- 不手工拼接 `-l` 参数。
- 不做「完全静态链接 libc」的 PHP 可执行文件。

## 九、PHP 自身的 libphp.a 单独处理

PHP 依赖库用 static，不代表 PHP 自身要产 `libphp.a`。PHP 是否产静态 Embed 库属于 SAPI
构建目标，继续走现有 `domain.sapi` + `BuildTarget` 机制。

当前 8.5 的 embed 是 `flags = ["--enable-embed"]`、`artifacts = ["lib/libphp.so"]`
（动态）。要静态 Embed 就在对应版本 recipe 里显式声明，例如概念上的
`--enable-embed=static` + `lib/libphp.a`，实际参数以该版本上游为准。

`--static` 不触发 embed；`phprt install php@8.5 --sapi cli,embed` 才显式产出。PHP 的
`bin/php` 仍是产品基础 artifacts。

## 十、static+shared（两遍产两种库）

`dep_build_type = "static+shared"` 表示「同一前缀里同时产 `.so` 和 `.a`」。

### 物化规则

复用 on / off 的组合，不引入第三套参数：

- shared：`shared.on + static.off`
- static：`static.on + shared.off`
- static+shared：默认 `shared.on + static.on`，一次构建

是否支持 `static+shared` 只看是否同时声明了 shared / static。默认认为一份 configure
可以同时产两种；一次只能产一种的 recipe 写 `separate_builds = True`，按 Gentoo
MULTIBUILD_VARIANTS 的做法跑两遍：先 shared 变体，再 static 变体，每遍构建前执行该
变体的 clean，安装前缀保留两遍的产物。
CMake 的 `build_dir` 支持 `{variant}`，写成 `{build}/libzip-build-{variant}` 时两遍各用
`libzip-build-shared` / `libzip-build-static`，不会让同一个 CMake 缓存目录在两种
`BUILD_SHARED_LIBS` 之间复用；两遍的 `cmake --install` 都装进同一个 dep 前缀，依赖方
只读这个前缀，不关心构建目录。

产物取两种形态 artifacts 的并集。build_type 进签名，切换形态会重编。

### 链接语义

两种库都在同一前缀时，PHP 默认的 pkg-config 查询不带 `--static`，**默认仍链 `.so`**。
`static+shared` 只解决「两种产物都有」，不表示 PHP 静态链接；要链 `.a` 仍用 `--static`
（它会选 static-only 并清理 `.so`）。pkg-config 包装脚本只把 `build_type = static`
的依赖算进强制 `--static` 集合。

### 为什么不做在 shared 里加 also_static

`also_static` 只能表达「shared 构建顺手产 static」，但很多上游需要额外参数
（如 libxml2 加 `--enable-static`），且 CMake 单开关项目（libzip）无法一次产两种。
默认组合两份 `on`；单开关项目用 `separate_builds = True` 显式声明必须两遍，
参数和产物都由 recipe 自己写全。

## 十一、改动范围

1. `src/flow/mod.rs`：`AutoconfFlow` / `CmakeFlow` / `ScriptFlow` 增加
   `shared: Option<BuildType>`、`static_: Option<BuildType>`（Rust 用 `static_`，Starlark
   仍写 `static`）和 `separate_builds: bool`。`BuildType { on, off, artifacts }`。
   `explain()` 接收已解析的选择，组合 on / off 参数，只返回命令不返回 artifacts。
2. `recipes/defs.star`：`autoconf()` / `cmake()` / `script()` 接收 `shared` / `static`，
   不提供隐式参数。
3. `src/recipe.rs`：声明结构 + 校验（参数/artifacts 合法性、能力检查）；解析阶段把选中
   的 on / off 物化到 `Target.build`。
4. `src/bundle.rs`：`GlobalBundle` / `parse_layer` / 全局层字段白名单增加
   `dep_build_type`。
5. `src/state.rs`：`DepState.build_type`（结果）+ 顶层 `default_static`（意向）。
6. `src/build.rs`：Dep 分支按已解析方式生成 FlowPlan、合并基础 + 方式 artifacts、
   build_type 变化时清理 dep 前缀；产品构建时按 static 依赖集合生成 pkg-config 包装脚本。
7. PHP recipe：按各版本真实参数迁移 shared / static 声明（OpenSSL、libcurl、zlib、
   libxml2、sqlite、ICU 等）；不支持的依赖不声明 static；embed 静态产物按 SAPI 单独声明。
8. `src/main.rs`：新增 `--static` CLI flag。

## 十二、迁移现有 Recipes

- OpenSSL：保留 `make install_sw`，分别声明动态/静态产物。
- libzip：核实实际 CMake 选项，不假设 `BUILD_SHARED_LIBS` 能控制静态产物。
- 其余依赖按上游真实选项声明；不支持的依赖不声明 static。
- 纯 header、永远静态库、Tool：保留现有基础 `artifacts`，不声明 shared / static。
- PHP SAPI 的 flags / artifacts 机制继续保留，embed 静态产物单独声明。

## 十三、最终设计边界

1. 三个「static」分开：组件挂载（已有）、dep 构建（新增）、php 链接（dep 静态 + pkg-config）。
2. Recipe 声明能力与参数；`dep_build_type` 表达全局软偏好，两者职责不同。
3. `--static` 是独立 flag，能力感知，一次展开 dep 静态 + 组件 fold，不碰 `libphp.a`。
4. state 里「结果」（`build_type` / `mode`）与「意向」（`default_static`）分离，意向不进 scheme。
5. build_type 物化到 Target，进 `inputs_digest` 不进 `scheme`；变化必重编 + 清前缀。
6. php 链接依赖靠 pkg-config 静态查询（按 dep 粒度），不手工拼 `-l`、不全局 `--static`。
7. `static+shared` 默认组合两份 `on`；`separate_builds` 的 recipe 按两个变体各跑一遍；默认链接仍是 `.so`。
8. Build Flow 只产出命令；构建层合并最终 artifacts。
9. PHP 自身的 `libphp.a` 由 SAPI 声明决定，与 dep 静态/共享选择独立。

## 十四、待定决策点

1. **pkg-config 包装脚本的具体实现**：按 dep 粒度注入 `--static` 的方向已定（第八节），
   包装脚本的生成方式与匹配逻辑是实现期细节。
2. **`dep_build_type` 是否下放到产品级 / 系列级 bundle**：目前只做全局层。
