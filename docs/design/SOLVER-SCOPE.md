# 求解范围：激活集合与四阶段职责

状态：已实现（2026-11-29）。本文记录「依赖线约束只由激活组件贡献」的四阶段职责、
加载期校验范围和验收方式；后续改动以代码实际行为为准。现行用法见
[SOLVER.md](SOLVER.md) 和 [CONTRACT.md](CONTRACT.md)。

## 1. 改造前的问题

以下描述的是改造前的行为，用来解释为什么约束只来自激活集合；现在按第 5 节实现。

### 1.1 现象

改造前，`src/bind.rs` 收集依赖线约束时，把「所有有 recipe 的 bundled 组件」加入
约束集合，不管它有没有被本次方案选中（`src/bind.rs` 第 4 步）：

```rust
let mut considered: Vec<String> = selected_components.to_vec();
for name in &bundled {
    if component_meta_of(metas, product, name).is_some() && !considered.contains(name) {
        considered.push(name.clone());
    }
}
```

`src/bind.rs` 第 4 步对 `considered` 里的每个组件应用 `PRODUCT_LINES` /
`PRODUCT_DEP_LINES`，第 5 步求交集。结果是：**未选中的内置扩展仍然
可以否决 bundle 默认线或用户 pin**。

这和当时的文档冲突。[CONTRACT.md](CONTRACT.md) 的 `PRODUCT_LINES` 和
`PRODUCT_DEP_LINES` 两节都写「只在选中该组件时参与约束」，[SOLVER.md](SOLVER.md)
第 2 节写交集是「每个已选组件允许的线」。

### 1.2 可复现场景

改造前，真实仓库不需要改 catalog 就能复现：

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

`ffi` 是另一个例子。`libffi` 现在只有一条线 `3.8`，`bundles/product/php/*.toml`
也写了默认线，所以禁用 `ffi` 时 `ffi.star` 的 `PRODUCT_DEP_LINES` 没有实际效果。
一旦 `libffi` 增加第二条线、bundle 默认线前进，而未选中 `ffi` 的安装就会被
`ffi.star` 的允许集合挡住：

```text
error: bundle 里 libffi = <新线> 与当前产品/组件选择冲突（可用：3.8）
```

同类问题还会让 `PRODUCT_DEP_LINES` 的维护范围变大。`packages/product/php-*/ext/ffi.star`
改造前写着「8 个系列都必须写……缺一个系列，那个系列即使不选 ffi 也会在 bind 阶段失败」，
原因就是未选中的组件也参与约束。现在缺一个系列只影响选中 ffi 的方案，不影响其他安装。

### 1.3 根因

不是「提前加载了 bundled recipe」，而是**把加载时能读到的依赖声明当成了必须立刻
能解析**：`needs` 是这样，preset 里的 `dep` 也是这样。

`src/recipe.rs` 的 `validate_refs` 检查所有已加载 target 的 `needs`、
`feature.needs`、`dep_configure`，用的是：

```rust
if !self.targets.contains_key(&id) {
    bail!("{} 的 needs 指向不存在的依赖 {id}", t.id());
}
```

而依赖库的 recipe 只有在 `bindings` 里有版本线时才加载
（`src/recipe.rs` 里「没绑定版本线的多线依赖库不加载」）。除了 `validate_refs`，
还有第二处同样的耦合：`bundle::component_defaults` / `bundle::selection` 会遍历
`[component_options]` 和 `[default_components]` 的**全部**条目，`build_spec` 里的
`reg.get("dep:x")` 同样要求依赖已经加载。

两处加起来的结果是：只要「某个未选中组件声明了 dep、而这条多线依赖这次没有绑定」，
整个命令就会在加载阶段失败。为了让这些声明能通过，`bind.rs` 只好让未选中组件也
贡献约束——`needs` 能不能解析，和组件有没有进入构建图，被绑成了一个条件。

### 1.4 影响分级

