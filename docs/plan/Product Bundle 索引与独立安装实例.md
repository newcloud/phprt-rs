# Plan：Product Bundle 索引与独立安装实例

状态：方案，未实现。

本文取代先前两版 Product Bundle 草稿（`Product Bundle 索引与多变体安装目标.md` 和
`Product Bundle 索引、多产品形态与独立安装实例.md`），实施以本文为准。

## 1. 目标

当前 Product Bundle 已经允许同一个逻辑 Product、同一个 Series 声明多个构建方案，但
现有加载流程主要围绕 `default = true` 的 Bundle 展开，其他 Bundle 尚未形成完整的
索引、查询和用户选择机制，不同形态也没有独立的安装实例路径。

本次改造的目标：

1. 加载并索引全部 Product Bundle，而不只是默认方案。
2. 使用统一的 `tag` 标识不同产品形态。
3. 强制统一 Product Bundle 文件命名规范。
4. 通过仓库脚本检查 Bundle 文件名、Header、Package 引用及唯一性，不新增 `phprt check` 命令。
5. 允许用户查询某个 Product、Series 下所有可用安装方案。
6. 允许用户通过生成的安装目标选择指定 Bundle。
7. `list --available` 与 `install` 使用同一套 Product Bundle Index。
8. 不同 Bundle 对应的安装实例拥有独立的 State、Lock、构建目录、日志和安装路径。
9. 保证 Bundle 身份能够贯穿 add/remove/update/reset/reinstall/scheme/list 等生命周期。

本次不引入自由组合变体的能力。用户能够选择的产品形态，仍然由仓库中实际维护的
Product Bundle 决定。

本次不新增 `phprt check` 命令；Bundle 校验脚本只服务于仓库维护检查，安装和 list
运行时仍由 Rust 的 Product Bundle Index 做同样的严格校验，不能依赖脚本先跑过。

本次不新增或修改 Platform Bundle 选择机制，不引入 `--platform-bundle` 参数。

## 2. 开始实施前检查当前实现

修改代码之前，先阅读当前分支的代码和文档，确认现有实现是否已经发生变化。

重点检查：

- `src/bundle.rs`
- `src/package.rs`
- `src/main.rs`
- `src/state.rs`、`src/lock.rs`、`src/layout.rs`、`src/marker.rs`
- `src/build.rs` 中产品、组件、依赖的构建目录、日志、锁和安装树路径
- 当前 Product Bundle / Platform Bundle TOML 声明
- PackageIndex 的发现、索引和查询逻辑
- BundleLayers 的加载流程
- State、marker 的结构及路径生成逻辑
- install/add/remove/update/reset/reinstall/scheme/plan/graph/audit/buildimages 生命周期
- 相关测试及历史设计文档

以当前代码为准，复用现有类型和解析流程。不要先入为主地重写 Bundle、Package 或
Resolver 架构。如果实际代码与本 Plan 不一致，先判断差异，再决定如何调整。

## 3. 明确对象职责

本次继续保持 Package、Product Bundle 和 Product Bundle Index 三个对象的职责边界。

### 3.1 Package

Package 表示具体的构建实现。

例如：

- `php-8.5`
- `php-8.6`
- `nginx`（覆盖 1.29 / 1.30 / 1.31）
- `greatsql`
- `frankenphp`

当前仓库中每个 PHP 系列只有一个 `php-<系列>` Product Package；`frankenphp` 是独立
的逻辑 Product 和 Product Package；`zts` 当前是 PHP 的 `thread_safety` 选项，不是
独立 Package。本 Plan 不要求新增 `php-8.5-zts-static`、`php-8.5-frankenphp` 这类
Package；只有在仓库实际新增对应 Package 和 Bundle 后，这些安装目标才存在。

Package 不负责决定用户可以选择多少种产品形态。

现有 `PackageIndex` 继续负责：

- Package 发现
- Package 索引
- Package ID 查询
- Package 类型识别

Product Bundle 通过 `package_name` 精确引用 Product Package。

不要使用逻辑 Product 名称查询代替 Package ID 查询。

### 3.2 Product Bundle

Product Bundle 表示仓库维护的一个产品构建方案。

它决定：

- 属于哪个逻辑 Product。
- 属于哪个 Series。
- 使用哪个 Product Package。
- 该产品形态对应什么 Tag。
- 该方案的组件、依赖、Feature 和构建配置。

同一个 Product Package 可以被多个 Bundle 引用；不同 Bundle 也可以引用不同 Product
Package。

用户可选择的产品形态数量由 Product Bundle 决定，而不是由 Package 数量决定。

### 3.3 Product Bundle Index

建立统一的 Product Bundle Index，负责：

- 收集全部 Product Bundle。
- 验证 Bundle 文件名、Header 和目录位置。
- 验证 Package 引用。
- 验证 Bundle 身份和安装目标唯一性。
- 查询某个 Product、Series 下的所有 Bundle。
- 根据用户安装目标解析唯一 Bundle。
- 为 `list --available` 和 `install` 提供相同的数据来源。

不新增另一套 Resolver。

不让 PackageIndex 承担 Bundle 的选择职责。

## 4. Product Bundle Header 设计

原有 Header：

```toml
product = "php"
series = "8.5"
package = "php-8.5"
name = "default"
default = true
```

调整为：

```toml
product = "php"
series = "8.5"
package_name = "php-8.5"
tag = "default"
```

字段职责：

| 字段 | 职责 |
| --- | --- |
| `product` | 逻辑 Product 名称，用于匹配 phprt Domain |
| `series` | 产品系列 |
| `package_name` | 实际使用的 Product Package ID |
| `tag` | 产品形态标识，同时参与安装目标生成 |

