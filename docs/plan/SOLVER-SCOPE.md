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

同类问题还会让 `PRODUCT_DEP_LINES` 必须为每个系列写全。`recipes/components/php/ffi.star`
现在写着「8 个系列都必须写……缺一个系列，那个系列即使不选 ffi 也会在 bind 阶段失败」，
原因就是未选中的组件也参与约束。

### 1.3 根因

不是「提前加载了 bundled recipe」，而是**把加载时能读到 `needs` 当成了 `needs`
必须立刻有绑定**。

`src/recipe.rs:1908` 的 `validate_refs` 检查所有已加载 target 的 `needs`、
`feature.needs`、`dep_configure`，用的是：

```rust
if !self.targets.contains_key(&id) {
    bail!("{} 的 needs 指向不存在的依赖 {id}", t.id());
}
```

而依赖库的 recipe 只有在 `bindings` 里有版本线时才加载
（`src/recipe.rs:2199`「没绑定版本线的多线依赖库不加载」）。为了不让未激活组件的
`needs` 报错，`bind.rs` 只好让这些组件也贡献约束——`needs` 能不能解析，和组件
有没有进入构建图，被绑成了一个条件。

### 1.4 影响分级

| 级别 | 内容 | 说明 |
| --- | --- | --- |
| 已确认 | 文档与实现不一致 | 文档写「只由已选组件」，代码收集全部 bundled |
| 已确认 | 三类过度约束 | 禁用扩展后，显式换多线依赖的线会被未选中组件否决 |
| 已确认 | 幽灵自动绑定提示 | 未选中组件的约束会把不在构建图里的 dep 绑上并打印「注意」 |
| 潜在 | 维护陷阱 | 依赖新增线、bundle 默认前进时，无关安装会失败；`PRODUCT_DEP_LINES` 必须每系列写全 |
| 不是问题 | 默认安装、构建闭包、下载、state | 默认安装里 `openssl` / `curl` / `libxml` 都被选中；bindings 不决定构建图，state 按闭包裁剪 |

## 2. 目标与非目标

目标：

- 依赖线约束只由已选组件和产品本身贡献；
- 只有进入构建图的 `needs` 才要求对应依赖有绑定；
- 错误信息指出缺哪条 bundle 默认线或该用哪个 `--dep`；
- 不改变默认安装、补丁选择、构建顺序、state 和 lock 的现有结果。

非目标：

- 不改构建、解压、下载、安装逻辑；
- 不为复现问题往 catalog 加假版本线；
- 不新增「所有多线依赖必须在 bundle 写默认线」的全局硬规则，闭包校验报清楚即可。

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

缺的是阶段 2 的约束范围和阶段 3 的校验时机。

## 4. 现状与缺口

| 位置 | 现在 | 改造 |
| --- | --- | --- |
| `src/bind.rs:207-225` | `considered` = 已选 + 全部有 recipe 的 bundled | `considered` = 已选组件 |
| `src/bind.rs:241-291` | 未选中组件的 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 也进入约束 | 只处理已选组件 |
| `src/recipe.rs:1908-1983` | `validate_refs` 对所有已加载 target 检查依赖引用是否**已绑定** | 拆成静态名字检查和闭包绑定检查 |
| `src/recipe.rs:2199-2203` | 未绑定版本线的多线依赖 recipe 不加载 | 保留；闭包需要它时报缺绑定 |
| `src/recipe.rs:2327-2342` | bundled 组件无条件求值 | 保留，这是「加载声明」 |
| `src/plan.rs:60-92` | 访问 `needs` 时缺 target 报 `未知目标 dep:x` | 报「哪个组件需要它、该写哪里」 |
| `src/lock.rs:84-133` | 只 pin 当前闭包 | 不变 |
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

### 5.2 阶段 3：静态检查与动态检查分开

`validate_refs` 现在把两件事混在一起：

- 声明写没写对（名字是不是真实依赖）；
- 依赖有没有被绑定（版本线解出来没有）。

拆成两层：

| 检查 | 范围 | 依据 | 失败示例 |
| --- | --- | --- | --- |
| 静态：`needs` / `feature.needs` / `dep_configure` 的名字必须是真实 dep | 所有已加载 target | catalog / 元数据里的 dep 名单 | `component:x 的 needs 引用了 catalog 没有的依赖 libcurl2` |
| 动态：闭包节点的 `needs` 必须有已加载的 dep target | `plan::resolve` 的闭包 | bindings | `component:swoole 需要 dep libcurl，但 bundle 没写默认线` |

静态检查保留，是为了让未激活组件里的拼写错误仍然在加载阶段暴露；它只判断名字
存在，不要求绑定。动态检查放在 `plan::resolve` 或紧接其后的闭包校验里，只覆盖
真正要构建的节点。

实现上可以选一种：

1. 给 `Registry::from_targets` 传入 dep 名字集合，`validate_declarations` 只查名字；
   闭包校验作为单独函数接收 `&[&Target]`；
2. 保留 `validate_refs` 处理结构性字段，把依赖引用检查移到 `main.rs` 拿到元数据后
   执行。

两种都不改变 `plan.rs` 的遍历规则。

