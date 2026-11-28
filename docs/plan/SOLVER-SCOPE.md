# 求解范围：激活集合与四阶段职责

状态：方案，未实现。本文只描述「依赖线约束只由激活组件贡献」的改造方案、任务和
验收方式；实施前以代码实际行为为准。现行行为见 [SOLVER.md](../SOLVER.md) 和
[CONTRACT.md](../CONTRACT.md)。

## 1. 问题

### 1.1 现象

`src/bind.rs` 收集依赖线约束时，把「所有有 recipe 的 bundled 组件」加入约束集合，
不管它有没有被本次方案选中（`src/bind.rs:207-225`）：

```rust
let mut considered: Vec<String> = selected_components.to_vec();
for name in &bundled {
    if component_meta_of(metas, product, name).is_some() && !considered.contains(name) {
        considered.push(name.clone());
    }
}
```

`src/bind.rs:241-291` 对 `considered` 里的每个组件应用 `PRODUCT_LINES` /
`PRODUCT_DEP_LINES`，`src/bind.rs:319-369` 求交集。结果是：**未选中的内置扩展仍然
可以否决 bundle 默认线或用户 pin**。

这和现行文档冲突。[CONTRACT.md](../CONTRACT.md) 的 `PRODUCT_LINES` 和
`PRODUCT_DEP_LINES` 两节都写「只在选中该组件时参与约束」，[SOLVER.md](../SOLVER.md)
第 2 节写交集是「每个已选组件允许的线」。

### 1.2 可复现场景

真实仓库不需要改 catalog：

```bash
# PHP 8.4：openssl 扩展被禁用，swoole 6.2 明确允许 openssl 4.0
phprt plan php@8.4 --disable-default-component openssl \
      --component swoole --dep openssl=4.0
# error: openssl 4.0 与当前产品/组件选择冲突（可用：1.1.1, 3.0, 3.5）

# PHP 8.5：curl 扩展被禁用，构建图里没有任何节点需要 libcurl
phprt plan php@8.5 --disable-default-component curl --dep libcurl=7.88
# error: libcurl 7.88 与当前产品/组件选择冲突（可用：8.23）

# PHP 8.5：libxml 被禁用，构建图里没有任何节点需要 libxml2
phprt plan php@8.5 --disable-default-component libxml --dep libxml2=2.11
# error: libxml2 2.11 与当前产品/组件选择冲突（可用：2.15）
```

当前 catalog 只有三个多线依赖（`openssl` 4 条、`libcurl` 2 条、`libxml2` 2 条），
所以冲突只出现在这三个依赖上。

`ffi` 是另一个例子。`libffi` 现在只有一条线 `3.8`，`recipes/bundles/php/*.toml`
也写了默认线，所以禁用 `ffi` 时 `ffi.star` 的 `PRODUCT_DEP_LINES` 没有实际效果。
一旦 `libffi` 增加第二条线、bundle 默认线前进，而未选中 `ffi` 的安装就会被
`ffi.star` 的允许集合挡住：

```text
error: bundle 里 libffi = <新线> 与当前产品/组件选择冲突（可用：3.8）
```

同类问题还会让 `PRODUCT_DEP_LINES` 的维护范围变大。`recipes/components/php/ffi.star`
现在写着「8 个系列都必须写……缺一个系列，那个系列即使不选 ffi 也会在 bind 阶段失败」，
原因就是未选中的组件也参与约束。改造后缺一个系列只影响选中 ffi 的方案，不影响其他安装。

### 1.3 根因

不是「提前加载了 bundled recipe」，而是**把加载时能读到的依赖声明当成了必须立刻
能解析**：`needs` 是这样，preset 里的 `dep` 也是这样。

`src/recipe.rs:1908` 的 `validate_refs` 检查所有已加载 target 的 `needs`、
`feature.needs`、`dep_configure`，用的是：

```rust
if !self.targets.contains_key(&id) {
    bail!("{} 的 needs 指向不存在的依赖 {id}", t.id());
}
```

而依赖库的 recipe 只有在 `bindings` 里有版本线时才加载
（`src/recipe.rs:2199`「没绑定版本线的多线依赖库不加载」）。除了 `validate_refs`，
还有第二处同样的耦合：`bundle::presets` / `bundle::selection` 会遍历
`[component_presets]` 和 `[default_components]` 的**全部**条目，`build_spec` 里的
`reg.get("dep:x")`（`src/bundle.rs:341-344`）同样要求依赖已经加载。

