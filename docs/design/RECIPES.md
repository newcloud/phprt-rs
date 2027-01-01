# recipes 模型

状态：已实现。

本文回答 Package 布局中四层数据各自负责什么、谁引用谁，以及改 recipes 时哪些是硬约束。
具体字段以 [CONTRACT.md](CONTRACT.md) 为准，新增或修改版本线的步骤见
[ADD-RECIPE.md](ADD-RECIPE.md)，面向人的快速入门见
[../manual/RECIPES.md](../manual/RECIPES.md)。

## 1. 四层数据

```text
packages/**/source.toml
  源码段 → 版本线 → 补丁数组（version、url、sha256） + [upstream] / [upstreams.<名字>] 查询规则
        │
        │ 按线取默认补丁（数组里版本最大的一条）
        ▼
packages/product/<产品>/<产品>.star        产品 recipe
packages/components/<产品>/<名字>/*.star   组件 recipe
packages/dep/<名字>/*.star                 依赖库 recipe
packages/tools/<名字>/*.star               工具 recipe
        │
        │ 声明允许的版本线、依赖槽、构建参数
        ▼
bundles/platform/fedora43.toml              平台共享默认
bundles/product/<产品>/<产品>@<系列>.toml         产品系列默认方案
        │
        │ 选中的组件、默认线、domain 默认值
        ▼
.phprt/<安装目标>-<系列>/state.json       实际装过的 line / version
```

| 层 | 文件 | 负责 | 不负责 |
| --- | --- | --- | --- |
| package | `packages/**/package.toml` | 包身份、入口、角色、组件清单、依赖约束、`[provides]`、`[compat]` | 补丁号、下载地址、默认选择 |
| source | `packages/**/source.toml` | 每条线有哪些补丁、源码地址、sha256、`[upstream]` 或按线引用的 `[upstreams.<名字>]` | 默认用哪条线、组件关系 |
| recipe | `packages/**/*.star` | 构建参数、允许的版本线、依赖槽、feature | 默认装哪些、默认用哪条线、补丁号 |
| bundle | Platform `bundles/platform/*.toml`；Product `bundles/product/<产品>/<产品>@<系列>.toml`（默认 Tag）或 `<产品>-<tag>@<系列>.toml` | 默认组件、默认依赖线、可选 `pin` 固定当前 Bundle 的补丁版本、domain 默认值、组件 preset；Product Bundle 还决定可选安装目标 | 构建参数、源码数据、下载地址、全局 Pin 策略 |
| state | `.phprt/<安装目标>-<系列>/state.json` | 实际装过的 `line` / `version`、绑定、构建环境、目标与 Bundle 身份、Platform Bundle 选择 | 源码地址、sha256、默认方案 |

补充规则：

- `*.star` 是 Starlark；`package.toml`、`source.toml`、`bundles/**/*.toml` 是 TOML。
- 补丁号默认只写在 `source.toml`。recipe 只写版本线，不写 `8.5.14` 这类补丁号；bundle
  可以写声明性的 `{ version = "...", pin = "..." }`，只固定当前 Bundle 的依赖补丁，
  引用的仍是 catalog 里已经存在的版本，不修改 `source.toml`，也不是上游更新策略。
- state 只记录实际装过的 `line` / `version`，不复制 `url` / `sha256`。解析时
  `--lock` 从 state 取版本、从 `source.toml` 取源码。
- 默认线只在 bundle 里写一处。组件 recipe 只声明“允许 / 不允许哪些线”，不替用户选默认。
- 依赖库的默认线写在 bundle 的 `[deps]`；有独立版本线的组件写在 bundle 顶层。
- Platform Bundle 由 `--platform-bundle <name>` > `state.platform_bundle` > 唯一
  `default = true` 选择（当前默认 `fedora43.toml`；`debian13.toml` 为可选非默认配置）；
  名字取自文件 `name` 字段，重复 name、多个默认、无默认或未知名字都报错。它只影响
  共享默认值，不改变 `[target...]` 的平台判断。
- Product Bundle 固定 Header 为 `product` / `series` / `package_name` / `tag`；`product` 是逻辑产品，`package_name` 是 Product Package 自然定义名；文件名必须
  是 `{product}@{series}.toml`（default Tag）或 `{product}-{tag}@{series}.toml`（非默认 Tag）。
  `ProductBundleIndex` 扫描全部 Product Bundle 并按安装目标 `target_name@series` 选择，
  不再按 `default = true` 自动选择；文件名规范由 `python3 scripts/check-bundles.py` 检查。
  完整规则见 [CONTRACT.md](CONTRACT.md) 第 3 节与 [PRODUCT.md](PRODUCT.md) §4.5。

## 2. 硬约束

违反下面任一条，加载、求解或 `audit` 会直接失败，不会静默忽略。