| 级别 | 内容 | 说明 |
| --- | --- | --- |
| 已确认 | 文档与实现不一致 | 文档写「只由已选组件」，代码收集全部 bundled |
| 已确认 | 三类过度约束 | 禁用扩展后，显式换多线依赖的线会被未选中组件否决 |
| 已确认 | 幽灵自动绑定提示 | 未选中组件的约束会把不在构建图里的 dep 绑上并打印「注意」 |
| 潜在 | 未激活组件 Options 也强制绑定 | `[component_options]` / `[default_components]` 为未选中组件构建 spec，缺默认线时同样阻断 |
| 潜在 | 维护陷阱 | 依赖新增线、bundle 默认前进时，无关安装会失败；`PRODUCT_DEP_LINES` 缺系列会挡住未选中该组件的方案（改造后消失） |
| 不是问题 | 默认安装、构建闭包、下载、state | 默认安装里 `openssl` / `curl` / `libxml` 都被选中；bindings 不决定构建图，state 按闭包裁剪 |

## 2. 目标与非目标

目标：

- 依赖线约束只由已选组件和产品本身贡献；
- 只有进入构建图的 `needs` 才要求对应依赖可解析；
- 未选中组件的 `[component_options]` / `[default_components]` 声明不要求依赖已绑定，
  只有该组件被选中时才构建它的 spec；
- 选线规则不变：bundle 默认线优先；没有默认线且兼容约束恰好剩一条时自动使用并
  打印提示；多条候选时报错并提示 `--dep`；没有候选时按现有规则报冲突；
- 不改变默认安装、补丁选择、构建顺序和 state 结构；lock 的 pin 机制不变，但未激活
  组件不再贡献约束，接受范围已相应变宽。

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
`product.components`（方案）和 `needs` 走，未激活的 bundled 组件不会进图。
阶段 4 也只消费闭包：下载用 `sources::collect(order)`，lock 只处理 `desired`。

改造前缺的是阶段 2 的约束范围，以及阶段 1 加载检查和阶段 3 校验的范围与时机。

## 4. 改造前的位置与缺口

| 位置 | 改造前 | 现在 |
| --- | --- | --- |
| `src/bind.rs` 第 4 步 | `considered` = 已选 + 全部有 recipe 的 bundled | `considered` = 已选组件 |
| `src/bind.rs` 第 4/5 步 | 未选中组件的 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 也进入约束 | 只处理已选组件 |
| `src/recipe.rs` `validate_refs` | 对所有已加载 target 检查依赖引用是否已绑定 | 只做结构检查；依赖引用在闭包层检查 |
| `src/bundle.rs` `presets` / `selection` | 为所有组件构建 spec，dep target 必须已加载 | 只为方案里的组件构建 |
| `src/recipe.rs` 未绑定多线依赖 | 不加载 dep recipe | 保留；闭包需要它时报缺绑定 |
| `src/recipe.rs` bundled 组件求值 | 无条件求值 | 保留，这是「加载声明」 |
| `src/plan.rs` 缺 dep target | 报 `未知目标 dep:x` | 点名组件，给出 `--dep` 提示 |
| `src/lock.rs` `effective_pins` | 只 pin 当前闭包 | 不变；接受范围见 5.4 |
| `src/sources.rs` | 只按 `order` 取源码 | 不变 |

## 5. 实现

### 5.1 阶段 2：约束只来自激活集合

`src/bind.rs` 第 4 步只取已选组件：

```rust
let considered: Vec<String> = selected_components.to_vec();
```

原来的 bundled 追加循环已删除。产品的 `LINES[系列].deps` 仍然无条件参与，
它描述产品本体要链接什么，和组件是否选中无关。

`PRODUCT_LINES` / `PRODUCT_DEP_LINES` 的含义随之明确：**该扩展被编译时允许哪些
依赖线**。未选中时扩展会被 `bundled_disable` 关掉，这些事实不适用。

选线规则本身不动：bundle 默认线优先；没有默认线、兼容约束恰好剩一条时自动使用并
打印提示；多条候选时报错并提示 `--dep`；没有候选时报冲突。本次改造只改变约束来源，
不改变候选线的取舍方式。