两处加起来的结果是：只要「某个未选中组件声明了 dep、而这条多线依赖这次没有绑定」，
整个命令就会在加载阶段失败。为了让这些声明能通过，`bind.rs` 只好让未选中组件也
贡献约束——`needs` 能不能解析，和组件有没有进入构建图，被绑成了一个条件。

### 1.4 影响分级

| 级别 | 内容 | 说明 |
| --- | --- | --- |
| 已确认 | 文档与实现不一致 | 文档写「只由已选组件」，代码收集全部 bundled |
| 已确认 | 三类过度约束 | 禁用扩展后，显式换多线依赖的线会被未选中组件否决 |
| 已确认 | 幽灵自动绑定提示 | 未选中组件的约束会把不在构建图里的 dep 绑上并打印「注意」 |
| 潜在 | 未激活 preset 也强制绑定 | `[component_presets]` / `[default_components]` 为未选中组件构建 spec，缺默认线时同样阻断 |
| 潜在 | 维护陷阱 | 依赖新增线、bundle 默认前进时，无关安装会失败；`PRODUCT_DEP_LINES` 缺系列会挡住未选中该组件的方案（改造后消失） |
| 不是问题 | 默认安装、构建闭包、下载、state | 默认安装里 `openssl` / `curl` / `libxml` 都被选中；bindings 不决定构建图，state 按闭包裁剪 |

## 2. 目标与非目标

目标：

- 依赖线约束只由已选组件和产品本身贡献；
- 只有进入构建图的 `needs` 才要求对应依赖可解析；
- 未选中组件的 `[component_presets]` / `[default_components]` 声明不要求依赖已绑定，
  只有该组件被选中时才构建它的 spec；
- 选线规则不变：bundle 默认线优先；没有默认线且兼容约束恰好剩一条时自动使用并
  打印提示；多条候选时报错并提示 `--dep`；没有候选时按现有规则报冲突；
- 不改变默认安装、补丁选择、构建顺序和 state 结构；lock 的 pin 机制不变，但未激活
  组件不再贡献约束，接受范围会相应变宽。

非目标：

- 不改构建、解压、下载、安装逻辑；
- 不为复现问题往 catalog 加假版本线；
- 不新增「所有多线依赖必须在 bundle 写默认线」的要求；
- 不改变显式选择和 bundle 默认线与兼容约束冲突时的硬约束语义。

## 3. 四阶段模型

| 阶段 | 输入 | 输出 | 要求 |
| --- | --- | --- | --- |
| 1 加载声明 | 产品、依赖、工具、组件 recipe | 元数据与已求值的 target | 允许提前加载 bundled recipe，不因此激活组件 |
| 2 按激活集合求解约束 | 已选组件、bundle 默认线、用户 pin、产品 `LINES` | `Bindings` | 产品约束始终参与；组件约束只由已选组件贡献 |
| 3 构建图解析 | 产品、已选组件、`needs` | 依赖优先的目标序列 | 只有实际进入闭包的 `needs` 要求依赖可解析 |
| 4 执行构建 | 闭包 | 下载、编译、安装、lock | 只消费最终闭包 |

一句话：**加载一个声明，不等于激活一个声明；检查一个声明，不等于执行一个声明。**

`src/plan.rs` 已经按这个模型工作：`plan::resolve` 从产品出发，只沿
`product.components`（方案）和 `needs` 走，未激活的 bundled 组件不会进图
（`src/plan.rs:28-92`）。阶段 4 也只消费闭包：下载用 `sources::collect(order)`
（`src/sources.rs:12`），lock 只处理 `desired`（`src/lock.rs:84`）。

缺的是阶段 2 的约束范围，以及阶段 1 加载检查和阶段 3 校验的范围与时机。

## 4. 现状与缺口

| 位置 | 现在 | 改造 |
| --- | --- | --- |
| `src/bind.rs:207-225` | `considered` = 已选 + 全部有 recipe 的 bundled | `considered` = 已选组件 |
| `src/bind.rs:241-291` | 未选中组件的 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 也进入约束 | 只处理已选组件 |
| `src/recipe.rs:1908-1983` | `validate_refs` 对所有已加载 target 检查依赖引用是否**已绑定** | 拆成结构检查和激活目标的依赖引用检查 |
| `src/bundle.rs:275-365` | `presets` / `selection` 为所有组件构建 spec，dep target 必须已加载 | 只对激活组件构建，或延后 dep 校验 |
| `src/recipe.rs:2199-2203` | 未绑定版本线的多线依赖 recipe 不加载 | 保留；闭包需要它时报缺绑定 |
| `src/recipe.rs:2327-2342` | bundled 组件无条件求值 | 保留，这是「加载声明」 |
| `src/plan.rs:60-92` | 访问 `needs` 时缺 target 报 `未知目标 dep:x` | 报「哪个组件需要它、该写哪里」 |
| `src/lock.rs:84-133` | 只 pin 当前闭包 | 机制不变；接受范围见 5.4 |
| `src/sources.rs:12` | 只按 `order` 取源码 | 不变 |

