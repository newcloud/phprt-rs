# 产品 Feature 开关

状态：已完成（2026-12-12，8287984）。M1 选择层、M2 Feature 能力与 GreatSQL
rocksdb、M2.5 三层 `...` 表达式、M3 router、M4 文档同步均已落地。仅作历史；
现行行为见 [manual/USER.md](../../manual/USER.md)、
[manual/GREATSQL.md](../../manual/GREATSQL.md)、
[design/FEATURES.md](../../design/FEATURES.md)、
[design/CONTRACT.md](../../design/CONTRACT.md)。
M5（NDB、CMake 选项盘点）仍未实现，不在本方案范围内。

## 1. 目标

把产品 feature 从“bundle 里的默认值”升级成用户可选的编译开关。一次命令可以选择
任意多个开关，所有开关进同一次产品 configure、一次 make / install，产物落在同一个
安装树：

```bash
phprt install greatsql@8.4 --feature rocksdb,router
```

要同时满足：

- 用户不需要像包管理器那样逐个安装 router 这类可选产物；
- 默认行为不变：不写 `--feature`、不写 `...` 时仍按 bundle 默认值构建；
- 三层 feature 用同一套集合表达式：`...` 引用本层 base，显式表达“追加”还是
  “替换”（见 4.5）；
- 选择进 state、scheme 和方案指纹，导出的命令能重放；
- feature 可以声明关闭参数、产物、安装后验证和可用条件；
- 机制在 core，产品 recipe 只写数据；新增开关不改 Rust，也不给产品加专用 CLI。

落地顺序是先用 nginx 已有的 `xcrypt` 验证选择层（M1，已完成），再补 feature 能力
并用 GreatSQL `rocksdb` 验证（M2），然后把三层 feature 统一成 `...` 表达式
（M2.5），最后用 `router` 验证 artifacts / verify（M3）。`ndb` 只在方案里保留设计
和成本，暂不排期；`systemd` / `numa` / `PAM` 同样后续按同一张表加。

## 2. 非目标

- 不把 Router / NDB 做成独立产品。它们和 GreatSQL 用同一份源码、同一次 CMake
  configure，用户要的是“一个产品、一组开关”。
- 不改 feature 的入口和属性名（`--feature`、`--component x=feature:[...]`、
  `--dep x=feature:[...]`）；但 M2.5 会统一列表的求值规则：依赖 feature 从
  “隐式追加默认值”改成“写 `...` 才追加”，产品和组件也按同一套规则解释。
- 本次不实现 `ndb`；第 10.5 节保留它的开关、产物和成本，等核心机制落地后再决定。
- 本次不实现 `systemd` / `numa` / `PAM` 的开关，只把它们作为后续用同一机制声明的
  示例。
- 不做 CMake 选项盘点（`OPTION(WITH_*)` 与 recipe 声明的对账），见第 11 节 M5。
- 不改任何 bundle 的默认 `features` 值；不写 `--feature` 时默认构建行为保持不变。
  M2.5 改的是显式列表的求值规则，不是 bundle 默认值。

## 3. 现状与缺口

| 机制 | 现在 | 缺口 |
| --- | --- | --- |
| 产品 `features` | 只支持 `needs` / `configure` / `configure_options`；默认集合只来自 bundle | 没有 CLI、不进 state |
| 产品 `features.disable` | 结构里有字段，但产品 feature 校验直接报错 | 未选中时无法显式 OFF，Router 这种上游默认 ON 的选项没法表达 |
| 产品 `features.requires` | 结构里有字段，但产品 feature 校验直接报错 | 不能声明产品系列 / 平台 / 宿主命令条件 |
| 产品 feature 产物 | 没有 `artifacts` | RocksDB 插件、Router 二进制不会被记进产物 / 签名 / rpath |
| 产品 feature 验证 | 没有 `verify` | 装完只能靠人工检查 |
| 产品 domain 段 | 能表达开关，但每个产品要 `src/domain/<产品>.rs` 和专用 CLI | 新开关要改 Rust；GreatSQL 没有 domain 模块 |
| `bundled_disable` | 只认 `--disable-*` / `--without-*` | CMake 产品的 `-D...=OFF` 用不了 |
| `list` / `plan` | 不展示产品 feature | 用户不知道有哪些开关、默认值、当前值 |
| 三层 feature 合并 | 产品和依赖隐式追加默认值，组件替换 preset/state | 同一句 `feature:[...]` 三种直觉；没有显式选择“追加”还是“替换” |
| `[dep_features]` 减法 | 只累加正向 feature | 产品 / 系列无法在 bundle 里关掉全局默认 |
| 组件 feature `disable` | 组件校验拒绝 | 上游默认 ON 的组件选项无法通过 feature 关掉 |

相关代码位置：

- `src/recipe.rs`：`Feature`（约 165 行）、产品 feature 校验（约 1611 行）、
  `apply_product_features`（约 3643 行）。
- `src/state.rs`：`ProjectState`（约 121 行）、`state_version`（约 14 行）、
  `reset_to_defaults`（约 383 行）、`validate`（约 401 行）。
- `src/main.rs`：`ComponentArgs`（约 399 行）、两次 `load_targets`（约 1133 /
  1289 行）、`reg_features`（约 3412 行）。
- `src/render.rs`：`product_configure_flags`（约 1077 行）、
  `component_configure`（约 1132 行）。
- `src/build.rs`：产品产物收集（约 658 行）、安装后验证（约 3365 行）。
- `src/marker.rs`：`render_scheme`（约 343 行）、`scheme_digest`（约 512 行）。
- `src/bundle.rs`：bundle `features` 校验（约 1461 行）、`[dep_features]` 解析
  （约 612 行）。
