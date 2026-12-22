# Plan：Package 与 Bundle 声明模型梳理及渐进式重构

状态：方案，未实现。本轮只聚焦 Product Package 的声明局部化与上下文继承；只生成设计方向，不修改代码、Bundle 或配置。

## 1. 当前问题与代码依据

当前 Product Package 中，组件的依赖约束被拆散到以 series 为键的独立表里：

```toml
[components.curl]
recipe = "ext/curl.star"

[components.curl.deps."8.4"]
libcurl = ["8.23"]

[components.curl.deps."8.5"]
libcurl = ["8.23"]
```

问题不是简单的行数多或重复写了一次 series，而是：

- 组件本身的声明、Recipe 和依赖约束不在同一个局部；
- 同一个组件的依赖关系被分散在多张相隔很远的表里；
- Package 已经处于明确的 series 上下文，组件依赖表却又重复一次 series；
- 单 series Package 也承担了多 series 通用结构的书写成本；
- 新增组件或修改约束时需要在多张表之间来回对照。

仓库里确实同时存在两类情况：

- `packages/product/php-8.6/package.toml` 等 PHP 系列各 Package 只有一个 series：
  ```toml
  series = ["8.6"]
  ```
  每个组件依赖表仍要重复 `deps."8.6"`。
- `packages/product/nginx/package.toml` 一个 Package 覆盖三个 series：
  ```toml
  series = ["1.29", "1.30", "1.31"]
  ```
  顶层 `[deps."1.29"]`、`[deps."1.30"]`、`[deps."1.31"]` 目前分别重复相同的依赖约束。

因此“Product Package 一定有唯一 series，可以全部删掉 series 键”不成立；但“每处声明都重复 Package 的 series 上下文”也确实不合理。

对照：

- `packages/components/php/swoole/package.toml` 的 `[compat."6.2"]` 把 Recipe、兼容产品 series、平台、依赖放在同一语义块里，声明相对集中，是 Component Package 的多版本上下文，不应机械削平。
- Bundle 的 `[component_options.<组件>."<作用域>"]` / `[dep_options.<槽>."<包@线>"]` 作用域表示组件线、Provider 和包线，不是重复产品 series，属于已落地的 line-scoped Options 语义，不应在本次修改中移除。

相关代码：

- `src/package.rs`
  - `Product` 的 `deps: BTreeMap<String, BTreeMap<String, Vec<String>>>`；
  - `components.*.deps` 与顶层 `deps` 共用 `parse_component_deps`；
  - Product Package 解析、组件字段校验和大量依赖断言测试。
- `src/recipe.rs`、`src/bind.rs`：消费 `RecipeMeta` 与依赖约束，当前模型下应只替换声明形态，不改变最终求解约束。
- `src/bundle.rs`：Product Bundle 只选择组件/依赖版本线和 Options；本次不改 Bundle DSL、加载和校验。
- `docs/design/CONTRACT.md` 等现行文档：实现落地后同步声明规则。

## 2. 本次目标与非目标

### 目标

- 让 Product Package 的组件依赖声明回到组件主体附近，形成可局部阅读的整体；
- 单 series Package 不再为每个组件依赖重复写 series；
- 多 series Package 只在真正有差异的地方写差异，公共约束只声明一次；
- Package 的 series 上下文由 Package 自身提供，Rust 校验确保每个 series 得到完整、无歧义的依赖约束；
- 保持 Bundle、Resolver、State 和最终求解结果不因声明整理而变化；
- 迁移仓库现有 Product Package，并证明迁移前后依赖约束等价。

### 非目标

- 不处理 Product Bundle 变体基线复用；
- 不迁移或修改 `php-full-ext@*`、`php-zts-embed@8.6` 等测试用 Bundle 变体；
- 不修改 Bundle 的 `[components]`、`[deps]`、`[default_components]` 或 line-scoped Options DSL；
- 不修改 Component Package 的 `[compat]` 多版本上下文；
- 不引入 Package / Recipe / Options 通用继承系统；
- 不引入类似 Spack 的单文件可执行 `package.py`；
- 不为减少 TOML 而拆分更多文件或改变 Package 目录布局；
- 不改变 State schema、Resolver 求解逻辑和 CLI 行为。