字段之间不能互相替代：

- `product` 不是 Package ID。
- `package_name` 不是逻辑 Product 名称。
- `tag` 不是 Package 名称，也不是任意用户别名。
- Product Bundle 不再使用 `package`、`name`、`default` 字段。

`tag = "default"` 是一个特殊的保留值。它只用于表示不需要额外产品形态后缀的安装
目标，不承担默认 Bundle 自动选择机制。

### 4.1 作用范围

上述 Header 变更只适用于 Product Bundle（`bundles/product/` 下）。

Platform Bundle（`bundles/platform/default.toml`）继续使用现有的 `name` 和 `default`
字段及现有加载、选择逻辑，本次不引入 Product Bundle 的 Tag 机制，也不改变
Platform Bundle 的选择逻辑。

### 4.2 Tag 与标识符规则

每个 Product Bundle 必须声明 `tag`。

规则集中在一处实现，Product / Tag / Series 都按同一套标识符规则检查：

1. `tag` 不允许缺失，不允许为空。
2. 只允许小写 ASCII 字母、数字和连字符（`[a-z0-9-]`）。
3. 不允许首尾连字符，不允许连续连字符；等价的正则形式为
   `^[a-z0-9]+(-[a-z0-9]+)*$`。
4. `default` 为保留 Tag。
5. 同一个 `product + series` 下，Tag 不允许重复。
6. 不允许通过其他字段覆盖 Tag 生成的安装目标。
7. `product`、`series` 也要拒绝会破坏路径或目标语法的字符；具体合法范围与现有
   Package ID / 系列标识保持一致，由同一验证函数统一检查。

统一验证函数放在 Rust 的 Bundle / Package 公共校验路径中，脚本和运行时使用同一套
文字规则。

## 5. Product Bundle 文件命名规范

所有 Product Bundle 文件必须使用统一格式：

```text
{product}-{tag}@{series}.toml
```

文件继续放在对应产品目录下：

```text
bundles/product/php/
├── php-default@8.5.toml
└── php-default@8.6.toml

bundles/product/nginx/
├── nginx-default@1.29.toml
├── nginx-default@1.30.toml
└── nginx-default@1.31.toml

bundles/product/greatsql/
└── greatsql-default@8.4.toml

bundles/product/frankenphp/
└── frankenphp-default@1.14.toml
```

即使是 `default` 形态，也必须保留 `default`，不允许省略。

如果未来仓库实际新增了非默认 Package，例如（仅示意，当前仓库没有）某个逻辑 Product
`demo` 的 Product Package `demo-1.0-minimal`，则对应文件为：

```text
bundles/product/demo/demo-minimal@1.0.toml
```

Header 必须是：

```toml
product = "demo"
series = "1.0"
package_name = "demo-1.0-minimal"
tag = "minimal"
```

### 5.1 文件名与 Header 对应关系

| 文件名部分 | TOML 字段 |
| --- | --- |
| product | `product` |
| tag | `tag` |
| series | `series` |

文件名中的三个身份字段必须与 Header 完全一致。

实现校验时不能用字符串切分推断 product 和 tag，因为两者都可能包含连字符。应从
TOML 的 Header 拼出期望文件名：

```text
format!("{product}-{tag}@{series}.toml")
```

再与实际文件名比较。

文件所在目录名也必须等于 Header 的 `product`（例如 `bundles/product/php/` 只能放
`product = "php"` 的 Bundle）。

### 5.2 只有 Product Bundle 受此命名规范约束

Platform Bundle 的路径和命名保持现有规则，不受 `{product}-{tag}@{series}.toml`
约束。

### 5.3 文件名是强制约束

以下情况均属于声明错误：

- 文件名不符合规定格式。
- 文件名中的 Product / Tag / Series 与 Header 不一致。
- 文件所在产品目录与 Header 的 `product` 不一致。
- 文件名缺少 Tag。
- 使用旧的 `{product}@{version}.toml` 命名方式（包括当前的 `php-8.5.toml` 等）。

不允许运行时自动修正文件名或从文件名推断缺失的 Header 字段。

TOML Header 仍然是 Bundle 内容的声明来源，文件名负责与 Header 进行一致性校验。

## 6. 安装目标生成规则

安装目标由 Product Bundle Index 统一生成。

格式：

```text
{product}-{tag}@{series}
```

特殊处理：

```text
tag == "default"
    → {product}@{series}

tag != "default"
    → {product}-{tag}@{series}
```

例如：

| Product | Tag | Series | 安装目标 | 说明 |
|---|---|---|---|---|
| php | default | 8.5 | `php@8.5` | 保持现有目标 |
| nginx | default | 1.30 | `nginx@1.30` | 保持现有目标 |
| greatsql | default | 8.4 | `greatsql@8.4` | 保持现有目标 |
| frankenphp | default | 1.14 | `frankenphp@1.14` | 保持现有目标 |
| demo | minimal | 1.0 | `demo-minimal@1.0` | 仅示意，需实际存在 Bundle/Package |

这里不再存在默认 Bundle 选择机制。`default` 只是安装目标生成时的特殊 Tag。

同一个 Product、Series 下可以没有 `default`，也可以有多个非 default Tag。用户必须
选择实际存在的安装目标。不允许因为没有 `default` 就自动选择其他 Bundle。

### 6.1 显式补丁版本

当前 CLI 支持直接写补丁版本，例如：

```bash
phprt install php@8.5.12
```

改造后继续保持并扩展到变体目标：

```bash
phprt install php-zts-static@8.5.12
```

用户输入在 `@` 后可以是 Series，也可以是属于该 Series 的精确 Patch 版本。
解析顺序：