- `src/spec.rs` / `src/lock.rs`：`FeatureList` / `DepSpec` 的通用解析。
- `src/bind.rs`：`resolve_dep_feature_defaults`（约 280 行）。

## 4. 模型

### 4.1 声明

产品 recipe 的 `features` 扩展为：

```python
features = {
    "rocksdb": feature(
        configure = ["-DWITH_ROCKSDB=ON"],
        disable   = ["-DWITH_ROCKSDB=OFF"],
        artifacts = ["lib/plugin/ha_rocksdb.so"],
        desc      = "RocksDB 存储引擎",
    ),
    "router": feature(
        configure = ["-DWITH_ROUTER=ON"],
        disable   = ["-DWITH_ROUTER=OFF"],
        artifacts = ["bin/mysqlrouter"],
        verify    = ["{tree}/bin/mysqlrouter --version"],
    ),
}
```

`Feature` 新增或放开：

| 字段 | 产品 feature | 说明 |
| --- | --- | --- |
| `needs` | 已有 | 只在选中时并入产品依赖闭包，仍然只对 managed 的槽生成节点 |
| `configure` | 已有 | 选中时追加到产品 configure |
| `configure_options` | 已有 | 选中时按选项名合并值 |
| `disable` | 放开 | 未选中且可用时追加；允许为空（上游默认就是 OFF 的 feature 可以不写） |
| `requires` | 放开 | 支持 `product` / `platform` / `commands` / `dep`，语义与组件 feature 相同 |
| `artifacts` | 新增 | 选中时并入产品产物，参与签名和 rpath |
| `verify` | 新增 | 选中时在安装后执行；每个元素是一条完整命令，支持 `{tree}` |
| `desc` | 新增 | 展示在 `list`；不参与构建 |

约束：

- 同一个选项不能同时出现在产品基础 `configure` 和某个 feature 的
  `configure` / `disable` 里。选项名按 `-D名字` 前缀比较（`-DWITH_X=ON` 和
  `-DWITH_X=OFF` 同名）。撞了直接报错，避免两条同名参数。
- `disable` 里的选项和 `configure` 里的选项可以是同一个名字，因为它们不会同时生效。
- `artifacts` 是安装树相对路径，只支持 `{name}` 占位符，不展开 `{tree}` / `{dep:...}`。
- `verify` 每个元素是一条完整命令（程序和参数写在同一串里，交给 shell 执行），
  `{tree}` 由构建器替换成安装树绝对路径。需要验多个二进制时写多个元素。

### 4.2 选中 / 未选中 / 不可用

| 状态 | 行为 |
| --- | --- |
| 选中 | 追加 `configure` / `configure_options`；`needs` 进依赖闭包；`artifacts` 并入产品产物；安装后执行 `verify` |
| 未选中、可用 | 追加 `disable`；不引入 needs / artifacts / verify |
| 未选中、不可用 | 不追加 `disable`，也不引入任何东西；默认值来源只提示一次 |
| 显式选中、不可用 | 直接报错，列出原因；不进入构建 |

是否“可用”由 `requires` 决定：产品系列、原生平台、宿主命令、依赖线。检查发生在
应用 feature 之前，所以不可用的默认 feature 不会把参数带进 configure。

### 4.3 默认值与优先级

- 产品 recipe 只声明 feature，不写默认值；默认集合仍然只写在 bundle 的
  `features = ["名字", ...]`。
- 有效集合只用一套算法，见 4.5 / 第 6 节：
  `enabled = eval(compose(state, cli), bundle.features)`。不要在两处各算一次。

- CLI / state 显式选择优先级高于 bundle 默认值；`-名字` 可以关掉 bundle 默认值。
- 不可用的默认 feature：提示一次并跳过；不可用的显式正选项：报错。
- 关闭项（`-名字`）不检查可用性，只用来抵消默认值和历史选择。

### 4.4 与另外两层 feature 的分工

| 层 | 用途 | CLI |
| --- | --- | --- |
| 产品 feature | 整个产品的布尔编译开关（RocksDB、Router、NDB、systemd） | `--feature` |
| 组件 feature | 单个组件的编译开关（openssl 的 argon2） | `--component x=feature:[...]` |
| 依赖 feature | 依赖库的编译开关（libcurl 的 ssl） | `--dep x=feature:[...]` |

三层共用 `Feature` 类型和下面 4.5 的集合表达式，但作用域不同。产品 feature 不再
只是 bundle 的内部默认值，而是和另外两层一样可以被用户选择。

domain 段不取消：PHP 的 sapi 带 `user:www-data` 这类参数、有互斥和安装动作，仍然
适合 domain；布尔型产品开关走 feature，不要再用 `bundled_disable` 或专用 CLI。

### 4.5 统一 Feature 表达式（`...`）

三层 feature 的列表统一成同一套集合表达式：

```text
FeatureList := Item ("," Item)*
Item        := "..." | NAME | "-" NAME
```

- `...` 是保留 token，表示“本层不写这个表达式时的集合”（base），不是 feature 名。
- 有 `...`：在 base 上加减；没有 `...`：结果就是列出的集合（替换）。
- `[]`：显式空集合。
- 同一个列表里同时写 `x` 和 `-x` 直接报错；跨层/多个 `--feature` 时以后写的为准。
  未知名字报错；`..` / `....` 报错。
- 导出顺序固定：`...` 在最前，正项按名字排序，负项按名字排序。

| 写法 | 结果 |
| --- | --- |
| `feature:[a,b]` | `{a,b}` |
| `feature:[]` | `{}` |
| `feature:[...]` | base |
| `feature:[...,a,-b]` | base + a − b |
| `--feature='...,-xcrypt'` | base − xcrypt |

层次：

```text
bundle / preset 默认
      │
      ▼
state 表达式   (`...` = bundle / preset 默认)
      │
      ▼
CLI 表达式     (`...` = state 求值后的结果)
```