## 3. 核心设计原则

### 3.1 声明局部性

一个组件在阅读时应首先表现为一个完整的声明局部：

- 组件名；
- Recipe；
- 依赖的槽及允许版本线；
- 该组件针对特定 series 的差异（只在需要时出现）。

组件依赖应该贴着组件声明，而不是在文件后半部的多个 `[...deps."<series>"]` 表中分散出现。

### 3.2 上下文由 Package 提供

Package 已经声明 `series`，组件依赖的默认 series 上下文来自 Package：

- 单 series Package：组件依赖自然只属于这个 series，不需要再写 series；
- 多 series Package：公共依赖适用于该 Package 的全部已声明 series；特定 series 只写覆盖项。

文件/目录继续承担 Package 身份和组织作用，但不因为多文件本身而要求更多声明；TOML 内部应利用 Package 已有上下文，减少分散。

### 3.3 公共声明 + 显式差异

多 series Package 的目标语义是：

1. 组件可以声明一组公共依赖约束；
2. 组件可以针对某个已声明的 series 声明覆盖；
3. 对具体 series 求值时，以公共约束为基础，应用该 series 的覆盖；
4. 覆盖按依赖槽进行，明确替换该槽的版本线列表，不做隐式并集；
5. 只存在于特定 series 的槽不能污染其他 series；
6. 覆盖中引用未在 Package `series` 中声明的系列必须报错。

这样：

- 单 series 是“没有额外覆盖”的自然特例；
- 多 series 的重复约束只需写一次；
- 差异紧邻对应组件表达，而不是复制整个组件依赖块；
- 每个 series 最终仍解析为与当前模型相同的完整约束集合。

### 3.4 候选表达示意

以下只是方向示意，最终字段名和 TOML 拼写在实施前确认，不先写成定稿。

单 series Package：

```toml
[components.curl]
recipe = "ext/curl.star"
deps = { libcurl = ["8.23"] }
```

多 series Package 的公共约束与差异：

```toml
# 公共依赖，适用于本 Package 的全部 series
[components.curl]
recipe = "ext/curl.star"
deps = { libcurl = ["8.23"] }

# 仅 1.30 的差异（键名示意，实施前确定）
[components.curl.series."1.30"]
deps = { libcurl = ["8.24"] }
```

Product Package 顶层 `deps` 也按同样的“公共 + 按 series 覆盖”原则表达，以消除 `nginx` 这类 Package 中多个 series 重复同一约束的分散问题。

约束语义需要明确：

- 每个 series 的最终依赖约束是确定的，解析结果不再依赖表在文件中的排列位置；
- 未写公共约束、仅写部分 series 约束时，缺失 series 的组件约束如何处理必须显式定义并校验，不能静默缺省；
- 不允许同一层出现含义不明、重复或冲突的声明；
- 不能为了兼容两种写法而让同一槽位存在无法判断优先级的合并规则。

## 4. Bundle 与 Component Package 的处理

### Bundle

维持现状：

- `[product]` 继续声明 Bundle 身份和产品 series；
- `[components]`、`[deps]` 继续表达选择和默认线；
- `[component_options.<组件>."<作用域>"]`、`[dep_options.<槽>."<包@线>"]` 继续使用 line-scoped Options；
- 测试用 Bundle 变体不改动。

本次不把 Package 的上下文简化推导到 Bundle Options。

### Component Package

维持现状：

- `[compat.<组件线>]` 是组件自身的多版本上下文；
- 其 `series` 表达兼容的 Product series 范围；
- `[compat.<组件线>.deps]` 已经与该组件线声明集中在同一语义块中；
- 不把 Product Package 的简化方式机械套用到 Component Package。

## 5. 涉及代码与配置范围

### 代码