副作用是 `bindings` 会少掉一些没人使用的 dep 线：未使用依赖不再被绑定，`notes` 里的
幽灵提示随之消失。闭包、下载、state 仍只消费闭包，结果不受影响；`audit` 复用同一份
绑定，未激活组件 feature 的 `available` 标记可能变化，属于预期。

### 5.2 加载检查：结构检查与依赖引用检查分开

`validate_refs` 改造前把两件事混在一起：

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
的 `build_spec` 会解析 preset 里的 `dep:x`。这两处现在都只为方案里的组件构建 spec：
组件名仍然全量检查，被 `--disable-default-component` 关掉或没被选中的组件不再要求
依赖已绑定。`Selection::parse` 只解析命令行/方案里的组件，不需要改。

依赖引用检查在 `plan::children` 里只对遍历到的节点做；`dep_configure` 在
`plan::resolve` 生成闭包后按闭包节点检查。`plan.rs` 的遍历规则不变。

如果需要对全部 recipe 做完整声明审计（包括未启用组件的依赖引用），应另做独立命令，
与普通 `plan` / `install` 的解析流程分开，不能让审计结果影响当前方案。

### 5.3 缺绑定时的错误文案

目标是把「声明错误」「没有可用候选」「有多个候选」分开，不把「bundle 没写默认线」
本身当成错误。

激活组件引用了 catalog 里存在、但本次没有绑定的依赖时，报出组件、引用位置和候选线：

```text
error: component:swoole 的 needs 里的 libcurl 没有绑定版本线；用 --dep libcurl=<线> 指定（可用：7.88, 8.23）
```

同一类提示也会从 `[component_options]`、`dep_configure` 或
`--component curl=dep:libcurl` 路径出现，文案里的引用位置相应换成 `dep` 或
`dep_configure`。

依赖已经绑定、但没有候选线同时满足产品和已选组件时，仍由选线阶段报冲突：

```text
error: libcurl 7.88 与当前产品/组件选择冲突（可用：8.23）
```

名字写错（catalog 里没有这个依赖）时：

```text
error: component:swoole 的 needs 指向不存在的依赖 dep:libcurl2
```

单线依赖在选线阶段就会自动绑定，被已选组件约束的多线依赖会在求交集时绑定或报错，
所以「没有绑定」的只可能是没有任何组件约束的多线依赖。修复方式仍是 `[deps]` 默认线
或 `--dep`，不要求 bundle 必须预先声明默认线；也不需要为了补齐绑定再跑一遍选线或
重新加载 recipe。

### 5.4 bundle 默认线、pin 和 lock

- bundle `[deps]`、`--dep` 和显式 pin 与兼容约束冲突时仍直接报错；
- 没有默认线时按现有规则处理：唯一候选自动使用并打印提示，多候选要求 `--dep`，
  无候选报冲突；不要求 bundle 必须为每个多线依赖预先写默认线；
- `effective_pins` 仍只对当前闭包生效；
- state 仍按闭包裁剪。

lock 的机制不变，但语义变了：闭包内的 dep 不再被「未选中组件」的约束否决。已装过
旧线、后来禁用相关扩展的场景，以前被未激活组件否决的历史 pin 现在可能被接受，
而不是报冲突。这是预期的语义变化，不是 bug；见 [LOCK.md](../manual/USER.md)。

### 5.5 ffi 与 libffi 的线

- 不为了复现问题往 `source.toml` 加假线。
- 同一版本线的补丁继续放在数组里（例如 `3.8` 下的 3.8.2、3.8.3），不新开线。
- 确实需要第二条真实线时（例如新的 ABI 系列），先按
  [ADD-RECIPE.md](ADD-RECIPE.md) 判断是否值得加，写真实 URL / sha256，跑构建验收。
- 加线后 `ffi.star` 的 `PRODUCT_DEP_LINES` 应列出 **ffi 能编过的所有线**，而不是只写
  bundle 默认线；和 `openssl.star` 的 `PRODUCT_LINES` 一样。