- `...` 只引用下一层，不递归、不跨对象。
- CLI 多个 `--feature` 按顺序合成，后一个的 `...` 指向前一个的结果。
- 同一套解析用于 `--feature`、`component feature:[...]`、
  `component dep:name[...]`、`--dep feature:[...]`。

这里的 `...` 不是 `@base` / `$default`：

- `@` 在 `--dep 包@线` 里已经有版本含义，容易读成“base 版本”；
- `$` 会被 shell 展开，必须强制引号；
- `...` 不是合法标识符，不会和 feature 名冲突，shell 里是字面量。

shell 引号：`--feature` 的裸列表可以不加引号；组件 / 依赖的 `[...]` 是 glob，
必须加引号。文档和 scheme 输出统一加引号。

## 5. CLI

M2.5 已实现，以下是现行集合表达式语义；M1 的隐式追加只保留在 v8 state 的迁移里。

```bash
# 查看有哪些开关、默认值、当前值
phprt list greatsql@8.4

# 只看计划：默认关闭的项会带 disable 参数
phprt plan greatsql@8.4
phprt plan greatsql@8.4 --feature rocksdb

# 一次安装两个（精确集合，不含 bundle 默认）
phprt install greatsql@8.4 --feature rocksdb,router

# 在默认集合上追加 router
phprt install greatsql@8.4 --feature '...,router'

# 在默认集合上关掉 router
phprt install greatsql@8.4 --feature='...,-router'

# 显式空集合
phprt install greatsql@8.4 --feature '[]'

# 清空显式选择，回到 bundle 默认
phprt install greatsql@8.4 --feature=

# 复现
phprt scheme greatsql@8.4
```

规则：

- `--feature` 接受逗号分隔，也可重复；空项报错。
- 列表按 4.5 求值：有 `...` 在 base 上加减，没有 `...` 就是精确集合；`...` 指
  本层 base（CLI 指 state 生效后的结果，state 指 bundle 默认）。
- 多个 `--feature` 按顺序合成，后一个的 `...` 指向前一个的结果。
- `--feature=`（整个值就是空）清空 `ProjectState.features`，有效集合回到 bundle
  默认；不清组件和依赖。`--feature '[]'` 才是显式空集合。
- `--reset` 也清空 `ProjectState.features`。
- 只出现在 `plan` / `install` / `update`；`add` / `remove` / `scheme` 使用 state 里
  已保存的选择。`add` / `remove` 不会改动产品 feature。
- 名字必须在产品 recipe 的 `features` 里；`...` 不参与名字校验；错误信息列出可用
  名字。
- 组件 / 依赖的 `feature:[...]` 和 `dep:name[...]` 共用同一套规则；组件没有 `...`
  时保持“替换 preset/state”的语义。
- `list` 显示每个 feature 的默认状态、当前状态、`desc` 和不可用原因；`plan` 的文本
  和 JSON 都带上本次启用的 feature 和它们贡献的 configure / artifacts。

## 6. State

三层 state 字段都保存表达式，不保存求值结果：

```rust
/// 产品 feature 的显式表达式；`...` 表示引用 bundle 默认值。
#[serde(default, skip_serializing_if = "Vec::is_empty")]
pub features: Vec<String>,
```

- `ProjectState.features`、`ComponentState.features`、`DepState.features` 用同一套
  语法，形状和语义一致；排序去重后保存。
- `state_version` 从 7 升到 8 是 M1；M2.5 再升到 9。
- v7 → v8（已实现）：旧 state 没有产品 `features`，读成空，其余字段不变。
- v8 → v9（M2.5）：M1 的产品 / 依赖 `features` 是“隐式追加”，迁移时给非空列表前
  补 `...`，保持旧行为；组件 state 本来就是替换语义，不补 `...`。
- `reset_to_defaults` 清空产品 `features`。
- `validate` 对每项去掉 `-`、跳过 `...`，检查名字存在；正项检查可用性，负项只检查
  名字。
- 保存时机与 `deps` 一致：构建成功、`sync_selection` / `set_deps` 之后写回；
  `plan` / `graph` / `scheme` 不写。
- state 只保存显式意向，不把 bundle 默认值烘焙进去。bundle 默认值仍在加载时求值，
  这样 bundle 改了默认值，下一次构建会跟着变；`--reset` 或 `--feature=` 回到默认。

合并算法（M2.5）：

```text
state = compose(state, cli)   // CLI 为空时不变
enabled = eval(state, bundle.features)
```

`FeatureExpr { extend, on, off }` 的归一化规则：

| state \ CLI | `[a]`（替换） | `[...,b]`（追加） |
| --- | --- | --- |
| 无 | `[a]` | `[...,b]` |
| `[...,-x]`（追加） | `[a]` | `[...,-x,b]` |
| `[a]`（替换） | `[a]` | `[a,b]` |

- CLI 没有 `...`：直接替换 state。
- CLI 有 `...`、state 有 `...`：两个 delta 合并，`on` / `off` 以后写的为准。
- CLI 有 `...`、state 是替换：把 CLI 求值到 state 的具体集合上，存替换结果。
- 同一名字同时 `x` / `-x` 在解析时报错，合成不会产生冲突项。

`scheme` 导出 state 里的表达式（含 `...`），不导出 bundle 默认值；这和 dep 默认
feature 只写在 bundle、不写进 scheme 的做法一致。

## 7. 构建应用

应用点从 `Registry::from_targets` 之前移到之后：`apply_product_features` 直接拿
`reg`，用 `feature_available(reg, product, name)` 判定，不再把产品系列 / 平台 /
命令 / 依赖线作为一包事实传参。`needs` 在 registry 建好后补进产品节点，依赖闭包
在之后才求解，顺序不变。