## 5. 设计

### 5.1 阶段 2：约束只来自激活集合

`src/bind.rs` 改一行语义：

```rust
let considered: Vec<String> = selected_components.to_vec();
```

删掉追加 `bundled` 的循环和对应注释。产品的 `LINES[系列].deps` 仍然无条件参与，
它描述产品本体要链接什么，和组件是否选中无关。

`PRODUCT_LINES` / `PRODUCT_DEP_LINES` 的含义随之明确：**该扩展被编译时允许哪些
依赖线**。未选中时扩展会被 `bundled_disable` 关掉，这些事实不适用。

选线规则本身不动：bundle 默认线优先；没有默认线、兼容约束恰好剩一条时自动使用并
打印提示；多条候选时报错并提示 `--dep`；没有候选时报冲突。本方案只改变约束来源，
不改变候选线的取舍方式。

副作用是 `bindings` 会少掉一些没人使用的 dep 线：未使用依赖不再被绑定，`notes` 里的
幽灵提示随之消失。闭包、下载、state 仍只消费闭包，结果不受影响；`audit` 复用同一份
绑定，未激活组件 feature 的 `available` 标记可能变化，属于预期。

### 5.2 加载检查：结构检查与依赖引用检查分开

`validate_refs` 现在把两件事混在一起：

- 声明结构对不对（字段类型、名字非空、modes / feature / tools 的格式）；
- 依赖引用能不能解析（名字是不是真实依赖、dep target 有没有加载、有没有绑定）。

拆成两层：

| 检查 | 范围 | 内容 |
| --- | --- | --- |
| 结构检查 | 所有已加载 recipe | 字段类型、名字非空、`modes` / `feature` / `tools` / `bundled` / `components` 等声明格式；不解析依赖引用 |
| 依赖引用检查 | 实际进入闭包的 target 和实际启用的 feature | `needs` / `feature.needs` / `dep_configure` 指向的 dep 必须存在、已加载、已绑定 |

未激活组件的 `needs = ["libcurl"]` 只是一段声明，不做运行时解析；只有该组件进入
构建图、或对应 feature 被启用时才检查。这样未启用组件既不会迫使依赖绑定，也不会
因为缺少 dep target 阻断当前方案。

同一类问题还有一处，不属于 `validate_refs`：`bundle::presets` 和 `bundle::selection`
会为 `[component_presets]` / `[default_components]` 里的每个组件调用 `build_spec`，
其中 `reg.get("dep:x")` 要求依赖已加载（`src/bundle.rs:341-344`）。未选中的 `curl`
因为 preset 里写了 `deps = { libcurl = ["ssl"] }`，在 `libcurl` 没有绑定时会让整个
命令失败。改造时要把这两个函数的构建范围收窄到激活组件（`effective_selection` 本来
只按方案名单查 preset，收窄不会丢结果），或者把 dep feature 的校验延后到该组件被
选中时。`Selection::parse` 只解析命令行/方案里的组件，不需要改。

依赖引用检查放在 `plan::resolve` 或紧接其后的闭包校验里，只覆盖真正要构建的节点。
实现上可以选一种：

1. `validate_refs` 只保留结构检查；依赖引用检查作为单独函数接收 `&[&Target]`；
2. 保留 `validate_refs` 处理结构性字段，把依赖引用检查移到 `main.rs` 拿到闭包后
   执行。

两种都不改变 `plan.rs` 的遍历规则。

如果需要对全部 recipe 做完整声明审计（包括未启用组件的依赖引用），应另做独立命令，
与普通 `plan` / `install` 的解析流程分开，不能让审计结果影响当前方案。

### 5.3 缺绑定时的错误文案

目标是把「声明错误」「没有可用候选」「有多个候选」分开，不把「bundle 没写默认线」
本身当成错误。

依赖没有绑定、目录里又有多个候选时，用和现有选线阶段一致的 `--dep` 提示：

```text
error: 请用 --dep libcurl=<线> 指定版本（可用：7.88, 8.23）
```

依赖绑定存在、但没有候选线同时满足产品和已选组件时：