1. `split_target` 只负责拆出 `requested_target` 和 `requested_version`。
2. 先按 `requested_target` 在 Product Bundle Index 中找出候选条目。
3. 在候选中匹配 Series：
   - `requested_version` 等于某条目的 `series`：该条目对应的 Series；
   - 否则复用现有 Product Package / Catalog / Recipe 的补丁解析规则，判断
     `requested_version` 属于哪个 Series 的补丁；
   - 必须唯一命中一个候选；多个候选命中时报歧义错误，零个命中时报明确错误。
4. 用确定的 `series` 调用 `ProductBundleIndex.resolve(requested_target, series)`。
5. 解析出的 Patch 版本继续走现有 `select_product_patch`，显式补丁的判断保持为
   `requested_version != series`。

Bundle 身份（State、Lock、查询）按 `requested_target + series`；实际安装树、marker、
备份按 `requested_target + patch_version`。默认目标 `php` 的现有路径保持不变。

## 7. Product Bundle Index

在 `src/bundle.rs` 中实现，具体类型根据现有代码风格调整。

### 7.1 索引条目

```rust
pub struct ProductBundleEntry {
    pub product: String,
    pub series: String,
    pub package_name: String,
    pub tag: String,
    pub target_name: String,
    pub source_file: PathBuf,
}
```

其中：

- `target_name` 由索引根据 `product + tag` 生成。
- 不在 TOML 中重复声明 `target_name`。
- 不允许用户自行覆盖生成规则。

索引：

```rust
pub struct ProductBundleIndex {
    pub entries: Vec<ProductBundleEntry>,
}
```

实际实现可以使用现有项目更合适的索引结构，但必须提供完整索引、查询和解析能力。

### 7.2 查询

支持按逻辑 Product 和 Series 查询：

```rust
filter(product, series)
```

能够返回同一个 Product、Series 下的全部 Bundle，用于：

- `list --available`
- Product Bundle 查询
- 其他需要展示可选产品形态的功能

### 7.3 解析

提供：

```rust
resolve(target_name, series)
```

其中 `target_name` 是不带 `@series` 的用户安装目标名称，例如 `php`、
`php-zts-static`。

规则：

1. 根据用户输入的 `target_name + series` 查找。
2. 匹配索引中生成的 `target_name`。
3. 返回唯一 `ProductBundleEntry`。
4. 找不到时返回明确错误。
5. 出现多个匹配结果时返回歧义错误（正常情况下应在索引校验阶段被拒绝）。
6. 不允许静默回退到另一个 Bundle。
7. 不允许将 Package ID 当成安装目标。

### 7.4 唯一性校验

至少检查：

- 同一个 `product + series + tag` 不允许重复。
- 同一个生成的 `target_name + series` 不允许重复。
- 不同逻辑 Product 不能生成相同的用户安装目标。例如逻辑 Product `php` 的 tag
  `zts-static` 与逻辑 Product `php-zts-static` 的 default tag 都是
  `php-zts-static@8.5`，必须拒绝。
- `default` 只能作为保留 Tag 使用。
- 不允许存在不同 Bundle 却无法区分的安装目标。

## 8. Bundle Index 加载与校验

扫描：

```text
bundles/product/**/*.toml
```

不能只保留某个默认 Bundle。所有 Product Bundle 都必须进入索引，并在 Index 校验
阶段完成身份、文件名、Package 引用和唯一性校验。

### 8.1 Header 校验

所有 Bundle 至少检查：

- `product` 必须存在且类型正确。
- `series` 必须存在且类型正确。
- `package_name` 必须存在且类型正确。
- `tag` 必须存在且类型正确。
- Tag / Product / Series 必须符合统一标识符规范。
- 禁止旧字段 `name`、`default`、`package`；禁止时给出明确错误，而不是忽略。
- 禁止其他未知 Header 字段，避免未知顶层字符串被解析成组件默认版本线。

现有 `parse_layer()` 会把未知顶层字符串当成 `component_lines`、未知表当成 domain
段。实现时必须在 `parse_layer()` 之前：
1. 用改后的 `product_bundle_header()` 读取并校验 Header；
2. 从原始 TOML 表中移除 `series`、`package_name`、`tag`（以及原有处理中的字段）；
3. 对 `name`、`default`、`package` 给出明确的废弃字段错误；
4. 再解析剩余 Bundle 内容。

### 8.2 文件名校验

所有 Bundle 检查：

- 文件名格式是否合法。
- 文件名是否等于由 Header 拼出的 `{product}-{tag}@{series}.toml`。
- 所在目录名是否等于 `product`。
- 是否使用了旧命名格式。

不要通过切分文件名来解析 product 和 tag。

### 8.3 Package 引用校验

通过：

```rust
PackageIndex::product_by_id()
```

根据 `package_name` 精确查找 Package。验证：

- Package 必须存在。
- Package 类型必须是 Product。
- Package 的逻辑 Product 名称必须与 Bundle 的 `product` 相同。
- Package 必须声明支持该 Bundle 的 `series`。

不要使用 `PackageIndex::product(name)` 代替精确 Package ID 查询。

### 8.4 非选中 Bundle 的内容校验

需要区分两类解析：

**第一阶段：索引阶段**

所有 Bundle 都需要执行：

- TOML 格式校验。
- Header 校验与废弃字段拒绝。
- 文件名校验与目录校验。
- Package 引用校验。
- 身份唯一性校验。
- 平台无关的声明结构校验。

**第二阶段：选中阶段**

只有用户实际选中的 Bundle 才进入现有完整加载流程：