`apply_product_features` 改为：

1. 入参 `enabled` 是 4.5 / 第 6 节求值后的集合；不再在 `enabled.is_empty()` 时
   提前返回，因为未选中项也要应用 `disable`。
2. 先计算可用性；不可用的显式项已经报错，不可用的默认项跳过。
3. 对每个声明 feature：
   - 选中：追加 `configure`、合并 `configure_options`、并入 `needs`、
     追加 `artifacts`、记录 `verify`；
   - 未选中且可用：追加 `disable`；
   - 不可用：什么都不加。
4. 继续校验 feature 和产品基础 `configure` / `configure_options` 的同名选项冲突。

`artifacts` 直接并进 `Target.artifacts`。产品构建本来就会把 `Target.artifacts`
用于签名、rpath 和安装树记录；RocksDB 的 `.so`、Router 的二进制会自然进入这些
路径。`verify` 需要新增一个产品级列表（例如 `Target.feature_verify`），在
`build.rs` 的安装后验证阶段逐条执行，和 domain 条目的 `verify` 并列。

一次构建：

- 所有选中 feature 的 `configure` 进同一条 CMake `-D` 列表；
- 产品源码只 configure / make / install 一次；
- 依赖库按现有缓存复用；
- 改 feature 集合会改产品签名，触发产品重编，依赖不重编。

## 8. 可用性

`requires` 复用 `feature_available` 的判定：

- `product`：当前产品系列，如 `["8.4"]`。
- `platform`：原生平台表达式，如 `cfg(target_os = "linux")`。
- `commands`：宿主 PATH 里必须有的命令。
- `dep`：依赖线必须落在给定范围内；key 必须在 `needs` 里。

M2 把应用点移到 `Registry::from_targets` 之后，直接复用 `feature_available`：
产品系列、平台、宿主命令、依赖线都能从 `reg` 和 `bindings` 读到，不再单独传一套
事实。`requires.dep` 的 key 必须在 feature 的 `needs` 里，和组件 feature 一致。

`systemd` 这种需要 pkg-config 模块的条件，`commands` 只能检查 `pkg-config` 是否存在，
不能检查 `systemd.pc`。本次不新增 `requires.pkg_config`；先在 recipe 的 `configure`
前用命令检查或由构建失败提示，后续再补通用字段。

## 9. 方案与指纹

- `scheme`：导出 state 里的表达式，`...` 保留；规范顺序 `...,a,-x`。产品写
  `--feature='...,-x'`，组件写 `feature:[...,a]`，依赖写
  `--dep 'x=feature:[...,a]'`。整条值走 `shell_quote`，含 `,` / `[` 时自动加引号。
- `scheme_digest`：把三层的 feature 表达式计入用户输入，和 sections /
  thread_safety / configure 一样；只改表达式（包括 `...` 的有无）也要改变指纹。
- `install` 的“方案与本次一致”判断使用同一份方案文本；feature 变化时提示需要重编。
- `plan` / `graph` 展示选中 feature 及其贡献；`scheme` 不读 CLI，只读 state。

## 10. 迁移

### 10.1 GreatSQL

GreatSQL 有两个上游默认 ON、当前靠基础 `configure` 里的 `-D...=OFF` 强制关闭的开关：

| feature | 上游默认 | configure | disable | artifacts |
| --- | --- | --- | --- | --- |
| `rocksdb` | ON | `-DWITH_ROCKSDB=ON` | `-DWITH_ROCKSDB=OFF` | `lib/plugin/ha_rocksdb.so` |
| `router` | ON | `-DWITH_ROUTER=ON` | `-DWITH_ROUTER=OFF` | `bin/mysqlrouter`，其余待盘点 |

两个 feature 按阶段分别迁移，不能一次把两条基础 OFF 都删掉：

- M2 只删 `-DWITH_ROCKSDB=OFF`，由 `rocksdb` 的 `disable` 生成；
  `-DWITH_ROUTER=OFF` 继续留在基础 `configure`。
- M3 删 `-DWITH_ROUTER=OFF`，由 `router` 的 `disable` 生成。

如果在 M3 之前就删掉 `-DWITH_ROUTER=OFF`，而 router feature 还没声明，Router 会按
上游默认 ON 被悄悄编出来，改变默认行为。`-DWITH_NDB=OFF` 继续固定，见 10.5。

默认 bundle `features` 为空，所以每个阶段的默认构建参数和迁移前等价，只是参数顺序
和签名会变，第一次升级会触发一次产品重编。

其余固定关闭的选项（认证、NUMA、systemd、PAM、UUID UDF 等）本次不动；后续按同一张
表加 feature，或者继续固定。

### 10.2 nginx

`xcrypt` 已经是产品 feature（`recipes/products/nginx/1.31.star:39`），bundle 默认
开启（`recipes/bundles/nginx/defaults.toml:6`）。M2.5 完成后：

```bash
phprt install nginx@1.31 --feature='...,-xcrypt'   # 默认 − xcrypt
phprt install nginx@1.31 --feature=xcrypt          # 只有 xcrypt
```

M1 / M2 阶段仍可写 `--feature=-xcrypt`（隐式追加语义）；M2.5 迁移后 state 里的
`-xcrypt` 会变成 `...,-xcrypt`，构建结果不变。它同时验证“默认开启 + CLI 关闭”的
路径，不需要改 recipe。

### 10.3 语义补齐（M2.5）

- bundle 默认值的减法：`[dep_features]` 在产品 / 系列层允许 `-名字`，用来关掉
  全局默认；同一名字以后写的层为准。产品 / 系列层的槽名必须能在 `[deps]` 或组件
  的 `dep_configure` 里找到，写错直接报错（现在静默跳过）。
