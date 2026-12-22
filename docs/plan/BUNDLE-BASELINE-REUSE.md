# Bundle 基线复用

状态：方案，未实现。本文只处理 Product Bundle 之间的基线复用；落地后按第 10 节同步现行文档和检查脚本。

## 1. 当前问题与代码依据

当前 PHP 的多个 Product Bundle 变体整文件复制了基础 Bundle 的配置：

- `bundles/product/php/php@7.4.toml` ～ `php@8.6.toml` 是各系列默认 Bundle；
- `bundles/product/php/php-full-ext@7.4.toml` ～ `php-full-ext@8.6.toml` 复制了各自系列的
  `[components]`、`[deps]`、`[component_options]`、`[default_components]`，再追加全扩展形态的差异；
- `bundles/product/php/php-zts-embed@8.6.toml` 再复制一份 `php@8.6` 的配置。

重复已经产生了实际漂移：

```text
php@8.4.toml:
  [component_options.openssl."8.4"]
  features = ["argon2"]

php-full-ext@8.5.toml / php-full-ext@8.6.toml:
  [component_options.openssl."..."]
  features = ["argon2"]

php-full-ext@8.4.toml:
  没有 openssl 的 component_options 块
```

`php-full-ext@8.4` 因此缺少默认开启 OpenSSL `argon2` 的配置。这不是抽象命名问题，而是复制维护已经产生的结果差异。

实际差异（迁移前核对）：

| 变体 | 相对基础 Bundle 的真实差异 |
|---|---|
| `php-full-ext@7.4` | 增加 16 个依赖默认线、40 个默认组件；`[sapi]` 默认改为 `cli,fpm,embed` 并设置入口；线程模型改 `zts`；无组件 Options 差异 |
| `php-full-ext@8.0` | 增加 5 个依赖默认线、43 个默认组件；同上 SAPI/入口/线程模型差异；无组件 Options 差异 |
| `php-full-ext@8.1`～`8.5` | 增加 5 个依赖默认线、对应系列的额外默认组件；`gd` 在基础默认值上增加 `avif`；SAPI 默认 `cli,fpm,embed` + 入口；线程模型 `zts` |
| `php-full-ext@8.6` | 增加 14 个依赖默认线、33 个默认组件；`gd` 在基础默认值上增加 `avif,tiff,heif,imagequant,uhdr`；SAPI 增加入口（默认 SAPI 与基础相同）；线程模型 `zts` |
| `php-zts-embed@8.6` | 仅 `[sapi] default` 改为 `cli,embed`、增加入口 `myphp-zts-{series}`，线程模型改 `zts`；其余与 `php@8.6` 相同 |

所有 full-ext 变体的 `[components]`、`[dep_options]` 与所在系列基础 Bundle 相同；`[deps]`
和 `[default_components]` 都是基础集合的超集；产品 `features` 也与基础相同。迁移不应改变
这些已确认的语义，唯一预期变化是修复 `php-full-ext@8.4` 缺失的 `openssl` 默认 Options。

相关代码：

- `src/bundle.rs`
  - `ProductBundleHeader` / `product_bundle_header`：解析 `[product]` Header 与产品 features；
  - `ProductBundleIndex::load`：只扫描 Header，校验 identity、Package 引用、tag/target 唯一性；
  - `BundleLayers::load_package_selected`：解析选中的 Product Bundle 文件；
  - `ParsedLayer` / `parse_layer`：按层解析 Product Bundle 字段；
  - `ProductBundle`：单文件解析结果；
  - `Merged::apply_layer`：合并 Global / Product / Series 层；
  - `merge_targets` / `merge_domain`：层内平台表和 domain 字段合并；
  - `validate_bundle_entry` / `validate_package_defaults` / `validate_all_bundle_options`：
    Bundle 内容、默认方案与离选 Options 校验；
  - `parse_features`：`[product].features` 当前是普通字符串数组；
  - `parse_bundle_features`：`[component_options]` / `[dep_options]` 的 features 已是
    `FeatureExpr`，支持 `...` / `-名字` / `[]`；
  - `apply_component_options` / `apply_dep_options` / `apply_features`（`src/options.rs`）：
    现有 Options 跨层合并语义。