- 平台条件处理。
- Target 处理。
- 平台相关配置解析。
- Recipe 与依赖配置解析。
- 后续 Resolver 和 Plan。

不要为了建立索引，就把所有 Bundle 完整执行成当前平台上的 Effective Bundle。

不要因为 Bundle 没有被选中，就完全忽略其声明错误。

尽量复用现有解析器，合理拆分平台无关的结构校验与选中后的平台相关解析。

### 8.5 没有 default Bundle 时的校验

当前 `validate_package_defaults()` 会遍历产品所有系列并强制加载 `default = true`
Bundle。新模型允许某个 Product、Series 下没有 `default` Tag，因此必须调整：

- 不再因为“某个系列没有 default Bundle”而让无关命令失败。
- Index 阶段照常校验所有已存在的 Bundle。
- 有 default Bundle 的系列继续执行原有跨系列默认校验；没有 default 的系列跳过
  默认 Bundle 校验；实际安装选中某个非 default Bundle 时，仍执行完整校验。
- 不得因为缺少 default 就自动把其他 Tag 当作 default。

### 8.6 `BundleLayers` 加载接口

选中 Bundle 后，`BundleLayers` 必须按指定的 `ProductBundleEntry`（或其源文件路径）
加载，不能再内部按 `default = true` 扫描并选择。`load_package` 的默认选择逻辑改为
由 ProductBundleIndex 的解析结果决定。

## 9. Bundle 校验脚本（不新增 `phprt check`）

不新增 `phprt check` 子命令。仓库内提供一个独立脚本：

```text
scripts/check-bundles.py
```

调用方式：

```bash
python3 scripts/check-bundles.py
```

脚本从仓库根目录的 `bundles/product/` 和 `packages/` 读取声明，支持当前 Python
环境自带的 `tomllib`，不依赖额外 Python 包。

### 9.1 检查范围

检查全部：

```text
bundles/product/**/*.toml
```

不受当前操作系统、当前选中 Product 或当前 Bundle 影响；也不执行 Starlark Recipe，
不做平台相关解析。

运行时 `ProductBundleIndex` 仍执行同样的结构、文件和 Package 引用校验；脚本是
仓库维护和本地/CI 自检入口，不是安装路径上的唯一防线。

### 9.2 检查项目

**文件名与目录：**

- 是否符合 `{product}-{tag}@{series}.toml`。
- Product / Tag / Series 是否与 Header 完全一致。
- 所在目录名是否与 `product` 一致。
- 是否使用旧命名格式。

**Header：**

- 必要字段是否存在。
- 字段类型是否正确。
- Tag / Product / Series 是否符合统一标识符规范。
- 是否出现旧字段 `name` / `default` / `package`。
- 是否出现未知 Header 字段。

**Package：**

- 扫描 `packages/**/package.toml`，建立 `id -> kind / name / series` 索引。
- `package_name` 是否存在。
- Package 类型是否为 Product。
- Package 的逻辑 Product 是否与 Bundle 的 `product` 一致。
- Package 是否支持对应 `series`。

**唯一性：**

- `product + series + tag` 是否重复。
- 生成的安装目标 `target_name + series` 是否重复。
- 不同 Product / Tag 是否产生目标名称冲突。

### 9.3 输出与退出码

- 通过：不输出错误，退出码 0。
- 发现错误：逐条输出到 stderr，退出码 1。
- 每条错误包含：Bundle 文件路径、出错字段或校验项目、实际值、期望值，必要时给出
  修改建议。

示例：

```text
Product Bundle validation failed:

File:
  bundles/product/php/php-zts-static@8.5.toml

Error:
  Filename tag 'zts-static' does not match declared tag 'static-zts'.
```

```text
Product Bundle validation failed:

File:
  bundles/product/demo/demo-minimal@1.0.toml

Error:
  Product Package 'demo-1.0-minimal' does not exist.
```

```text
Product Bundle validation failed:

Error:
  Duplicate installation target 'php-zts-static@8.5'.

Conflicting bundles:
  bundles/product/php/php-zts-static@8.5.toml
  bundles/product/php/php-zts-static-copy@8.5.toml
```

### 9.4 不做的事情

- 不新增 `phprt check` 子命令。
- 不在脚本里构建产品、求解依赖或加载完整 Recipe。
- 不修改 `docs` 链接检查脚本 `scripts/check-docs.py` 的用途。
- 不把脚本接入 Git hook 或发布流程，除非用户后续明确要求。

## 10. 增加可用产品列表

当前：

```bash
phprt list
```

用于显示已安装状态，不能改变原有语义。

增加：

```bash
phprt list --available
```

支持：

```bash
phprt list --available --class php
phprt list --available --class php --version 8.5
```

参数含义：

- `--class`：逻辑 Product，对应 Bundle 的 `product`。
- `--version`：产品 Series，对应 Bundle 的 `series`，不是上游软件精确 Patch 版本。

组合合法性：

- `--available` 不能和位置参数 `target`、`--installed`、`--pending` 同时使用。
- `--class` / `--version` 只能和 `--available` 一起使用。
- `phprt list` 和 `phprt list <产品>@<系列>` 保持现有行为。

### 10.1 输出示例

```text
Product: php
Series: 8.5

Target                  Package
php@8.5                 php-8.5
```

实际结果必须来自 Product Bundle Index，不能硬编码产品和方案。多个 Product / Series
按稳定顺序分组输出。

### 10.2 列表语义

`list --available` 展示的是仓库声明的可选方案。

不应未经平台和 Recipe 校验就宣称所有方案在当前机器上一定可以安装。

### 10.3 保持现有行为

必须保持：

