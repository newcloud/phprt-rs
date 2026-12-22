# Product Package 声明精简方案

状态：已完成（2026-12-22，本次提交）。仅作历史；现行行为见
[design/CONTRACT.md](../../design/CONTRACT.md)、
[design/RECIPES.md](../../design/RECIPES.md)、
[design/ADD-RECIPE.md](../../design/ADD-RECIPE.md)。

本文记录 Product Package 声明模型的精简：用 `series` 的值类型区分单系列和多系列，用
`[component_recipes]` 与 `core_components` 显式声明组件，依赖表按 `series` 形状书写。

与现有方案的关系：

- 不修改 Bundle DSL、Component Package 的 `[compat]`、Resolver、State 和 CLI。
- 多系列依赖继续按系列分表，不引入公共依赖或差异覆盖。
- [Package 与 Bundle 声明模型梳理及渐进式重构.md](<../../plan/Package 与 Bundle 声明模型梳理及渐进式重构.md>)
  中关于 Product Package 声明形态的部分以本文及现行 `design/CONTRACT.md` 为准。

## 1. 声明模型

```text
ProductPackage
├─ series: "8.6" | ["1.29", "1.30", "1.31"]        # 字符串=单系列，数组=多系列
├─ component_recipes?: { 组件名: "Package内相对.star路径" }
├─ core_components?: ["核心组件名", ...]
├─ components?: { 组件名: { deps?: DepTable } }    # 只给 component_recipes 中的组件写依赖
└─ deps?: DepTable                                 # 产品自身依赖

DepTable
├─ 单系列: { 依赖槽: ["版本线", ...] }
└─ 多系列: { "<系列>": { 依赖槽: ["版本线", ...] } }
```

三类声明互不混用：

| 声明 | 写法 | 含义 |
| --- | --- | --- |
| 有独立 Recipe 的内置组件 | `[component_recipes]` 中一项 | 可单独选择/移除的 bundled 组件 |
| 无独立 Recipe 的核心组件 | `core_components` 名单 | 由产品本体编入，不可单独选择 |
| 组件依赖约束 | `[components.<名>.deps]` 或 `[components.<名>.deps."<系列>"]` | 按系列形状选择写法 |
| 产品自身依赖约束 | `[deps]` 或 `[deps."<系列>"]` | 按系列形状选择写法 |

## 2. 写法示例

### 2.1 单系列

```toml
schema = 1
kind = "product"
name = "php"
id = "php-8.6"
series = "8.6"
recipe = "php.star"

core_components = ["bcmath", "calendar", "ctype"]

[component_recipes]
curl = "ext/curl.star"
gd = "ext/gd.star"
sysvmsg = "ext/sysvmsg.star"

[components.curl.deps]
libcurl = ["8.23"]

[components.gd.deps]
zlib = ["1.3"]
libpng = ["1.6"]

[deps]
libxcrypt = ["4.5"]
```

### 2.2 多系列

```toml
series = ["1.29", "1.30", "1.31"]

[component_recipes]
curl = "ext/curl.star"

[components.curl.deps."1.29"]
libcurl = ["8.23"]

[deps."1.29"]
openssl = ["3.0", "3.5", "4.0"]
```

### 2.3 新旧对照

| 项 | 旧写法 | 新写法 |
| --- | --- | --- |
| 单系列 | `series = ["8.6"]` | `series = "8.6"` |
| 多系列 | `series = ["1.29", "1.30"]` | 不变 |
| 组件 Recipe | `[components.gd]` + `recipe = "ext/gd.star"` | `[component_recipes]` 中 `gd = "ext/gd.star"` |
| 核心组件 | 空 `[components.bcmath]` | `core_components = ["bcmath", ...]` |
| 单系列组件依赖 | `[components.gd.deps."8.6"]` | `[components.gd.deps]` |
| 单系列产品依赖 | `[deps."8.6"]` | `[deps]` |
| 多系列依赖 | 按 `."<系列>"` 分表 | 不变 |

## 3. 规则

### 3.1 `series`