- `needs` 预先绑定：产品 feature 的 `needs` 必须在 bundle `[deps]` 里绑定，即使
  feature 默认关闭；文档写清“可选依赖线也要常驻 `[deps]`”。
- 组件 `feature:[-名字]`：M2.5 起有 `...` 时可以表达“在 preset 上减”，没有 `...`
  时仍是替换；不再用“没有 feature -名字”这种误导信息。

### 10.4 后续开关

- `systemd`：`configure = ["-DWITH_SYSTEMD=ON"]`，
  `disable = ["-DWITH_SYSTEMD=OFF"]`，`artifacts` 指向安装树里的 unit 文件；
  需要 systemd 开发包，默认关闭。
- `numa` / `PAM` / 认证类：同样按布尔开关声明，`requires.commands` / `dep` 表达
  条件。能和依赖槽绑定的，走 `needs` + `requires.dep`。

### 10.5 NDB（候选，暂不实现）

NDB 的开关、产物和成本先写在方案里，不进入本次阶段；核心机制落地后再决定是否开发。

| 项 | 值 |
| --- | --- |
| `configure` | `-DWITH_NDB=ON`、`-DWITH_NDB_JAVA=OFF` |
| `disable` | `-DWITH_NDB=OFF` |
| `artifacts` | `bin/ndb_mgmd`、`bin/ndbd`、`lib/plugin/ha_ndbcluster.so`，其余待盘点 |

成本与风险：

- `WITH_NDB=ON` 默认会带 `WITH_NDB_JAVA=ON`，必须显式关掉，否则会拉 JDK；
- 构建量和安装树体积都大，可能需要单独的 CI 任务；
- NDB 在 GCC 15 / CMake 4 下能否编过还没有验证；
- 产物多，`runtime.rpath` 和 artifacts 清单需要在真正开发时盘点。

## 11. 分阶段

### M1：选择层 + nginx xcrypt（已实现）

只做“选择和记录”，不新增 feature 能力；用 nginx 已有的 `xcrypt` 验证。

实现落点：`ComponentArgs.feature`、`parse_cli_features` / `effective_product_features`
（`src/main.rs`）、`ProjectState.features` 与 v7→v8 迁移（`src/state.rs`）、
`Target.selected_features`（`src/recipe.rs`）、`scheme` / `scheme_digest` /
`list` / `plan` 展示（`src/marker.rs`、`src/render.rs`）。

- `--feature`、`ProjectState.features`、state v8、scheme、digest、list / plan。
- 产品 feature 仍只支持现有的 `needs` / `configure` / `configure_options`；
  `disable` / `requires` / `artifacts` / `verify` 留到 M2。
- 合并规则：bundle 默认 + state 正负项 + CLI；负项可以关掉 bundle 默认值。
- 验收：
  - 默认 `plan nginx@1.31`：`xcrypt` 生效，`libxcrypt` 在依赖闭包，
    `--with-ld-opt` 含 `-L{dep:libxcrypt}/lib`；
  - `plan nginx@1.31 --feature=-xcrypt`：`libxcrypt` 不在闭包，
    `--with-ld-opt` 没有 libxcrypt 的 `-L`；
  - 两种方式各做一次完整 install；默认构建的 `sbin/nginx` 没有 `libcrypt.so`
    的 NEEDED，关闭构建命中宿主的 `libcrypt.so`；
  - `scheme nginx@1.31`：默认不输出 `--feature`；关闭后输出
    `--feature=-xcrypt`；再 `--feature xcrypt` 抵消负项；`--feature=` 清空；
  - `list nginx@1.31` 显示 `xcrypt` 的默认值和当前值（`desc` 列在 M2 加）；
  - 单元 / 集成测试、clippy、fmt 全绿。

M1 验收结果（2026-12-12，本机 Fedora / GCC 15）：

- 默认 install：`readelf -d sbin/nginx` 只有 `libcrypto.so.3`，没有 `libcrypt.so`
  的 NEEDED；`libxcrypt` 在依赖闭包，`--with-ld-opt` 带它的 `-L`。
- `--feature=-xcrypt --reinstall`：`libxcrypt` 退出闭包，`--with-ld-opt` 不再带
  它的 `-L`，`readelf` 出现宿主 `libcrypt.so.2`；state 记 `["-xcrypt"]`。
- `--feature xcrypt --reinstall`：负项被抵消，state 记 `["xcrypt"]`，`scheme`
  输出 `--feature xcrypt`，NEEDED 回到静态链。
- `--feature= --reinstall`：state 不再有 `features`，`scheme` 不输出 `--feature`。
- `list nginx@1.31` 打印 `feature / default / current` 表；`plan` 文本和 JSON 都
  带本次启用的 feature。

### M2：Feature 能力 + rocksdb（已实现）

本阶段仍用 M1 的隐式追加语义；`...` 留到 M2.5。

- `Feature` 增加 `disable` / `artifacts` / `verify` / `desc`，放开 `requires`；
  组件 feature 同时放开 `disable`。
- `apply_product_features` 对未选中且可用的 feature 应用 `disable`；不再在
  effective 集合为空时提前返回。
- `artifacts` 进入签名 / rpath / 安装树记录；`verify` 在安装后执行。
- GreatSQL 只迁移 `rocksdb`：删基础 `configure` 里的 `-DWITH_ROCKSDB=OFF`，改由
  feature 的 `disable` 生成；`-DWITH_ROUTER=OFF` 继续留在基础 `configure`，
  `ndb` 仍按 10.5 不开发。
- 验收：
  - 默认 `plan` 带 `-DWITH_ROCKSDB=OFF`；
  - `--feature rocksdb` 只带 `-DWITH_ROCKSDB=ON`，没有 OFF；
  - 完整 install，`lib/plugin/ha_rocksdb.so` 存在，服务能启动并看到 ROCKSDB；
  - `scheme` 往返一致，重复 install 提示方案一致；
  - 单元 / 集成测试、clippy、fmt 全绿。