```text
error: 没有 libcurl 版本线同时满足产品 8.5 和已选组件
```

名字写错时仍然是：

```text
error: component:swoole 的 needs 引用了 catalog 没有的依赖 libcurl2
```

如果是闭包校验发现「激活组件需要某个 dep，但该 dep 完全没有绑定」，要补一句
上下文，指出需要它的组件和候选线。候选来自 catalog 的全部线：单线依赖在选线阶段
就会自动绑定，被已选组件约束的多线依赖会在求交集时绑定或报错，所以这里通常是
「没有任何组件约束它」的多线依赖。修复方式仍是 `[deps]` 默认线或 `--dep`，但不是
强制要求 bundle 必须预先声明默认线；也不需要为了补齐绑定再跑一遍选线或重新加载
recipe。

### 5.4 bundle 默认线、pin 和 lock

- bundle `[deps]`、`--dep` 和显式 pin 与兼容约束冲突时仍直接报错；
- 没有默认线时按现有规则处理：唯一候选自动使用并打印提示，多候选要求 `--dep`，
  无候选报冲突；不要求 bundle 必须为每个多线依赖预先写默认线；
- `effective_pins` 仍只对当前闭包生效；
- state 仍按闭包裁剪。

lock 的机制不变，但语义会变：闭包内的 dep 不再被「未选中组件」的约束否决。已装过
旧线、后来禁用相关扩展的场景，以前被未激活组件否决的历史 pin 现在可能被接受，
而不是报冲突。这是预期的语义变化，不是 bug；`LOCK.md` 需要同步说明。

### 5.5 ffi 与 libffi 的线

- 不为了复现问题往 `recipes/catalog.toml` 加假线。
- 同一版本线的补丁继续放在数组里（例如 `3.8` 下的 3.8.2、3.8.3），不新开线。
- 确实需要第二条真实线时（例如新的 ABI 系列），先按
  [ADD-RECIPE.md](../ADD-RECIPE.md) 判断是否值得加，写真实 URL / sha256，跑构建验收。
- 加线后 `ffi.star` 的 `PRODUCT_DEP_LINES` 应列出 **ffi 能编过的所有线**，而不是只写
  bundle 默认线；和 `openssl.star` 的 `PRODUCT_LINES` 一样。
- 改造完成后，`ffi.star` 的注释不再写「8 个系列都必须写」，改为：只在选中 ffi 时
  参与约束；只要该系列允许用户启用 ffi，就必须有对应条目，缺了只影响选中 ffi 的
  方案，不影响未选中 ffi 的安装。

## 6. 落地步骤

- [ ] T1 `src/bind.rs`：`considered` 只取 `selected_components`，删掉 bundled 追加
      循环，更新注释。**T1 必须和 T2 同一提交，或排在 T2 之后**：只改这一处时，未选中
      bundled recipe 的 `needs` 会变成硬失败（见第 7 节的回归用例）。
- [ ] T2 把加载阶段的依赖引用检查收窄到激活集合：
      - `src/recipe.rs`：`validate_refs` 拆成结构检查（所有已加载 recipe）和依赖引用
        检查（只覆盖闭包 target 和启用 feature）；未激活组件的 `needs` 不做运行时
        依赖解析；
      - `src/bundle.rs`：`presets` / `selection` 只对激活组件构建 spec，或把 dep
        feature 校验延后；未激活组件的 preset 不要求依赖已绑定。
      全量声明审计如需要，另做独立命令，不并入本任务。
- [ ] T3 `src/plan.rs` 或 `src/main.rs`：补闭包校验，激活目标 / 启用 feature 的
      `needs` 必须已绑定；缺绑定时按现有规则提示 `--dep`（候选为 catalog 全部线），
      拼写错误保留独立文案。这里只换报错，不重新选线、不重新加载 recipe。
- [ ] T4 测试：新增「未激活组件的 needs 不迫使依赖绑定、不阻断方案」「未激活组件的
      preset / default 声明不阻断方案」「bundle 未声明默认线但只有唯一候选时自动
      解析」「多候选时仍要求 --dep」「已激活组件的兼容约束仍生效」「没有兼容候选时
      冲突」；把 `src/plan.rs` 里断言 `from_targets` 报错的用例迁到闭包层；现有测试
      全部保留。
- [ ] T5 文档：`CONTRACT.md` / `SOLVER.md` 补一句「未选中的内置组件不参与依赖线
      求解」；`ffi.star` 注释按 5.5 改。
- [ ] T6 验收：跑第 8 节的命令和完整 CI；落地后按第 10 节处理本文。