### 5.3 缺绑定时的错误文案

目标是把「声明错误」和「配置缺默认线」分开。建议：

```text
error: 组件 swoole 需要 dep libcurl，但 bundle php/8.5.toml 的 [deps] 没写默认线，
       也没有已选组件约束它
  修复：在 [deps] 写 libcurl = <线>，或传 --dep libcurl=<线>
```

名字写错时仍然是：

```text
error: component:swoole 的 needs 引用了 catalog 没有的依赖 libcurl2
```

### 5.4 bundle 默认线、pin 和 lock 不变

- bundle `[deps]` 和 `--dep` 仍是硬要求，冲突直接报错；
- 显式 pin 不在允许集合里仍报错；
- `effective_pins` 仍只对当前闭包生效；
- state 仍按闭包裁剪。

改造后唯一的行为变化是：闭包内的 dep 不再被「未选中组件」的约束否决。已装过
旧线、后来禁用相关扩展的场景，旧 pin 会被接受，而不是报冲突。

### 5.5 ffi 与 libffi 的线

- 不为了复现问题往 `recipes/catalog.toml` 加假线。
- 同一版本线的补丁继续放在数组里（例如 `3.8` 下的 3.8.2、3.8.3），不新开线。
- 确实需要第二条真实线时（例如新的 ABI 系列），先按
  [ADD-RECIPE.md](../ADD-RECIPE.md) 判断是否值得加，写真实 URL / sha256，跑构建验收。
- 加线后 `ffi.star` 的 `PRODUCT_DEP_LINES` 应列出 **ffi 能编过的所有线**，而不是只写
  bundle 默认线；和 `openssl.star` 的 `PRODUCT_LINES` 一样。
- 改造完成后，`ffi.star` 的注释不再写「8 个系列都必须写」，改为「只在该系列默认
  启用 ffi 时必写；未选中 ffi 不参与约束」。

## 6. 落地步骤

- [ ] T1 `src/bind.rs`：`considered` 只取 `selected_components`，删掉 bundled 追加
      循环，更新注释。
- [ ] T2 `src/recipe.rs`：把 `validate_refs` 拆成静态声明检查（所有 target）和
      依赖引用检查；保留 tools / modes / bundled / components 等结构校验。
- [ ] T3 `src/plan.rs` 或 `src/main.rs`：补闭包校验，报「组件 X 需要 dep Y，bundle
      缺默认线」；保留拼写错误的独立文案。
- [ ] T4 测试：新增「未选中组件不影响依赖线」「已选组件仍影响」「缺默认线报错可读」
      三类用例；现有测试全部保留。
- [ ] T5 文档：`CONTRACT.md` / `SOLVER.md` 补一句「未选中的内置组件不参与依赖线
      求解」；`ffi.star` 注释按 5.5 改。
- [ ] T6 验收：跑第 8 节的命令和完整 CI；落地后按第 10 节处理本文。

## 7. 测试计划

单元测试（`src/bind.rs`）：

- 未选中的 `curl` 不再约束 `libcurl`：`resolve(..., &[], pins{libcurl=7.88})` 成功；
- 选中 `curl` 时同一 pin 报冲突；
- 未选中的 `openssl` 不再约束 `openssl`：8.4、已选 `swoole`、pin `openssl=4.0` 成功；
- 现有 `gd_product_dep_lines_reject_other_lines` 保留，验证选中时约束仍生效。

集成测试（`tests/`）：

- PHP 8.4 禁用 openssl 默认组件 + `--component swoole --dep openssl=4.0` 成功；
- PHP 8.5 禁用 curl 默认组件 + `--dep libcurl=7.88` 成功；
- 构造 bundle 缺少 `libcurl` 默认线、选中 swoole：报「组件 swoole 需要 dep libcurl」，
  不再报 `needs 指向不存在的依赖`；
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

预期：前两组退出 0；后三条退出 0。若构造缺少 bundle 默认线的场景，退出 1 并给出
5.3 的报错。

## 9. 风险与取舍

| 风险 | 处理 |
| --- | --- |
| 未激活组件的 `needs` 拼写错误失去早检查 | 保留静态名字检查 |
| 漏写多线依赖默认线时错误变晦涩 | 闭包校验给专门文案 |
| `add` / `plan` / `scheme --lock` 等入口漏调闭包校验 | 按 `src/main.rs:2299` 的 `uses_resolver` 清单逐个确认 |
| 旧 lock pin 行为变宽松 | 在 LOCK.md 写明：约束只来自当前闭包和已选组件 |
| 两遍解析（`src/main.rs:1028`）换线后约束范围变化 | 第二遍仍用同一 `selected`，只换 pins；补回归测试 |

## 10. 实施后的文档处理

落地后：

- 把本文 §5 合进 [SOLVER.md](../SOLVER.md) 的约束一节和
  [CONTRACT.md](../CONTRACT.md) 的 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 说明；
- 删除 `docs/plan/SOLVER-SCOPE.md`，同步 [DESIGN.md](../DESIGN.md) §14.2 的索引；
- 如果保留为设计记录，从 `plan/` 移到 `docs/notes/`，并写清验证方法。