M2 验收结果（2026-12-12，本机 Fedora / GCC 15）：

- 默认 `plan greatsql@8.4`：产品 `features` 为空，configure 带
  `-DWITH_ROCKSDB=OFF`，artifacts 只有 `bin/mysqld`。
- `plan greatsql@8.4 --feature rocksdb`：产品 `features = ["rocksdb"]`，configure
  只有 `-DWITH_ROCKSDB=ON`，artifacts 增加 `lib/plugin/ha_rocksdb.so`。
- 完整 `install --feature rocksdb --reinstall` 成功；插件 53 MB，`readelf -d`
  有正常 NEEDED；`mysqld --initialize-insecure` 后启动，`SHOW ENGINES` 开始没有
  `ROCKSDB`（插件不自动加载），执行
  `INSTALL PLUGIN rocksdb SONAME 'ha_rocksdb.so'` 后出现 `ROCKSDB YES`。
- `scheme greatsql@8.4` 输出 `--feature rocksdb`，state 的 `features` 也是
  `["rocksdb"]`。
- `cargo test --workspace` 全绿；`cargo clippy --workspace --all-targets -- -D warnings`
  和 `cargo fmt --all -- --check` 通过。

### M2.5：统一 Feature 表达式（`...`）（已实现）

独立阶段，行为变更 + state v9 迁移，不和 M2 混在一个提交里。

- 解析层：`FeatureList` / `Item`（`...`、`NAME`、`-NAME`），`...` 精确匹配，
  冲突 / 未知校验，`FeatureExpr { extend, on, off }` 归一化。
- 求值与合成：`eval(expr, base)`、`compose(state, cli)`，覆盖第 6 节的组合表。
- 接入三层：产品 / 组件 / 依赖都走同一套；组件没有 `...` 时仍是替换。
- state v9：产品 / 依赖的旧 `features` 前补 `...`，组件不动；scheme 导出 `...`。
- 语义补齐：bundle `[dep_features]` 负默认 + 槽名校验、组件 `-名字`、
  依赖 `feature:[]`、scheme 显式空、统一错误信息。
- 验收：
  - `--feature='...,-xcrypt'` / `--feature=xcrypt` / `--feature '[]'` /
    `--feature=` 四种状态，依赖闭包和 configure 差异正确；
  - nginx 用新写法各做一次完整构建，NEEDED 与 M1 一致；
  - 旧 v8 state（`["-xcrypt"]`）迁移成 `["...","-xcrypt"]`，构建结果不变；
  - 组件 / 依赖例子：`gd=feature:[...,jpeg]`、`libcurl=feature:[...,brotli]`；
  - `scheme` 往返保留 `...`；
  - 单元 / 集成测试、clippy、fmt 全绿。

M2.5 实现结果（2026-12-12）：

- `spec::FeatureExpr` 提供解析、规范化、`eval`、`compose`、`merge_delta` /
  `merge_request`；`[]` 用 `["[]"]` 持久化，规范顺序 `...`、正项、负项。
- 产品：`--feature` 多个参数按顺序合成，`--feature=` 清空 state 表达式；
  `list` / `plan` / `scheme` / 指纹都使用同一份求得集合或表达式。
- 组件：`ComponentSpec.feature_expr` 保存表达式；preset 是 base，state 为空表示
  显式空；`sync_selection` 在表达式未写时落具体集合，preset 只在首次生效。
- 依赖：state / `--dep` 是集合表达式；组件 `dep:` 和产品 `deps` 是 delta，显式关闭
  优先。`--dep feature:[]` 现在能清空默认值。
- bundle `[dep_features]` 支持 `-名字`，产品 / 系列槽名和全局包名都做校验。
- state v8→v9 给产品 / 依赖的旧 feature 列表补 `...`，组件不动。
- 新增 `tests/feature_expression.rs` 覆盖依赖 delta / 替换 / 显式空和 scheme 往返；
  单元测试补 v8→v9 迁移、`...` 冲突、`merge_delta` / `merge_request`。
- nginx 完整构建两次：`--feature '...,-xcrypt'` 时没有 `dep:libxcrypt`，产物动态
  链接系统 `libcrypt.so.2`；`--feature '...,xcrypt'` 时静态链入 libcrypt.a，
  `readelf -d` 没有 libcrypt。scheme / state 都是 `["...", ...]` 表达式。
  记录见 `tests/ci/history/20261212-2030-feature-expression/`。
- `cargo test --workspace`、clippy `-D warnings`、fmt 全绿；慢测试用 `#[ignore]`
  标记，完整跑法见 AGENTS.md §5。


### M3：router（已实现）

- GreatSQL 迁移 `router`：删基础 `configure` 里的 `-DWITH_ROUTER=OFF`，补齐
  artifacts 和 verify：

  ```python
  "router": feature(
      configure = ["-DWITH_ROUTER=ON"],
      disable = ["-DWITH_ROUTER=OFF"],
      artifacts = ["bin/mysqlrouter", "bin/mysqlrouter_keyring"],
      verify = ["{tree}/bin/mysqlrouter --version"],
      desc = "MySQL Router（读写分离 / 高可用路由）",
  ),
  ```

