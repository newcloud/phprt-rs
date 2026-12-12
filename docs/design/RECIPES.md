# recipes 模型

状态：已实现。

本文回答四层数据各自负责什么、谁引用谁，以及改 recipes 时哪些是硬约束。具体字段以
[CONTRACT.md](CONTRACT.md) 为准，新增或修改版本线的步骤见
[ADD-RECIPE.md](ADD-RECIPE.md)，面向人的快速入门见
[../manual/RECIPES.md](../manual/RECIPES.md)。

## 1. 四层数据

```text
recipes/catalog.toml
  组件 / 产品名 → 版本线 → 补丁数组（version、url、sha256）
        │
        │ 按线取默认补丁（数组里版本最大的一条）
        ▼
recipes/products/<产品>/<系列>.star     产品 recipe
recipes/components/<产品>/<名字>.star   组件 recipe
recipes/dep/<名字>.star                 依赖库 recipe
        │
        │ 声明允许的版本线、依赖槽、构建参数
        ▼
recipes/bundles/<产品>/<系列>.toml      默认方案
        │
        │ 选中的组件、默认线、domain 默认值
        ▼
.phprt/state.json                       实际装过的 line / version
```

| 层 | 文件 | 负责 | 不负责 |
| --- | --- | --- | --- |
| catalog | `recipes/catalog.toml` | 每条线有哪些补丁、源码地址、sha256 | 默认用哪条线、组件关系 |
| recipe | `products/`、`components/`、`dep/` | 构建参数、允许的版本线、依赖槽、feature | 默认装哪些、默认用哪条线、补丁号 |
| bundle | `bundles/<产品>/<系列>.toml` | 默认组件、默认依赖线、domain 默认值、组件 preset | 构建参数、补丁号、下载地址 |
| state | `.phprt/state.json` | 实际装过的 `line` / `version`、绑定、构建环境 | 源码地址、sha256、默认方案 |

补充规则：

- `products/*.star` 和 `components/*.star` 是 Starlark；`bundles/*.toml` 和
  `catalog.toml` 是 TOML。
- 补丁号只写在 `catalog.toml`。recipe 和 bundle 只写版本线，不写 `8.5.12` 这类补丁号。
- state 只记录实际装过的 `line` / `version`，不复制 `url` / `sha256`。解析时
  `--lock` 从 state 取版本、从 catalog 取源码。
- 默认线只在 bundle 里写一处。组件 recipe 只声明“允许 / 不允许哪些线”，不替用户选默认。
- 依赖库的默认线写在 bundle 的 `[deps]`；有独立版本线的组件写在 bundle 顶层。

## 2. 硬约束

违反下面任一条，加载、求解或 `audit` 会直接失败，不会静默忽略。

1. **补丁号只在 catalog。** recipe、bundle 出现补丁号就是错误来源；升级补丁只改
   `catalog.toml`，旧补丁保留。
2. **默认线只在 bundle。** 不要把同一个默认线在每个产品系列里重复声明，也不要靠约束
   恰好只剩一条来隐式选线。看到“自动使用唯一可用线”时，应在 bundle 写明确默认，或把
   约束收敛成只写例外。
3. **组件只声明允许的线。** `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 写事实，
   不写默认值；显式选择不满足时由求解器报冲突。
4. **每条线都要有 catalog 地址并通过构建。** 不能为了“可配置”新增未验证的线。
5. **`audit` 必须清零。** 上游 `configure` 选项要么进 `configure`，要么进 `features`，
   要么记成 `ignored` 并写理由。
6. **`prepare` 必须幂等。** 它在 standalone 构建前执行、会进构建签名，第二次执行不能
   再改坏源码。
7. **不新增没要求的参数和行为。** 只实现明确说出的用法；能由领域常识或现有契约推出的
   默认值，直接定下来并写进契约。
8. **dep recipe 不写产品关系，也不写来源能力。** 产品与库版本的对应、能否用
   bundled / system，都写在消费组件或产品 recipe 的 `need()` 里。
9. **Dep / Tool / Product 必须声明 `build`。** 用 `autoconf(...)` / `cmake(...)` /
   `script(...)`；不再写旧的 `configure` / `make` 字段。预编译 Tool 和宿主专用 Tool
   （catalog 没有同名条目）例外；Component 不允许 `build`。

## 3. 扩展点

| 要改的能力 | 文件 |
| --- | --- |
| 产品、SAPI、线程模型、模块等 domain | `products/<产品>/<系列>.star` 的 `product(domain = {...})`；默认值在 bundle `[段名] default` |
| 组件自己的版本线、依赖约束、feature | `components/<产品>/<名字>.star` 的 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` / `feature(...)` |
| 依赖库构建参数 | `dep/<名字>.star` 的 `dep(...)` / `target(ctx)` |
| 依赖来源能力、每个来源的 configure | 消费产品 / 组件 recipe 的 `need(...)`；默认来源在 bundle `[dep_sources]` |
| 默认组件、默认依赖线、组件 preset | `bundles/<产品>/<系列>.toml` 的 `[default_components]`、`[deps]`、`[component_presets]` |
| 产品共享 profile、工具、安装后动作、入口模板 | `products/<产品>/_profile.star` 的 `PROFILE` 与 `post_install` |
| 补丁、源码地址 | 只改 `recipes/catalog.toml` |
| 构建期工具 | `tools` 声明 + `recipes/tools/<名字>.star` |
| 上游查询规则 | `recipes/upstream/<组件名>.star` |

## 4. 继续阅读

- 字段、ctx、profile、bundle 结构：[CONTRACT.md](CONTRACT.md)
- 新增产品 / 组件 / 版本线、catalog 地址判定：[ADD-RECIPE.md](ADD-RECIPE.md)
- feature 取舍和默认值判据：[FEATURES.md](FEATURES.md)
- 产品 profile 与安装后动作：[PRODUCT.md](PRODUCT.md)
- catalog 数据模型与更新：[CATALOG-MODEL.md](CATALOG-MODEL.md)、
  [CATALOG-UPDATE.md](CATALOG-UPDATE.md)
- 选线和约束求解：[SOLVER.md](SOLVER.md)、[SOLVER-SCOPE.md](SOLVER-SCOPE.md)
- 可复制的定制步骤：[../agents/EXAMPLES.md](../agents/EXAMPLES.md)