- `scripts/check-bundles.py`：仓库级 Bundle 元数据检查，当前只检查 Header、文件名、目录、
  Package 引用、tag/target 唯一性和 `[default_components]` 规则，不认识基线字段。
- `bundles/product/php/*.toml`：本次迁移对象。
- `src/main.rs`、`src/audit.rs`：调用 `ProductBundleIndex` 和 Bundle 加载/校验的主要入口。

## 2. 本次目标与非目标

### 目标

- 允许一个 Product Bundle 变体声明一个同 `product + series` 的基础 Bundle；
- 变体只声明与基线的差异；加载时把基线 + 变体合并成一份完整的 `ProductBundle`；
- 现有 Resolver、State、CLI 只看到合并后的完整 Bundle，不感知基线关系；
- 迁移 PHP 基础 Bundle 的 full-ext / zts-embed 变体，修复 `php-full-ext@8.4`
  缺失 `openssl argon2` 的漂移；
- 测试覆盖基线关系、合并规则、作用域和跨系列隔离。

### 非目标

- 不支持跨产品、跨系列基线；
- 不支持一个变体引用多个基线；
- 不支持基线链、多层继承、循环或动态表达式；
- 不扩展到 Package / Recipe / Options 通用继承系统；
- 不处理 PHP 多系列 Recipe 资源共享（如 `ext/*.star`、`_profile.star`、`entry.sh` 的复用）；
- 暂不引入 map / set 的删除操作符，也不支持清除继承的 `mode` / `variant` 标量；
  当前真实变体不需要这些能力；如果以后需要，单独设计并说明最小语法；
- 不改变现有 Platform Bundle、Package、Source、Recipe、State 和 Resolver 语义。

## 3. 基线声明方式和边界

基线写在 Product Bundle 的 `[product]` 表中，使用现有 Tag 作为引用，不新增路径或引用体系：

```toml
[product]
product = "php"
series = "8.4"
package_name = "php-8.4"
tag = "full-ext"
extends = "default"
```

规则：

- `extends` 是可选字符串，值必须是合法 Bundle Tag；位于 `[product]`，不允许写在顶层；
- `extends` 的值在**同一 `product + series`** 下查找唯一 Bundle Tag：
  - `default` 对应 `php@8.4.toml`；
  - `full-ext` 对应 `php-full-ext@8.4.toml`；
  - 直接通过 `ProductBundleIndex` 按 `(product, series, tag)` 解析，不猜测文件名；
- 基线必须存在，且自身不能声明 `extends`（即基线必须是完整、可独立使用的 Bundle）；
- 拒绝自引用、循环引用、多层引用、跨产品、跨系列、缺失基线和非法 Tag；
- `product` / `series` / `package_name` / `tag` 始终由当前 Bundle 自己声明，不从基线继承；
  基线的 `product` 与 `series` 必须与当前 Bundle 一致；基线内容最终按当前 Bundle 的 Package
  做校验（如果两者 `package_name` 不同，合并结果必须仍满足当前 Package 的约束）；
- 只允许 Product Bundle 使用 `extends`；Platform Bundle 出现该字段直接报错；
- 基线仍须独立通过现有校验，即使当前命令只选择了变体，也不能靠变体掩盖基线本身的错误。

## 4. 合并规则

基线合并发生在 `BundleLayers::load_package_selected` 解析完基线和变体之后：
把基线的声明视为先写、变体的声明视为后写，合并成一份完整的 `ProductBundle`，再交给现有
`BundleLayers::effective`、`validate_bundled_scopes` 和 Resolver。合并结果不再携带基线关系。

### 4.1 `[product]`

- `product`、`series`、`package_name`、`tag`、`extends`：不继承，当前 Bundle 必须声明自己的
  身份；
- `[product].features`：**写则整体替换，不写则继承基线**。
  - 当前字段类型允许空数组：子 Bundle 写 `features = []` 可以明确撤销基线的全部产品
    features；
  - 子 Bundle 写具体列表时，该列表是最终集合，不自动追加基线；
  - 不引入 `...` / `-名字` 到 `[product].features`；现有产品 feature 的 CLI / State 表达式
    机制不变；
  - 解析层需要区分“字段缺失”和“显式空数组”，不能把两者都当成空 Vec。