- 安装布局：`INSTALL_LAYOUT=STANDALONE` 下 router 装 `bin/mysqlrouter`、
  `bin/mysqlrouter_keyring`、`lib/mysqlrouter/*.so`（插件）、
  `lib/mysqlrouter/private/*.so*`（router 私有库），还有 `var/lib/mysqlrouter`、
  `run`、`docs/` 这些空目录和示例配置。上游的 rpath 规则是把同一串
  `$ORIGIN` 路径写给所有 target，从 `lib/mysqlrouter/private` 出发找不到
  `lib/private` 里的 OpenSSL。profile 的 `runtime.rpath` 补三条：

  | glob | rpath |
  | --- | --- |
  | `bin/mysqlrouter*` | `$ORIGIN/../lib/mysqlrouter/private` |
  | `lib/mysqlrouter/*.so*` | `$ORIGIN:$ORIGIN/private:$ORIGIN/../private:$ORIGIN/../phprt` |
  | `lib/mysqlrouter/private/*.so*` | `$ORIGIN:$ORIGIN/../../private:$ORIGIN/../../phprt` |

  插件之间按 SONAME 互相依赖（`rest_connection_pool.so` 等需要
  `rest_api.so`），所以插件目录自己也进 rpath。`bin/*` 已有的
  `$ORIGIN/../lib/private:$ORIGIN/../lib/phprt` 和 product-local 布局自动补的
  `$ORIGIN/../lib/phprt` 仍然生效，只给 router 的两个入口多一条 private 目录。
  不选 router 时这些 glob 匹配不到文件，其他产品产物不受影响。

- artifacts 只登记两个入口；`lib/mysqlrouter/` 下的库靠 profile 的 glob 在
  `patch_artifacts` 的 extras 阶段补 rpath，不逐个写进签名。
- 验收：默认 `plan` 仍带 `-DWITH_ROUTER=OFF`、artifacts 只有 `bin/mysqld`；
  `--feature router` 的 plan 只有 `-DWITH_ROUTER=ON`，artifacts 增加两个 bin；
  完整构建后 `bin/mysqlrouter --version` 可执行，`readelf -d` 的 NEEDED 都能在
  安装树内解析，`scheme` 往返保留选择。

M3 实现结果（2026-12-12）：

- `recipes/products/greatsql/8.4.star` 删除基础 `-DWITH_ROUTER=OFF`，新增
  `router` feature；`_profile.star` 补 `bin/mysqlrouter*`、
  `lib/mysqlrouter/*.so*`、`lib/mysqlrouter/private/*.so*` 三条 rpath。
- 完整 `install greatsql@8.4 --feature '...,router' --reinstall`（state 已有
  `...,rocksdb`）成功；state 为 `["...","rocksdb","router"]`，artifact 包含
  `bin/mysqlrouter` / `bin/mysqlrouter_keyring`，`scheme` 往返保留选择。
- `bin/mysqlrouter --version` 输出
  `MySQL Router  Ver 8.4.4-5 for Linux on x86_64 (GreatSQL)`；安装后的 verify
  自动执行。
- `ldd` 检查两个入口、`lib/mysqlrouter/*.so` 和 `lib/mysqlrouter/private/*.so*`，
  没有 `not found`；router 私有库和 OpenSSL 都从安装树解析。
- 记录见 `tests/ci/history/20261212-2100-greatsql-router-feature/`。

### M4：文档与通用性（已实现）

- 用 nginx `xcrypt` 和 GreatSQL `rocksdb` / `router` 复核 M1-M3（含 M2.5）的行为。
- 同步 FEATURES / CONTRACT / USER / GREATSQL 手册。
- 方案从 `plan/` 移到 `history/completed/`。

M4 结果（2026-12-12）：

- 用 release 二进制重跑两份验证脚本：
  `tests/ci/history/20261212-2030-feature-expression/`（nginx xcrypt、php 依赖
  feature）和 `tests/ci/history/20261212-2100-greatsql-router-feature/`
  （router 的 plan / scheme / 安装树），全部通过。
- 现行文档已和实现对齐：`design/FEATURES.md` 的产品 feature 示例包含
  rocksdb / router；`manual/USER.md` 的 `--feature` 说明和示例；`manual/GREATSQL.md`
  把 router 从固定关闭表移到产品 feature 段落；`design/CONTRACT.md` /
  `design/SOLVER.md` / `design/PRODUCT.md` 的 `...` 求值和依赖默认值规则在 M2.5
  已同步。
- 方案移到 `docs/history/completed/产品 Feature 开关.md`；`docs/README.md` 的
  未实现方案表删除对应行。M5（NDB、CMake 选项盘点）仍不在本次范围。

### M5（后续，不在本次）

- NDB：见 10.5，等核心机制落地后再决定是否开发。
- CMake 选项盘点：`audit = "cmake-options"` 扫描 `OPTION(WITH_*)`，每个选项必须是
  固定 / feature / ignored，否则报“未处理”。
- `requires.pkg_config` 等更细的构建环境条件。

## 12. 测试与文档

测试：

- `src/recipe.rs`：产品 feature 的字段校验、同名选项冲突、`disable` 应用。
- `src/state.rs`：v7 → v8 迁移（旧文件能正常加载、`features` 为空）；M2.5 的
  v8 → v9 迁移（产品 / 依赖补 `...`、组件不变）、`reset`、`validate`。
- `src/spec.rs` / `src/recipe.rs`：`FeatureList` 解析（`...`、`-名字`、冲突、
  未知、`..` / `....`），`FeatureExpr` 归一化，`eval` / `compose` 组合表。
- `src/marker.rs`：`scheme` 文本（含 `...`）、`scheme_digest`。
- 新增集成测试 `tests/product_feature.rs`：
  - 默认 plan / `--feature` plan 的 configure 差异；
  - 未知 feature、不可用 feature 的报错；
  - `--feature=` 清空、`--feature '[]'` 显式空、`--feature='...,-名字'` 抵消
    bundle 默认；
  - `scheme` 往返保留 `...`。