- `ffi.star` 的注释写明：只在选中 ffi 时参与约束；只要该系列允许用户启用 ffi，就
  必须有对应条目，缺了只影响选中 ffi 的方案，不影响未选中 ffi 的安装。

## 6. 落地步骤（已完成）

- [x] T1 `src/bind.rs`：`considered` 只取 `selected_components`，删掉 bundled 追加
      循环，更新注释。T1 和 T2 在同一批落地：只改这一处时，未选中 bundled recipe 的
      `needs` 会变成硬失败（见第 7 节的回归用例）。
- [x] T2 把加载阶段的依赖引用检查收窄到激活集合：
      - `src/recipe.rs`：`validate_refs` 拆成结构检查（所有已加载 recipe）和依赖引用
        检查（只覆盖闭包 target 和启用 feature）；未激活组件的 `needs` 不做运行时
        依赖解析；
      - `src/bundle.rs`：`presets` / `selection` 只为方案里的组件构建 spec。
      全量声明审计如需要，另做独立命令，不并入本任务。
- [x] T3 `src/plan.rs`：补闭包校验，激活目标 / 启用 feature 的 `needs` 必须已绑定；
      缺绑定时提示 `--dep`（候选为 catalog 全部线），拼写错误保留独立文案。这里只换
      报错，不重新选线、不重新加载 recipe。
- [x] T4 测试：见第 7 节。
- [x] T5 文档：`CONTRACT.md` / `SOLVER.md` / `LOCK.md` 同步；`ffi.star` 注释按 5.5 改。
- [x] T6 验收：跑第 8 节的命令和完整 CI。

## 7. 测试

单元测试：

- `src/plan.rs`：`inactive_component_dependency_does_not_block`、
  `active_missing_dependency_names_the_consumer_and_dep`、
  `unbound_dependency_hints_the_dep_flag`、`active_dep_configure_requires_the_dep`、
  `enabled_feature_dependency_is_checked`；
- `src/recipe.rs`：`bundle_specs_only_cover_selected_components`、
  `bundle_default_name_must_exist_even_when_not_selected`；
- 现有依赖线约束测试（`gd_product_dep_lines_cover_every_series`、选线冲突）保留。

集成测试（`tests/solver_scope.rs`，复制 recipes 并删掉 8.5 的 libcurl 默认线）：

- `inactive_component_does_not_constrain_or_block`：禁用 curl 后命令成功，且不再出现
  「自动使用唯一可用线」的幽灵提示；
- `active_component_auto_binds_the_only_allowed_line`：选中 curl 时，兼容约束把候选
  收敛到一条，自动使用并打印提示；
- `activated_component_without_candidate_gets_dep_hint`：选中 swoole、禁用 curl，
  报 `--dep libcurl=<线>` 并列出 7.88 / 8.23；
- `active_component_constraint_still_rejects_other_lines`：选中组件与显式 pin 冲突时
  仍然报错；
- `tests/recipe_smoke.rs` 覆盖 8 个 PHP 系列和 nginx 的默认 plan。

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
| `add` / `plan` / `scheme --lock` 等入口漏调闭包校验 | 按 `uses_resolver` 清单逐个确认 |
| lock 接受范围变宽 | 在 `LOCK.md` 写明：约束只来自当前闭包和已选组件；历史 pin 可能因此被接受 |
| `audit` 的 available 标记随绑定范围变化 | audit 不参与方案求解；全量审计保持独立，不把结果当构建依据 |
| 两遍解析换线后约束范围变化 | 第二遍仍用同一 `selected`，只换 pins；已有测试覆盖 |

## 10. 与其他文档的关系

- 约束来源和选线规则见 [SOLVER.md](SOLVER.md)；
- `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 和 bundle 的 preset / default 范围见
  [CONTRACT.md](CONTRACT.md)；
- lock 接受范围的变化见 [LOCK.md](../manual/USER.md)。