### 4.2 `[components]` 与 `[deps]`

- 按名字合并 map：
  - 基线中没有、子 Bundle 中有的条目加入；
  - 同名条目由子 Bundle 覆盖版本线；
  - 基线条目被子 Bundle 覆盖时，如果子条目没有 `pin`，清除基线的 `pin`；子条目有 `pin`
    则使用子条目的 `pin`；
- 其他基线条目保留；
- `[deps]` 的 `包@线` Provider 写法和 `[components]` 的 `{ version, pin }` 语法不变。

### 4.3 `[dep_sources]`

- 按槽名合并：基线条目保留，子 Bundle 同名槽覆盖来源；子 Bundle 新槽加入；
- 当前不支持从基线删除槽来源。

### 4.4 `[component_options]`

块身份是 `(component, scope)`。按现有 `apply_component_options` 的字段级语义合并**基线块在前、
子块在后**，不是整块替换：

- `mode`：子块写了就覆盖基线；没写继承基线；
- `features`：使用现有 `FeatureExpr` 合并语义：
  - `["...", "avif"]` 在基线有效集合上追加；
  - `["...", "-name"]` 从基线移除指定 feature；
  - `[]` 清空继承集合；
  - 不带 `...` 的列表整体替换基线集合；
- `deps`（向依赖转发 feature）：按依赖槽覆盖；某槽写 `[]` 清除基线该槽的转发；
  未写的槽继承基线；
- 只对同一 `(component, scope)` 合并；不同 `scope` 的块独立保留，不跨作用域串线；
- 合并后仍经过现有作用域校验：bundled 组件作用域必须是当前系列，外部组件作用域必须是
  支持当前系列的有效组件线。

### 4.5 `[dep_options]`

块身份按现有规则规范化为 `(slot, package, line)`（同名包可简写为 `"<line>"`）。按现有
`apply_dep_options` 字段级合并基线块在前、子块在后：

- `variant`：子块写了覆盖基线；没写继承基线；
- `features`：与 `component_options.features` 相同的 `FeatureExpr` 语义（`...` 追加、
  `-名字` 移除、`[]` 清空、不带 `...` 替换）；
- 不同 Provider / 包线的块互不匹配；作用域仍按最终 `(slot, package, package_line)` 匹配，
  基线不改变这一规则。

### 4.6 `[default_components]`

- 合并为集合并集：先继承基线集合，再加入子 Bundle 声明的组件；
- 子 Bundle 不写该表时继承基线；写该表时只写新增组件即可；
- `[default_components]` 仍必须位于**每个声明它的文件**的最后一个表，条目仍只能是 `{}`；
- 本次不支持从继承集合中删除默认组件；真实变体没有这种需求。

### 4.7 Domain 表（`[sapi]` / `[thread_safety]` / `[modules]` 等）

- 按段名和段内键合并：基线已有键继承，子 Bundle 同名键覆盖；
- 因此子 Bundle 可以只写 `[sapi] entry = "..."` 而继承基线的 `default`，也可以写
  `default = [...]` 覆盖基线；
- 未知段、非法段字段仍由现有 domain 校验在合并结果上检查。

### 4.8 `[target...]`

- 基线和子 Bundle 的 `[target.<表达式>...]` 都按现有规则解析并保留；
- 同一平台表达式下的字段合并：子 Bundle 覆盖基线同字段的标量/映射，映射内按 key 覆盖
  （`deps` / `dep_pins` 同样在覆盖版本线且无新 pin 时清除旧 pin），`default_components`
  取并集，`component_options` / `dep_options` 按块字段语义合并，domain 默认值按 key 覆盖；
- 合并后仍遵循现有规则：同一文件内多个同时命中的平台表在标量上冲突报错；`[target...]`
  始终按现有规则覆盖同层基础字段；
- 当前 PHP Bundle 没有 `[target...]`，这部分作为模型完整性规则保留测试。