## 7. 测试计划

单元测试（`src/bind.rs`）：

- 未选中的 `curl` 不再约束 `libcurl`：`resolve(..., &[], pins{libcurl=7.88})` 成功；
- 选中 `curl` 时同一 pin 报冲突；
- 未选中的 `openssl` 不再约束 `openssl`：8.4、已选 `swoole`、pin `openssl=4.0` 成功；
- 现有 `gd_product_dep_lines_cover_every_series` 保留；另加「选中 gd 时
  `PRODUCT_DEP_LINES` 仍生效」用例，验证选中时约束仍然参与；
- 没有兼容候选时仍然报冲突（保留现有语义）。

集成测试（`tests/`）：

- PHP 8.4 禁用 openssl 默认组件 + `--component swoole --dep openssl=4.0` 成功；
- PHP 8.5 禁用 curl 默认组件 + `--dep libcurl=7.88` 成功；
- 构造 bundle 未声明 `libcurl` 默认线、选中 `curl`，兼容约束把候选收敛到一条：
  自动使用该线并打印提示，不因为「没写默认线」报错；
- 构造 bundle 未声明 `libcurl` 默认线、禁用 `curl`：未激活组件的 `needs` 和
  `[component_presets]` / `[default_components]` 声明都不阻断，命令成功；这一条同时
  覆盖 `validate_refs` 和 `bundle::build_spec` 两处；
- 同一份临时 recipes 里选中 `swoole`（不约束 libcurl 的线）、候选有两条：按现有规则
  要求 `--dep`，不自动选线；
- 8 个系列默认 plan / 禁用 ffi 的 plan 全部成功。

## 8. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release

for s in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  cargo run -- plan php@$s
  cargo run -- plan php@$s --disable-default-component ffi
done

cargo run -- plan php@8.4 --disable-default-component openssl \
  --component swoole --dep openssl=4.0
cargo run -- plan php@8.5 --disable-default-component curl --dep libcurl=7.88
cargo run -- plan php@8.5 --disable-default-component libxml --dep libxml2=2.11
```

预期：前两组退出 0；后三条退出 0。这些命令覆盖「未激活组件不再贡献约束」，没有
兼容候选的冲突仍按现有规则退出 1。bundle 未声明多线依赖默认线（含未激活组件的
`needs` 和 preset 两种情况）、唯一候选自动使用，由第 7 节测试覆盖，不在 CLI 验收里
构造。

## 9. 风险与取舍

| 风险 | 处理 |
| --- | --- |
| 未激活组件的 `needs` / preset dep 拼写错误延迟到激活时才报 | 接受；需要全量声明审计时另做独立命令，不并入 `plan` / `install` |
| 未激活组件的 preset 仍强制依赖绑定 | T2 收窄 `presets` / `selection` 的构建范围；未选中组件只保留结构声明 |
| 以前由未选中扩展顺带约束的「依赖的依赖」不再生效 | 需要时写进真正消费者的 `PRODUCT_DEP_LINES` 或 feature 声明；本次不改 recipe |
| 没有默认线且有多条候选时仍要求 `--dep` | 保持现有选线规则，错误文案列出候选线 |
| 没有兼容候选时仍直接冲突 | 保持现有硬约束语义，不自动换线 |
| `add` / `plan` / `scheme --lock` 等入口漏调闭包校验 | 按 `src/main.rs:2299` 的 `uses_resolver` 清单逐个确认 |
| lock 接受范围变宽 | 在 `LOCK.md` 写明：约束只来自当前闭包和已选组件；历史 pin 可能因此被接受 |
| `audit` 的 available 标记随绑定范围变化 | audit 不参与方案求解；全量审计保持独立，不把结果当构建依据 |
| 两遍解析（`src/main.rs:1028`）换线后约束范围变化 | 第二遍仍用同一 `selected`，只换 pins；补回归测试 |

## 10. 实施后的文档处理

落地后：

- 把本文 §5 合进 [SOLVER.md](../SOLVER.md) 的约束一节和
  [CONTRACT.md](../CONTRACT.md) 的 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 说明；
  bundle 的 preset / default 只对激活组件构建 spec 这一条也要写进
  [CONTRACT.md](../CONTRACT.md) 的 bundle 一节；
- 删除 `docs/plan/SOLVER-SCOPE.md`，同步 [DESIGN.md](../DESIGN.md) §14.2 的索引；
- 如果保留为设计记录，从 `plan/` 移到 `docs/notes/`，并写清验证方法。