- `phprt list`：列出已安装状态。
- `phprt list php@8.5`：继续保持现有产品信息查询行为。
- `phprt list --installed`：保留当前语义。
- `phprt list --pending`：保留当前语义。

注意 `run()` 当前在加载资源前就拦截 `Cmd::List { target: None, .. }`；实现时需要
在这个提前返回分支之前处理 `--available`，避免重新落入只列已安装状态的分支。

## 11. Install 使用统一 Product Bundle Index

这是本次改造的核心闭环。

当前安装流程大致为：

```text
split_target
    ↓
Package Resources / PackageIndex
    ↓
BundleLayers::load_package
    ↓
选择 default = true 的 Bundle
```

调整为：

```text
split_target（requested_target + requested_version）
    ↓
加载 PackageIndex
    ↓
加载 ProductBundleIndex
    ↓
按目标名称和 series/显式补丁规则确定唯一 ProductBundleEntry
    ↓
得到 logical_product + package_name + tag
    ↓
按 package_name 精确确定 Product Package
    ↓
加载选中的 BundleLayers
    ↓
进入现有 Recipe / Resolver / Plan 流程
```

`list --available` 和 `install` 必须共用 ProductBundleIndex。

不能分别实现两套 Bundle 扫描和匹配逻辑。

安装时仍然使用现有的 Bundle 完整加载和构建流程。不要另起一套构建路径。

## 12. 分离用户安装目标与逻辑 Product

当前 `main.rs` 中有多处将 `product_name` 同时用于用户目标、逻辑 Product 和路径
生成。需要检查并明确分离：

```text
requested_target
    用户输入的安装目标名称（不带 @系列）
    例如 php、php-zts-static、php-frankenphp

logical_product
    Bundle 的 product 字段
    例如 php

series
    用户请求的产品系列
    例如 8.5

bundle_tag
    Bundle 的 tag
    例如 default、zts-static、frankenphp

product_package_name
    Bundle 的 package_name
    例如 php-8.5
```

各对象的使用规则：

| 使用位置 | 应使用的身份 |
|---|---|
| Recipe 归属与 Product 匹配 | logical_product |
| Component Package 的 Product 归属 | logical_product |
| Product Bundle 解析 | requested_target + series |
| Product Package 选择 | product_package_name |
| 用户可见安装目标 | requested_target + series |
| State、Lock 实例身份 | requested_target + series |
| 安装树、marker、备份路径 | requested_target + patch_version |
| 构建目录、日志、构建锁 | requested_target + series |
| Bundle 配置 | 选中的 Bundle |

特别注意：

`php-zts-static@8.5` 不是一个新的逻辑 Product。它仍然属于逻辑 Product `php`，只是
选择了不同的 Bundle 和 Product Package。

不要因为用户安装目标发生变化，就改变 Recipe、Component 和 Domain 的归属关系。

当前 `ProjectState.product` 被 `state.rs` 的 `reg.product()` 校验、`lock.rs` 的 pin
构造和 `print_states()` 显示使用。实现时应优先保持 `product` 表示逻辑 Product，
另外记录 `requested_target`、`tag`、`package_name`，并让 `ProjectState::check()`
同时校验目标身份，避免机械替换所有 `product_name`。

## 13. State、Lock 和安装路径隔离

当前 State 文件、Product Lock、构建根目录、日志、安装路径和备份主要按：

```text
product + series / patch version
```

生成。同一个逻辑 Product、同一个 Series 存在多个 Bundle 时会发生冲突。

本次路径规则如下（默认 `requested_target = product` 时全部保持现有路径不变）：

| 对象 | 路径 / 规则 |
|---|---|
| 本地 State | `.phprt/<requested_target>-<series>/state.json` |
| 本地安装树 | `.phprt/<requested_target>-<patch_version>` |
| 本地备份 | `<requested_target>-<patch_version>-backup-<stamp>` |
| 产品构建根 | `.phprt/build/build-<requested_target>@<series>` |
| 产品/组件日志 | 文件名或目录中包含 `requested_target`，默认目标保持现有命名 |
| Product 锁 | `.phprt/build/.locks/product-<requested_target>@<series>.lock` |
| 依赖 opt | 继续按依赖 package + build_id 共享，不按产品目标拆分 |

例如：

```bash
phprt install php@8.5
phprt install demo-minimal@1.0
```

分别拥有独立的 State、Product 锁、构建根、日志、安装树和备份，互不覆盖。

### 13.1 必须一起改的路径使用者

只改 State 和安装树不够，以下位置都要使用目标身份：

- `layout::state_file`、`layout::tree_path`、`layout::product_lock_path`
- `layout::product_build_root_name` / `product_build_root` / `build_dir_of`
- `build.rs` 的 `step_log`，避免同逻辑产品同补丁版本的日志互相覆盖
- `marker::write` / `marker::site` / `marker::marker_path` / `marker::backup_tree`
- `render`、`main.rs` 中所有 `tree_path` / `state_path` / `marker` / `lock` 调用
- `state.rs` 的 `ProjectState::check` 和校验逻辑
- `lock.rs` 从 state 生成 pin 时对 `state.product` 的读取
- `buildenv.rs` 中 `buildimages use` 等命令的 state 路径和目标解析
- `print_states()` / `list --installed` 的展示身份
- `scheme` / `scheme --lock` 输出的 `scheme_cmd` 必须带 `requested_target@series`，
  否则变体实例重放会装成逻辑 Product 的 default 目标

`product_lock_path` 改为目标身份后，必须同步隔离构建根；否则不同目标拿着不同锁
并发写同一个 `.phprt/build/build-<逻辑产品>@<series>`。

### 13.2 State 与 marker 持久化

State 和 marker 需要能够记录和恢复：