### 4.9 明确不支持的操作

以下能力本次不引入，避免增加删除操作符或复杂继承规则：

- 删除继承的 `[components]` / `[deps]` / `[dep_sources]` 键；
- 删除继承的默认组件；
- 清除继承的 `component_options.mode` 或 `dep_options.variant` 回落到 Recipe 自动值；
- 清理整个继承的 Options 块（只能覆盖其字段或用现有 `features = []` / `deps = {槽 = []}`
  清除集合内容）。

## 5. 加载、校验与兼容性

### 5.1 索引阶段

`ProductBundleIndex::load` 除现有检查外，还需要：

- 解析 `[product].extends`（可选，必须为字符串且是合法 Tag）；
- 建立 `(product, series, tag) -> entry` 映射后校验基线：
  - 基线必须存在且 `product` / `series` 相同；
  - 基线不能有 `extends`（拒绝多层继承）；
  - 拒绝自引用和循环；错误信息指明基线字段、当前文件和基线文件；
- `ProductBundleEntry` 记录或能查到基线路径/条目，供加载器复用，避免在加载阶段重新猜路径；
- 基线关系检查不执行 Starlark、不依赖平台 `[target...]` 选中结果。

### 5.2 加载阶段

`BundleLayers::load_package_selected`（以及其调用链）需要拿到 `ProductBundleIndex` 或已解析的
基线信息：

- 先按现有流程解析基线文件（验证基线 Header 与索引一致、解析字段、校验 scopes）；
- 再解析变体文件；
- 按第 4 节规则合并为一份 `ProductBundle`，沿用当前 `source_file` 为当前变体文件；
  继承的 `ScopedComponentBlock` / `ScopedDepBlock` 保留各自定义文件作为 `OptionOrigin`，
  便于错误信息定位到基线还是变体；
- 合并结果继续走现有 `validate_bundled_scopes`、`validate_bundle_entry`、
  `validate_all_bundle_options` 和 `BundleLayers::effective`；
- Resolver、State、`scheme` 等下游不需要知道 `extends`。

### 5.3 `scripts/check-bundles.py`

- Product Bundle 的 `[product]` 允许字段增加 `extends`；
- 校验 `extends` 类型、合法 Tag、同 `product + series`、基线存在、无多层/循环/自引用；
- 顶层 `extends` 报错并提示写入 `[product]`；
- 现有文件名、目录、Package 引用、tag/target 唯一性、`[default_components]` 最后表/空表规则
  保持；
- 对没有 `extends` 的现有 Bundle 输出和检查结果不变。

### 5.4 Schema / 兼容性结论

当前 Bundle TOML 没有独立的 `schema` 版本字段（与 `package.toml` 的 `schema = 1` 不同），
因此本次不新增或提升 Bundle schema 版本；`[product].extends` 是可选字段：

- 现有不含 `extends` 的 Bundle 行为完全不变；
- Platform Bundle、Package、Source、Recipe、State schema 均不变化；
- 只有 Product Bundle 的 Header 解析、索引校验、加载和检查脚本需要支持新字段。

## 6. PHP Bundle 迁移范围

迁移文件：

- `bundles/product/php/php-full-ext@7.4.toml` ～ `php-full-ext@8.6.toml`；
- `bundles/product/php/php-zts-embed@8.6.toml`；
- 基础文件 `bundles/product/php/php@7.4.toml` ～ `php@8.6.toml` 原则上不修改。

迁移规则：

1. 每个变体在 `[product]` 写 `extends = "default"`；
2. 保留变体自己的 `product` / `series` / `package_name` / `tag` 和变体说明注释；
3. 删除与基线重复的 `[components]`、`[dep_options]`、产品 `features`；
4. `[deps]` 只保留相对基线的增量条目（保留原有注释和 `pin`）；不再复制基线条目；
5. `[default_components]` 只保留相对基线新增的组件；对于与基线相同的
   `php-zts-embed@8.6`，不写该表；