1. **补丁号默认只在 source.toml。** recipe 不写补丁号；bundle 的 `pin` 是声明性固定，
   只能引用 catalog 该线已有版本，不改 `source.toml`，不能替代上游更新。升级补丁只改
   对应包的 `source.toml`，旧补丁保留。
2. **默认线只在 bundle。** 不要把同一个默认线在每个产品系列里重复声明，也不要靠约束
   恰好只剩一条来隐式选线。看到“自动使用唯一可用线”时，应在 bundle 写明确默认，或把
   约束收敛成只写例外。
3. **组件只声明允许的线。** `package.toml` 的 `[compat]` 或 `[components.<名>.deps]`
   写事实，不写默认值；显式选择不满足时由求解器报冲突。
4. **每条线都要有 source 地址并通过构建。** 不能为了“可配置”新增未验证的线。
5. **`audit` 必须清零。** 上游 `configure` 选项要么进 `configure`，要么进 `features`，
   要么记成 `ignored` 并写理由。
6. **`prepare` 必须幂等。** 它在 standalone 构建前执行、会进构建签名，第二次执行不能
   再改坏源码。
7. **不新增没要求的参数和行为。** 只实现明确说出的用法；能由领域常识或现有契约推出的
   默认值，直接定下来并写进契约。
8. **dep recipe 不写产品关系，也不写来源能力。** 产品与库版本的对应、能否用
   bundled / system，都写在消费组件或产品 recipe 的 `need()` 里。
9. **Dep / Tool / Product 必须声明 `build`。** 用 `autoconf(...)` / `cmake(...)` /
   `meson(...)` / `script(...)`；预编译 Tool 和宿主专用 Tool（没有同名 `source.toml`）例外；
   Component 不允许 `build`。

## 3. 扩展点

| 要改的能力 | 文件 |
| --- | --- |
| 产品、SAPI、线程模型、模块等 domain | `packages/product/<产品>/<产品>.star` 的 `product(domain = {...})`；默认值在 Bundle `[段名] default` |
| 外部组件版本线、依赖约束、feature | `packages/components/<产品>/<名字>/package.toml` 的 `[compat]` + `<名字>.star` 的 `feature(...)` |
| 内置组件 Recipe、核心组件、依赖约束 | `packages/product/<产品>/package.toml` 的 `[component_recipes]`、`core_components`、`[components.<名>.deps]`（单系列）或 `[components.<名>.deps."<系列>"]`（多系列）、`[deps]` / `[deps."<系列>"]` |
| 依赖库构建参数 | `packages/dep/<名字>/<名字>.star` 的 `dep(...)` / `target(ctx)` |
| 依赖来源能力、每个来源的 configure | 消费产品 / 组件 recipe 的 `need(...)`；默认来源在 Bundle `[dep_sources]` |
| 默认组件、默认依赖线、组件 / 依赖 Options | `bundles/product/<产品>/<产品>@<系列>.toml` 的 `[default_components]`、`[deps]`、`[components]`、`[component_options]`、`[dep_options]` |
| 产品共享 profile、工具、安装后动作、入口模板 | `packages/product/<产品>/_profile.star` 的 `PROFILE` 与 `post_install` |
| 补丁、源码地址 | 只改对应包的 `source.toml` |
| 构建期工具 | `tools` 声明 + `packages/tools/<名字>/` |
| 可选：包内使用配置 / 知识留存 | 对应包自己的 `share/`（`NOTES.md`、按需 `.example`、测试脚本）；产品 / 组件 / 依赖库 / 工具各写各的，见 [ADD-RECIPE.md](ADD-RECIPE.md) §1.1 |
| 上游查询规则 | 对应包的 `source.toml` `[upstream]` 或 `[upstreams.<名字>]`（多 upstream 示例见 `packages/dep/libpq/source.toml`） |

## 4. 继续阅读

- 字段、ctx、profile、bundle 结构：[CONTRACT.md](CONTRACT.md)
- 新增产品 / 组件 / 版本线、源码地址判定：[ADD-RECIPE.md](ADD-RECIPE.md)
- feature 取舍和默认值判据：[FEATURES.md](FEATURES.md)
- 产品 profile 与安装后动作：[PRODUCT.md](PRODUCT.md)
- 数据模型与更新：[CATALOG-MODEL.md](CATALOG-MODEL.md)、
  [CATALOG-UPDATE.md](CATALOG-UPDATE.md)
- Package 布局与加载流程：[PACKAGE-MIGRATION.md](PACKAGE-MIGRATION.md)
- 选线和约束求解：[SOLVER.md](SOLVER.md)、[SOLVER-SCOPE.md](SOLVER-SCOPE.md)
- 可复制的定制步骤：[../agents/EXAMPLES.md](../agents/EXAMPLES.md)