- `requested_target`（用户安装目标，例如 `php-zts-static`）
- `logical_product`（例如 `php`）
- `series`
- `bundle_tag`
- `product_package_name`
- 实际安装的 `patch_version`（现有 `installed_version`）

具体要求：

- 本地 state 路径由 `requested_target + series` 决定。
- `state.product` 保持逻辑 Product 语义，新增 `target` / `tag` / `package_name`
  字段；具体字段名按现有代码风格确定，不重复保存可由目标解析得到的信息。
- `.phprt-installed` marker 或 state 必须至少能恢复目标身份和 Bundle 身份；安装
  完成标记写入时不能丢失这些信息。
- `list --installed` 显示 `requested_target@series`，能够区分同逻辑 Product 下的
  多个实例。
- Lock 文件只负责互斥，不保存方案内容；方案身份从 State / marker 恢复。

### 13.3 Schema 兼容

优先兼容现有默认安装目标的数据路径和状态格式：

- 现有 `php@8.5` 仍对应 `tag = "default"`，State 路径和安装树路径不变。
- 旧 State 没有 `target` / `tag` / `package_name` 时，按兼容规则读取：
  - `target` 默认为原逻辑 Product（即原目标名）；
  - `tag` 默认为 `"default"`；
  - `package_name` 从当前 Product Bundle Index 中按 `product + series + tag=default`
    恢复并校验；找不到或类型不匹配时报明确错误，不静默切换到其他 Bundle。
- 涉及 State 或 marker Schema 变化时，根据当前 Schema 演进方式处理；不要无理由
  重置版本，不要破坏已有安装状态。
- 无法直接兼容时，明确报错并说明需要的迁移/重装操作。

### 13.4 全局模式

`--global --prefix` 下安装树固定在 prefix，State 固定在
`prefix/.phprt-state.json`，无法在同一 prefix 内按目标拆分目录。

规则：

- 同一个 prefix 只对应一个 `requested_target@series` 安装实例。
- 用不同目标安装到已有 prefix 时必须报错，提示使用新的 `--prefix` 或先移除旧实例。
- 全局 State 和 marker 同样记录目标与 Bundle 身份，`print_states()` 显示目标身份。
- 全局模式不做本地 `.phprt/build` 的路径拆分；仍受上述目标身份校验约束。

## 14. 已安装实例的 Bundle 身份恢复

这是生命周期中非常重要的约束。新安装与已安装实例管理必须区分。

### 14.1 新安装

新安装时：

```text
requested_target + series
    ↓
ProductBundleIndex.resolve()
    ↓
得到唯一 ProductBundleEntry
    ↓
记录 target / logical_product / series / tag / package_name
```

### 14.2 已安装实例

已经安装的实例执行生命周期操作时，应优先从该实例的 State / marker 恢复原始 Bundle
身份，并校验当前 Index 中仍存在同一身份的 Bundle。

身份匹配至少要求：

- `logical_product` 相同。
- `series` 相同。
- `bundle_tag` 相同。
- `product_package_name` 相同。

例如：

1. 用户安装了一个非默认 Bundle，State 记录其 `target`、`tag`、`package_name`。
2. 后续仓库 Bundle 声明发生变化：
   - 原 Bundle 文件被删除；
   - 原 tag 在 Index 中指向了不同的 Package；
   - 原 Bundle 的 `package_name` 不存在；
3. 用户执行 `update` / `reinstall` / `add` / `remove` / `scheme`。

处理规则：

- 如果原 Bundle 不存在或身份无法恢复，必须给出明确错误。
- 不允许静默切换到另一个 Bundle 或 default 目标。
- 如果 Index 中同 tag 的 `package_name` 已改变，视为身份不一致报错，不自动采用新
  Package。
- 同一 Bundle 身份的普通内容变更（组件默认值、依赖默认线、版本更新）按现有 Bundle
  加载和 update 规则处理；Bundle 身份迁移不属于普通 Update。

## 15. Platform Bundle 保持独立

Product Bundle 和 Platform Bundle 是两个不同层次的配置：

- Product Bundle 决定产品形态。
- Platform Bundle 决定平台构建配置。

Product Bundle 使用 `product + tag + series` 生成安装目标。

Platform Bundle 保持现有 `bundles/platform/default.toml`、`name` / `default` 字段和
现有选择加载机制，本次：

- 不引入 `--platform-bundle` 参数；
- 不新增 Platform Bundle 的 Tag 机制；
- 不改变 Platform Bundle 的选择逻辑；
- 不让 Platform Bundle 参与 Product Bundle 的安装目标身份生成。

## 16. 保持现有产品生命周期

本次不是只让 install 能够选择 Bundle。选中的 Bundle 身份必须贯穿现有生命周期：

```text
install
add
remove
update
reset
reinstall
plan
graph
scheme / scheme --lock
audit
list / list --installed / list --available
buildimages use
lock（运行时文件锁）
```

要求：

- install：根据安装目标解析 Product Bundle，写入目标与 Bundle 身份。
- add/remove：修改对应安装实例的组件与依赖，支持变体目标，不影响其他实例。
- update：在当前实例原有 Bundle 身份下更新版本及依赖，不切换 Bundle。
- reset：只作用于当前安装目标，保留原 Bundle 身份。
- reinstall：从 State / marker 恢复并继续使用原有 Bundle 身份。
- plan/graph/scheme/audit：接受变体目标并按同一目标身份加载 State/方案。
- scheme / scheme --lock：导出的命令保留 `requested_target@series`。
- buildimages use：接受变体目标，更新对应实例的构建环境 State。
- list --installed：能够区分同一逻辑 Product 下的多个安装实例。
- list --available：从 Product Bundle Index 列出可用形态。
- `--lock`：从当前目标实例的 State 读取精确版本，不与其他目标混用。