6. `[component_options]`：
   - 与基线相同的块删除（包括 `openssl` / `zip` / `sqlite3` / `pdo_sqlite` / `ffi` 等）；
   - `gd` 在有差异的系列保留块，并使用现有 `FeatureExpr` 增量写法：
     - `8.1`～`8.5`：`features = ["...", "avif"]`；
     - `8.6`：`features = ["...", "avif", "tiff", "heif", "imagequant", "uhdr"]`；
   - `7.4` / `8.0` 的 `gd` 与基线相同，整块删除；
7. `[sapi]` / `[thread_safety]` 只保留变体相对基线的覆盖：
   - full-ext 保留入口和线程模型；`default` 与基线不同时保留，`8.6` 默认 SAPI 与基线相同
     时只需保留 `entry`；
   - `zts-embed` 保留自己的 `sapi.default`、`entry` 和 `thread_safety.default`；
8. 不手工向 `php-full-ext@8.4` 补 `openssl` 块；由基线继承自动获得 `argon2`，并在测试中
   明确断言。

迁移前后要比较所有受影响的最终 Bundle 结果；唯一允许的行为变化是 `php-full-ext@8.4`
获得基线继承的 `openssl` 默认 `argon2` Option。

## 7. 代码和配置修改范围

计划修改：

- `src/bundle.rs`
  - `ProductBundleHeader` / `product_bundle_header`：增加可选 `extends` 解析和校验；
  - `ProductBundleEntry` / `ProductBundleIndex::load`：基线引用解析与全局关系校验；
  - `ParsedLayer` / `ProductBundle` / `parse_layer`：区分 `[product].features` 缺失与显式空；
  - 基线合并函数：按第 4 节实现 `ProductBundle` 合并（map、集合、Options 块、domain、
    target 表）；
  - `BundleLayers::load_package_selected` 及 `load_package`：加载基线并合并；
  - `validate_bundle_entry` / `validate_package_defaults` / `validate_all_bundle_options`：
    传索引/基线信息并按合并后 Bundle 校验；
  - 单元测试。
- `src/main.rs`：`BundleLayers::load_package_selected` / `validate_bundle_entry` 调用适配索引；
- `src/audit.rs`：若涉及直接调用，传入索引；`validate_all_bundle_options` 内部同步；
- `scripts/check-bundles.py`：基线字段与关系检查；
- `bundles/product/php/php-full-ext@*.toml`、`bundles/product/php/php-zts-embed@8.6.toml`；
- 测试：`src/bundle.rs` 单元测试、`tests/check_bundles.rs`、新增或扩展
  `tests/bundle_baseline.rs` / `tests/php_full_ext_bundles.rs` / `tests/bundle_options.rs`。

不改：

- `src/recipe.rs`、`src/bind.rs`、`src/plan.rs`、`src/state.rs`、`src/options.rs` 的语义实现；
  只允许因加载函数签名或测试辅助而做必要的调用适配；
- 不引入 Package / Recipe 继承，不改 State schema。

## 8. 测试与验收

### 8.1 单元测试（`src/bundle.rs` / 新测试文件）

基线关系：

- 合法 `extends = "default"` 解析并通过；
- 缺失基线、跨 `product`、跨 `series`、自引用、多层基线、循环引用均报错；
- Platform Bundle 写 `extends` 报错；顶层 `extends` 报错并提示写入 `[product]`；
- 非法 Tag、非字符串值报错；
- 无 `extends` 的现有 Bundle 解析结果不变。

合并规则：

- `[components]` / `[deps]` 同名覆盖、新增、覆盖时无 pin 清除旧 pin；
- `[dep_sources]` 同名覆盖；
- `[component_options]`：继承未覆盖块；`mode` 覆盖；`features` 的 `...` 追加、`-` 移除、
  `[]` 清空、不带 `...` 替换；`deps` 按槽覆盖/清空；不同 scope 不串线；
- `[dep_options]`：`variant` 覆盖、`features` 同规则、Provider/包线作用域不串线；
- `[default_components]` 继承并集、子文件仍要求最后表/空表；
- domain 表按段/键覆盖（如子写 `entry` 继承基线 `default`，子写 `default` 覆盖）；
- `[target...]` 的基线继承和子覆盖；
- 基线错误信息指向定义文件（Options 块优先保留 `OptionOrigin` 文件信息）。