- `src/package.rs`
  - Product Package 数据结构与解析：调整组件依赖和顶层依赖的声明模型；
  - `parse_component_deps` 及字段白名单、series/覆盖校验；
  - 解析结果继续向 Resolver 提供按 `series` 查询的完整约束视图，避免下游感知声明层细节；
  - 相关单元测试。
- `src/recipe.rs`、`src/bind.rs`
  - 原则上不修改语义；仅因内部查询接口变化做必要适配；
- `src/bundle.rs`
  - 原则上不修改；确认 Bundle 加载、Options 作用域和校验不受影响。

### 配置

- 迁移 `packages/product/` 下实际使用了按 series 分散依赖声明的 Product Package；
- 重点验证对象：
  - `php-7.4` ～ `php-8.6`：单 series 组件依赖；
  - `nginx`：多 series 公共依赖与覆盖（当前有多份重复约束）；
  - 其余 Product Package 若没有相关依赖表，不强行改动；
- 不修改 `packages/components/` 的 `compat` 结构；
- 不修改 `bundles/` 下任何 Bundle 文件。

### 文档

实现落地后同步：

- `docs/design/CONTRACT.md`：Product Package 依赖写法、公共与覆盖语义；
- `docs/manual/RECIPES.md` / `docs/agents/` 中涉及 Product Package 写法的说明；
- `docs/README.md`：Plan 完成后移入 `history/completed/`。

## 6. 测试与验收

### 解析与校验

- 单 series Product Package 的组件依赖无需写 series，解析结果映射到该唯一 series；
- 多 series Product Package 的公共依赖对全部声明 series 生效；
- 特定 series 覆盖只影响该 series，槽级覆盖替换该槽版本线列表；
- 覆盖中未知 series 报错；
- 公共约束与覆盖的冲突、重复声明或非法写法给出明确错误；
- 没有公共约束且缺少某 series 约束时的行为符合确定的校验规则；
- 顶层 Product Package 依赖与组件依赖共用一致语义；
- 原写法（如需要短期兼容）与新写法不能产生歧义；最终仓库配置只保留一种规范写法。

### 行为等价

- 迁移前后，所有 Product Package 解析出的按 series 依赖约束与原结果一致；
- `php@7.4` ～ `php@8.6`、`php-full-ext@*`、`php-zts-embed@8.6` 的现有加载与求解行为不变；
- `nginx` 等多 series Package 在每个 series 下的依赖约束和 plan 结果不变；
- Bundle line-scoped Options 的相同 scope 匹配和跨线隔离测试保持通过；
- Component Package Swoole `compat` 多版本测试保持通过。

### 验收命令

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/check-bundles.py
```

验收标准：

- 组件声明与依赖约束在文件阅读上形成局部整体；
- 单 series Package 不再重复写 series 作用域；
- 多 series Package 的公共约束只写一次，差异显式且可控；
- Product Package 声明变化不改变最终 Resolver 结果，不触碰 Bundle 和测试变体；
- 新增 Product Package 或组件时，不需要在多个分散表中重复维护同一上下文。

## 7. 实施步骤

1. **确认语义与语法**：确定公共/覆盖的字段写法、覆盖粒度、缺失 series 的处理以及是否短期兼容旧写法；
2. **记录迁移基线**：用测试锁定当前所有 Product Package 按 series 解析出的依赖约束和代表性 plan 结果；
3. **调整解析模型**：在 `src/package.rs` 实现新声明解析、校验和内部按 series 查询的完整约束视图；
4. **补充解析测试**：覆盖单 series、多 series、公共约束、差异覆盖、非法覆盖和冲突；
5. **迁移 Product Package**：按实际差异迁移 PHP、nginx 等产品 Package，保持约束等价；
6. **验证下游不变**：运行现有 Bundle、Options 作用域、Swoole compat 和 plan 回归测试；
7. **同步文档**：更新现行设计/使用文档，运行验收命令，完成后把本 Plan 移入 `docs/history/completed/`。