| 编号 | 规则 |
| --- | --- |
| S1 | `series` 必填，类型为字符串或字符串数组。 |
| S2 | 字符串非空；数组至少两个元素、元素非空且不重复；单元素数组报错。 |
| S3 | 内部归一化为 `Vec<String>`，下游仍按现有 `Package.series` 查询。 |
| S4 | 单系列依赖表直接写依赖槽；多系列依赖表按 `series` 分表。 |
| S5 | 单系列写 `[deps."8.6"]` / `[components.x.deps."8.6"]` 报错。 |
| S6 | 多系列依赖表的系列键必须属于当前 Package 的 `series`；未列出的系列不生成约束。 |
| S7 | Component Package 的 `[compat.<线>].series` 保持原有数组解析。 |
| S8 | `schema` 保持 `1`；旧写法不兼容，解析时给出明确错误。 |

### 3.2 `[component_recipes]`

| 编号 | 规则 |
| --- | --- |
| R1 | 仅 Product Package 允许顶层 `[component_recipes]`，键为非空组件名，值为字符串路径。 |
| R2 | 每个键显式添加一个有独立 Recipe 的 bundled 组件，进入 `Package.components`。 |
| R3 | 路径必须是当前 Package 目录内的相对 `.star` 路径；绝对路径、`..`、越界、非 `.star`、文件缺失均报错。 |
| R4 | 同一 Package 内两个组件不得指向同一个 Recipe 文件（按规范化后的真实路径判断）。 |
| R5 | 文件名和目录不要求与组件名或 `ext/` 一致，例如 `x = "xxx.star"` 合法。 |
| R6 | 不扫描目录自动发现组件；仓库测试校验 `ext/*.star` 均已登记。 |
| R7 | 旧 `[components.<名>].recipe` 直接报错，提示改用 `[component_recipes]`。 |
| R8 | 没有依赖的组件只写 `[component_recipes]` 一项。 |

### 3.3 核心组件与依赖引用

| 编号 | 规则 |
| --- | --- |
| C1 | 无独立 Recipe 的核心组件由顶层 `core_components` 显式名单声明。 |
| C2 | `core_components` 非空、不能重复，不能与 `[component_recipes]` 的键重叠。 |
| C3 | 核心组件没有独立 Recipe，不能单独选择或移除，也不能声明依赖。 |
| C4 | `[components.<名>.deps...]` 的 `<名>` 必须在 `[component_recipes]` 登记；未登记或旧空表 `[components.<名>]` 报错。 |
| C5 | 产品 bundled 组件集合 = `[component_recipes]` 的键 + `core_components`。 |

### 3.4 路径与解析

路径复用现有 `resolve_package_file` 校验：必须在 Package 内、必须是 `.star`、必须存在且不能越界。
解析结果继续向 `recipe.rs` / `bind.rs` 提供现有结构：

```text
Package.series: Vec<String>
Package.components:
  组件名 -> { recipe: Option<PathBuf>, deps: 系列 -> 依赖槽 -> 允许版本线 }
Package.deps: 系列 -> 依赖槽 -> 允许版本线
```

`component_recipes` 生成有 `recipe` 的组件，`core_components` 生成无 `recipe` 的核心组件，
`[components.<名>.deps]` 只更新对应 Recipe 组件的依赖约束。

## 4. 迁移与实现

- 迁移 `packages/product/php-7.4` ～ `php-8.6`：`series` 改字符串；38 个 `ext/*.star` 收进
  `[component_recipes]`；核心组件收进 `core_components`；组件依赖和存在的顶层依赖改扁平表。
- 迁移 `greatsql`、`frankenphp` 的单系列声明；`nginx` 保持多系列声明。
- `src/package.rs` 增加 Product 专用 `series` 解析、`[component_recipes]` / `core_components`
  解析、依赖表形状分支、路径去重和旧写法错误提示。
- `scripts/check-bundles.py` 将字符串 `series` 归一为列表，并把 `component_recipes` 与
  `core_components` 合并为 bundled 组件集合。
- 迁移测试内联 Product Package 夹具，并补充解析与校验测试。

## 5. 验证

已执行：

```bash
cargo fmt --all
cargo test --workspace
cargo test --workspace -- --include-ignored
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release
python3 scripts/check-bundles.py
```