### 8.2 PHP 配置回归 / 端到端测试

- `php@7.4`～`php@8.6` 的 Plan 行为不变；
- `php-full-ext@7.4`～`php-full-ext@8.6` 与迁移前等价，除 `php-full-ext@8.4` 必须出现
  OpenSSL `argon2`（可检查 plan 中的 `--with-openssl-argon2` / 选项结果）；
- `php-zts-embed@8.6` 与迁移前等价（SAPI / 入口 / ZTS）；
- 变体继承基线 Options 时作用域正确：例如 `gd`、`openssl` 等 bundled 组件的 Options
  只在当前系列生效，`swoole` 等外部组件线作用域不被基线/变体混合串线；
- 系列隔离：临时修改 `php@8.5` 基线内容只影响 `full-ext@8.5`，不影响 `8.4` / `8.6`；
- 临时 fixture 中“变体相对基线扩展 feature / 删除继承 feature”的输出符合预期；
- `tests/check_bundles.rs` 增加 `scripts/check-bundles.py` 的合法/非法基线夹具；
- `python3 scripts/check-bundles.py` 通过。

### 8.3 验收命令

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/check-bundles.py
```

（如实现涉及完整构建矩阵，再按 `AGENTS.md` 要求补充 `--include-ignored` 与 release 构建。）

验收标准：

- 新增 PHP Bundle 变体只需写 `extends` 和实际差异，不再复制基线配置；
- 基线变化能自动继承到变体；变体覆盖/扩展/撤销 feature 有明确且可测试的语义；
- 现有所有非基线 Bundle 行为不变；
- `php-full-ext@8.4` 的已知 OpenSSL `argon2` 漂移被修复且有回归测试；
- 跨产品、跨系列、多层基线、循环和缺失基线在索引/仓库检查阶段明确报错。

## 9. 实施步骤

1. **先写复现/回归基线**：记录 `php-full-ext@8.4` 缺少 `argon2` 的测试，并核对
   `php@*` / `php-full-ext@*` / `php-zts-embed@8.6` 当前最终结果，作为迁移前基线；
2. **实现 Header 与索引校验**：增加 `[product].extends` 字段解析、Tag/同产品同系列/缺失/
   自引用/多层/循环检查；同步更新 `scripts/check-bundles.py` 和对应检查测试；
3. **实现 `ProductBundle` 基线合并**：按第 4 节实现各表合并规则和单元测试，确保基线解析、
   作用域校验和 Options Origin 正确；
4. **接入加载链路**：让 `BundleLayers::load_package_selected` 及校验路径加载并合并基线；
   确保最终 `EffectiveBundle` / Resolver 无感知且原有签名调用全部适配；
5. **迁移 PHP 变体 Bundle**：逐个按第 6 节去重并修复 8.4 漂移；核对迁移前后最终 Plan/有效
   Bundle 结果，只允许确认的 8.4 变化；
6. **补端到端测试**：覆盖继承、覆盖、扩展、撤销、跨系列隔离和作用域串线；
7. **运行验收命令并记录验证结果**；按项目规则把验证脚本/记录落到 `tests/ci/history/`；
8. **同步现行文档**：按第 10 节更新文档，并将本 Plan 移入 `history/completed/`。

## 10. 落地后需要同步的现行文档

- `docs/design/CONTRACT.md`：Product Bundle `[product].extends` 字段、边界和合并规则；
- `docs/design/RECIPES.md` / `docs/manual/RECIPES.md`：Bundle 变体写法与维护方式（如有相关说明）；
- `docs/manual/USER.md`：若用户侧描述 Product Bundle 文件布局/变体选择，补充基线说明；
- `docs/agents/` 相关示例/规则：如涉及新增 Bundle 或变体写法；
- `AGENTS.md`：Bundle 声明规则（如字段/布局约束变化）；
- `scripts/check-bundles.py` 注释/帮助文本（如有）；
- `docs/README.md`：Plan 完成后从 `plan/` 移到 `history/completed/` 并更新索引。