不要在 Update 时因为仓库声明变化而自动切换 Bundle。

不要在所有内部逻辑中机械地将 `product_name` 替换成 `requested_target`。
Recipe、Component、Package 归属仍然使用逻辑 Product。

## 17. 测试

围绕文件命名、Bundle Index、目标生成、解析、脚本和安装实例隔离补充测试。

### 17.1 Bundle Header 与文件名

- 正确识别 `product` / `series` / `package_name` / `tag`。
- 缺少必要字段时失败。
- Tag 为空、含非法字符、首尾或连续连字符时失败。
- 文件名不符合规范时失败。
- 文件名 Product / Tag / Series 与 Header 不一致时失败。
- 文件所在目录与 `product` 不一致时失败。
- 旧的 `name` / `default` / `package` 字段在运行时加载直接失败，不落入组件线或
  domain 段。
- Platform Bundle 的 `name` / `default` 继续正常加载。

### 17.2 安装目标生成与显式补丁

- `php + default + 8.5` 生成 `php@8.5`。
- 非 default Tag 生成 `{product}-{tag}@{series}`。
- `php@8.5.12` 与 `php-zts-static@8.5.12` 正确解析到对应 Series 和 Patch。
- 生成结果与文件名规则一致。
- 不允许不同 Bundle 生成相同安装目标。

### 17.3 Bundle Index

- 能够收集同一个 Product、Series 下的多个 Bundle。
- 能够保留所有 Tag。
- 能够按 Product、Series 查询所有方案。
- 能够根据生成的目标名称解析 Bundle。
- 找不到目标、多个匹配结果时均给出明确错误。
- Package ID 不存在、类型错误、Product 不匹配、Series 不匹配时失败。
- Tag 重复、安装目标冲突时失败。
- 没有 default Bundle 的 Product/Series 不会导致无关命令失败。

### 17.4 校验脚本

- 仓库当前 Bundle 全部通过 `python3 scripts/check-bundles.py`。
- 分别提供包含非法文件名、Header 不一致、目录不一致、旧字段、未知字段、Package
  不存在 / 类型错误 / Product 不一致 / Series 不支持、Tag 重复、目标冲突的临时资源
  目录夹具，确认脚本退出码为 1 并输出定位信息。
- 脚本不执行 Starlark Recipe，不依赖当前操作系统。

### 17.5 CLI

- `phprt list` 原有行为不变。
- `phprt list --available` 能列出全部 Product Bundle。
- `--class` / `--version` 过滤正确。
- `--available` 与 target / `--installed` / `--pending` 以及过滤参数与 `--available`
  的非法组合报错。
- 非默认 Tag 对应的安装目标能够正确安装。
- `default` Tag 对应的安装目标保持原有使用习惯。
- 变体的显式补丁目标能够正确安装。
- 不存在的目标返回明确错误，不静默选择其他 Bundle。

### 17.6 安装实例隔离

以同一个逻辑 Product、Series 下的多个 Bundle 为测试对象（复用
`tests/package_model.rs` 的 demo Package 夹具或新增夹具），验证：

- State 路径不冲突。
- Product Lock 路径不冲突。
- 构建根目录不冲突，日志不互相覆盖。
- 安装目录、marker、备份不冲突。
- 安装实例能够分别查询，`list --installed` 区分目标。
- Add/Remove 不会误操作其他实例。
- Update 不切换 Bundle。
- Reinstall 能恢复原 Bundle。
- Reset 不会影响其他实例和 Bundle 身份。
- `scheme` / `scheme --lock` 输出保留目标名并重放正确实例。
- 已安装实例能够从 State / marker 恢复 Bundle 身份。
- 原 Bundle 被删除或 tag 指向不同 Package 时明确报错，不切换 Bundle。
- 全局模式同 prefix 装不同目标时报错。
- 默认目标 `php@8.5` 的 State、构建根、安装树路径与改造前一致。

测试尽量复用现有测试设施，不要为了测试新增不必要的抽象层。

## 18. 本次不做的事情

本次不做：

- 不新增 `phprt check` 子命令；只用 `scripts/check-bundles.py` 做仓库检查。
- 不新增或修改 Platform Bundle 选择机制，不实现 `--platform-bundle`。
- 不引入任意参数组合生成 Bundle 的能力。
- 不引入 Spack 式 Variant Concretizer。
- 不让 Package 决定用户可选择的产品方案数量。
- 不保留 Product Bundle 的 `package`、`name`、`default` 字段。
- 不引入另一套用户别名机制。
- 不新增 `--product-bundle` 作为另一套选择机制。
- 不改变 Component Package 的归属语义。
- 不重写现有 Recipe、Resolver、Plan 架构。
- 不实现不同 Bundle 之间的迁移。
- 不借本次机会重构无关的 State、Lock 或安装流程。

## 19. 实施顺序

按照以下顺序渐进实施，每阶段完成对应测试。

### 第一阶段：声明规范与现有数据更新

1. 检查当前 Bundle Header、文件布局和所有引用。
2. 将 `package` 修改为 `package_name`，`name` 修改为 `tag`。
3. 删除 Product Bundle 的 `default` 布尔字段。
4. 更新 `product_bundle_header()` 和 `parse_layer()`：解析新字段、拒绝旧字段和未知
   Header 字段。
5. 按 `{product}-{tag}@{series}.toml` 重命名全部现有 Product Bundle。
6. 更新所有测试 fixture 和文档中的 Bundle 路径/Header。