- nginx 专项：
  - `plan nginx@1.31` 与 `--feature=-xcrypt`（M1）/
    `--feature='...,-xcrypt'`（M2.5）的依赖闭包和 `--with-ld-opt` 差异；
  - 两次完整构建，`readelf -d sbin/nginx` 检查 `libcrypt` 的 NEEDED；
  - `scheme` 的默认 / 负项 / 抵消 / 清空四种状态。
- 组件 / 依赖专项（M2.5）：
  - `gd=feature:[...,jpeg]` 保留 preset 的 webp/freetype；
  - `gd=feature:[jpeg]` 只有 jpeg；
  - `libcurl=feature:[...,brotli]` 保留 ssl/nghttp2；
  - `libcurl=feature:[brotli]` 只有 brotli；
  - 组件 / 依赖 state 的 v9 行为。
- GreatSQL 专项（M2 / M3）：`rocksdb` 的 disable / artifacts / 完整构建；
  `router` 的产物和 verify。
- `plan --json` 增加产品 feature 列表和它们贡献的 configure / artifacts；`list`
  只保留文本，不新增 JSON（当前 `list` 也没有 JSON）。
- `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo fmt --all -- --check`。
- 每个阶段在 `tests/ci/history/` 留完整构建记录和验证脚本。

文档同步：

- `docs/design/FEATURES.md`：§2.2 改成用户可选的产品 feature，补 `disable` /
  `artifacts` / `verify` / state / 优先级，以及 4.5 的 `...` 表达式和三层对照表。
- `docs/design/CONTRACT.md`：产品 feature 字段、`ProjectState.features`、state v9、
  CLI 语法、`[dep_features]` 负默认。
- `docs/manual/USER.md`：`--feature` 一行、`...` 规则、示例、`list` / `plan`
  输出；组件 / 依赖的 `feature:[...]` 也写同一套规则。
- `docs/manual/GREATSQL.md`：开关表、示例、构建成本；把 `rocksdb` / `router` 的
  “固定关掉”改成“默认关，可 `--feature` 打开”；`ndb` 仍写固定关闭。
- `docs/README.md`：本方案登记；完成后移到 `history/completed/` 并更新索引。

## 13. 风险与未决

- **同一次构建**：所有 feature 都进同一条产品 configure，符合“一次编出来”的目标；
  但改集合会重编产品，构建时间和磁盘要写进手册。
- **参数顺序与签名**：把固定 OFF 从基础 configure 移到 feature disable 后，参数顺序
  变化会导致第一次升级重编。可接受，但提交信息要写明。
- **可用性判定位置**：M2 把应用点移到 `Registry::from_targets` 之后，直接复用
  `feature_available`；`needs` 仍在依赖闭包求解前生效。
- **`...` 是行为变更**：产品和依赖从“隐式追加”改成“写 `...` 才追加”。必须带
  state v9 迁移；不写 `--feature` 的用户不受影响。
- **表达式合成**：state 和 CLI 都有 `...` 时要做归一化合并，不能简单拼接；第 6 节
  的组合表必须有测试覆盖。
- **shell 引号**：组件 / 依赖的 `[...]` 是 glob，文档和 scheme 必须加引号；
  `--feature` 的裸列表可以不加。
- **bundle 默认值减法**：`[dep_features]` 负默认要定清“同层后写覆盖”和槽名校验，
  否则会重新出现静默失效。
- **verify 的形状**：每条元素是一条完整命令，程序和参数写在同一串里；需要验多个
  二进制就写多个元素。不采用“argv 数组”形状，避免示例被误解成多条命令。
- **NDB 成本**：本次不开发；如果后续决定做，`WITH_NDB=ON` 默认会带
  `WITH_NDB_JAVA=ON`，必须显式关掉；构建量大，可能需要单独 CI 或标记为实验性。
- **Router 产物**：`bin/mysqlrouter` 之外可能还有 `lib/mysqlrouter/` 下的私有库，
  需要在实际构建后盘点 artifacts 和 `runtime.rpath` 规则。
- **与 domain 的边界**：产品 feature 只做布尔开关；带参数、互斥、安装动作的选择
  仍留在 domain，避免把 sapi 这类东西硬塞进 feature。

## 14. 已定的取舍

1. 三层 feature 用同一套集合表达式：`...` = 本层 base，没有 `...` = 精确集合。
   选 `...` 不选 `@base` / `$default`：`@` 有版本导向，`$` 会被 shell 展开。
2. 规范导出顺序是 `...,a,-b`；正项、负项各自按名字排序。产品写
   `--feature='...,-x'`，组件 / 依赖写 `feature:[...,-x]`。
3. `--feature` 同时接受逗号分隔和重复传参；多个参数按顺序合成，后一个的 `...`
   指向前一个的结果。
4. `--feature=` 表示清空显式 state；`--feature '[]'` 才是显式空集合。
5. state 保存表达式，不烘焙 bundle 默认值；M2.5 升到 v9，产品和依赖的旧
   `features` 前补 `...`，组件不变。
6. `Feature.verify` 是“每条元素一条完整命令”的列表；单个 feature 通常只写一条，
   需要验多个二进制（例如 NDB）就写多个元素，程序加参数放在同一条字符串里。
7. 产品 feature 的 `requires.dep` 允许；key 必须在 `needs` 里，和组件 feature 一致。
8. `plan --json` 在 M1 就带产品 feature；`list` 只保留文本，当前也没有 JSON 输出。
9. 组件 feature 放开 `disable`；bundle `[dep_features]` 在产品 / 系列层允许
   `-名字`，并校验槽名。产品 feature 的 `needs` 必须预先在 `[deps]` 绑定。
10. 阶段顺序是 M2（能力 + rocksdb）→ M2.5（`...` 表达式）→ M3（router）→
    M4（文档）。M2.5 是独立提交，不和 M2 混在一起。