### 第二阶段：Product Bundle Index

1. 建立 Product Bundle Index。
2. 收集全部 Product Bundle。
3. 实现文件名、目录、Header、废弃字段校验。
4. 实现 Package 引用校验和唯一性校验。
5. 实现安装目标生成和 `filter()` / `resolve()`。
6. 调整 `validate_package_defaults()`，允许没有 default Bundle 的系列。
7. 调整 `BundleLayers` 接收选中的 Index 条目/路径。
8. 补充索引单元测试。

### 第三阶段：Bundle 检查脚本

1. 新增 `scripts/check-bundles.py`。
2. 实现 TOML Header / 文件名 / 目录 / Package / 唯一性检查。
3. 补充脚本夹具测试和错误输出。
4. 用脚本检查当前仓库全部 Bundle。

### 第四阶段：list --available

1. 增加 `--available`、`--class`、`--version`。
2. 处理与现有 list 参数组合的合法性。
3. 使用 ProductBundleIndex 提供数据。
4. 保持现有 `phprt list` 行为不变。

### 第五阶段：Install 接入与目标解析

1. 修改 install 目标解析，支持显式补丁和变体目标的 Series 解析。
2. 通过 `ProductBundleIndex.resolve()` 选择 Bundle。
3. 使用 `package_name` 精确选择 Product Package。
4. 进入现有 BundleLayers 完整加载流程。
5. 保持现有 Recipe、Resolver、Plan 流程。

### 第六阶段：安装身份与路径隔离

1. 分离 requested_target、logical_product、series、tag、package_name。
2. 修改 layout：State、安装树、备份、构建根、日志、Product Lock 路径。
3. 修改 marker、render 和所有路径调用点。
4. 修改 State / marker 持久化字段和 `ProjectState::check()`。
5. 兼容旧 State 默认目标，明确无默认 Bundle 时的恢复行为和错误。
6. 处理全局模式同 prefix 冲突。
7. 修改 buildenv / buildimages use 的目标身份。

### 第七阶段：生命周期

1. 检查 add/remove。
2. 检查 update。
3. 检查 reset/reinstall。
4. 检查 plan/graph/scheme/audit。
5. 检查 scheme / scheme --lock 的目标名导出。
6. 检查 list / list --installed / list --available。
7. 确保已安装实例恢复原 Bundle 身份，不静默切换。

### 第八阶段：回归测试与文档

1. 完成 Index、校验脚本、CLI、生命周期隔离测试。
2. 验证现有默认 Product 安装流程没有回归。
3. 按 §20 同步文档。
4. 用 `python3 scripts/check-docs.py check` 和 `git diff --check` 检查。

实施过程中以当前代码为依据。如果现有实现与本 Plan 不一致，先判断实际差异，再做
必要调整。不要为了机械符合 Plan 而重写已经合理的代码。

## 20. 落地后同步的文档

- `docs/README.md`：更新方案索引；落地后将本文移入 `docs/history/completed/`。
- `docs/design/CONTRACT.md`：Product Bundle Header、文件命名、`package_name` /
  `tag` / 废弃字段、Index 校验规则。
- `docs/design/PRODUCT.md`：Product Bundle / Platform Bundle 边界、安装目标、
  路径身份。
- `docs/design/DESIGN.md`、`docs/design/RECIPES.md`、`docs/design/README.md`：
  `bundles/product/` 文件地图与 Bundle 布局。
- `docs/design/ADD-RECIPE.md`、`docs/design/FEATURES.md`、
  `docs/design/PACKAGE-MIGRATION.md` 中涉及旧 Bundle 文件名或
  `default = true` 的示例。
- `docs/manual/USER.md`：`list --available`、目标解析、State/Lock/路径身份、
  `scheme`、生命周期说明。
- `docs/manual/RECIPES.md`、`docs/manual/PHP.md`、`docs/manual/NGINX.md`、
  `docs/manual/GREATSQL.md`、`docs/manual/OCI.md`：所有旧 Bundle 路径和 Header 示例。
- 如仓库有其他文档或脚本引用 `bundles/product/<产品>/<系列>.toml`，一并更新。

## 21. 最终设计原则

本次改造最终形成以下关系：

```text
Product Bundle TOML
        │
        ├── product
        ├── series
        ├── package_name
        └── tag
                │
                ▼
       强制文件命名规范
                │
                ▼
       Product Bundle Index
                │
          ┌─────┴─────┐
          │           │
          ▼           ▼
    list --available  install
          │           │
          │           ▼
          │      Bundle.resolve
          │           │
          │           ▼
          │     BundleLayers
          │           │
          │           ▼
          │    Recipe / Resolver
          │           │
          │           ▼
          │          Plan
          │           │
          └───────────┤
                      ▼
                独立安装实例
                      │
            State / marker / Lock
                      │
                      ▼
               生命周期持续管理
```

核心身份规则：

```text
logical_product = product

product_package = package_name

installation_target =
    tag == "default"
        ? product
        : product + "-" + tag

instance_identity =
    installation_target + "@" + series

tree_identity =
    installation_target + "-" + patch_version

bundle_filename =
    product + "-" + tag + "@" + series + ".toml"
```

维护检查脚本：

```text
python3 scripts/check-bundles.py
```

最终形成一个明确闭环：

**Product Bundle 声明产品形态 → 文件命名强制规范 → 校验脚本检查 → Index 收集与验证 → list 展示 → install 选择 → 独立安装实例 → 后续生命周期持续管理。**

Product 决定逻辑归属，Package Name 决定具体构建实现，Tag 决定产品形态及安装目标。
三者职责独立，不引入额外的默认选择机制，也不引入自由组合变体解析器。
