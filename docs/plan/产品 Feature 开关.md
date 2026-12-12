# 产品 Feature 开关

状态：方案，未实现（M1 选择层已落地，M2-M5 未实现）。实施后按第 12 节同步现行
文档；文档与代码冲突时以代码实际行为为准。

## 1. 目标

把产品 feature 从“bundle 里的默认值”升级成用户可选的编译开关。一次命令可以选择
任意多个开关，所有开关进同一次产品 configure、一次 make / install，产物落在同一个
安装树：

```bash
phprt install greatsql@8.4 --feature rocksdb,router
```

要同时满足：

- 用户不需要像包管理器那样逐个安装 router 这类可选产物；
- 默认行为不变：不写 `--feature` 时仍按 bundle 默认值构建；
- 选择进 state、scheme 和方案指纹，导出的命令能重放；
- feature 可以声明关闭参数、产物、安装后验证和可用条件；
- 机制在 core，产品 recipe 只写数据；新增开关不改 Rust，也不给产品加专用 CLI。

落地顺序是先用 nginx 已有的 `xcrypt` 验证选择层，再用 GreatSQL 的 `rocksdb` /
`router` 验证 `disable` / `artifacts` / `verify`。`ndb` 只在方案里保留设计和成本，
暂不排期，等机制落地后再决定是否开发；`systemd` / `numa` / `PAM` 同样后续按同一张
表加。

## 2. 非目标

- 不把 Router / NDB 做成独立产品。它们和 GreatSQL 用同一份源码、同一次 CMake
  configure，用户要的是“一个产品、一组开关”。
- 不改组件 feature（`--component x=feature:[...]`）和依赖 feature
  （`--dep x=feature:[...]`）的语义。
- 本次不实现 `ndb`；第 10.4 节保留它的开关、产物和成本，等核心机制落地后再决定。
- 本次不实现 `systemd` / `numa` / `PAM` 的开关，只把它们作为后续用同一机制声明的
  示例。
- 不做 CMake 选项盘点（`OPTION(WITH_*)` 与 recipe 声明的对账），见第 13 节。
- 不改任何 bundle 的默认 `features`；默认行为保持不变。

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
- `src/bundle.rs`：bundle `features` 校验（约 1461 行）。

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
| `desc` | 新增 | 展示在 `list` / `plan`；不参与构建 |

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
- 有效集合只用一套算法，见第 6 节：先把 CLI 合进 `state.features`，再以
  `bundle.features` 为基底应用 `state.features`。不要在两处各算一次。

- CLI / state 显式选择优先级高于 bundle 默认值；`-名字` 可以关掉 bundle 默认值。
- 不可用的默认 feature：提示一次并跳过；不可用的显式正选项：报错。
- 关闭项（`-名字`）不检查可用性，只用来抵消默认值和历史选择。

### 4.4 与另外两层 feature 的分工

| 层 | 用途 | CLI |
| --- | --- | --- |
| 产品 feature | 整个产品的布尔编译开关（RocksDB、Router、NDB、systemd） | `--feature` |
| 组件 feature | 单个组件的编译开关（openssl 的 argon2） | `--component x=feature:[...]` |
| 依赖 feature | 依赖库的编译开关（libcurl 的 ssl） | `--dep x=feature:[...]` |

三层共用 `Feature` 类型和 `-名字` 关闭语义，但作用域不同。产品 feature 不再只是
bundle 的内部默认值，而是和另外两层一样可以被用户选择。

domain 段不取消：PHP 的 sapi 带 `user:www-data` 这类参数、有互斥和安装动作，仍然
适合 domain；布尔型产品开关走 feature，不要再用 `bundled_disable` 或专用 CLI。

## 5. CLI

```bash
# 查看有哪些开关、默认值、当前值
phprt list greatsql@8.4

# 只看计划：默认关闭的项会带 disable 参数
phprt plan greatsql@8.4
phprt plan greatsql@8.4 --feature rocksdb,router

# 一次安装
phprt install greatsql@8.4 --feature rocksdb,router

# 追加 router；已有 rocksdb 保留
phprt install greatsql@8.4 --feature router

# 关掉一个
phprt install greatsql@8.4 --feature=-router

# 清空显式选择，回到 bundle 默认
phprt install greatsql@8.4 --feature=

# 复现
phprt scheme greatsql@8.4
```

规则：

- `--feature` 接受逗号分隔，也可重复；空项报错。
- `--feature` 正向项合并进 state；`-名字` 记进 state 并抵消历史正向项；同一项后写的
  符号为准。合并函数复用 `recipe::merge_dep_features`，和 dep feature 一致。
- `--feature=`（整个值就是空）清空 `ProjectState.features`，有效集合回到 bundle
  默认；不清组件和依赖。只有整个值为空才表示清空；非空值里的空项（`a,,b`）仍然报错。
- `--reset` 也清空 `ProjectState.features`。
- 只出现在 `plan` / `install` / `update`；`add` / `remove` / `scheme` 使用 state 里
  已保存的选择。`add` / `remove` 不会改动产品 feature。
- 名字必须在产品 recipe 的 `features` 里；错误信息列出可用名字。
- `list` 显示每个 feature 的默认状态、当前状态、`desc` 和不可用原因；`plan` 的文本
  和 JSON 都带上本次启用的 feature 和它们贡献的 configure / artifacts。

## 6. State

`ProjectState` 增加一个字段，放在 `configure` 附近：

```rust
/// 产品 feature 的显式意向；`-名字` 表示关闭。
#[serde(default, skip_serializing_if = "Vec::is_empty")]
pub features: Vec<String>,
```

- 形状和语义与 `DepState.features` 一致（`src/state.rs:49`）：正向名字表示开启，
  `-名字` 表示关闭；排序去重后保存。
- `state_version` 从 7 升到 8。`ProjectState::load` 对版本不等于当前值的文件直接
  报“旧格式”，现有迁移分支只覆盖 `3/4/5/(4..=6)`，所以必须显式加一条
  `if version == 7 { value["version"] = 8 }`（或把范围放宽到 `(4..=7)`），让 v7
  state 静默迁移：`features` 读成空，其余字段不变。漏掉这条会让所有已有安装报
  “删除 state 重新安装”。
- `reset_to_defaults` 清空 `features`。
- `validate` 检查每个名字（去掉 `-`）都在产品 `features` 里；正向项检查可用性，
  关闭项只检查名字存在。
- 保存时机与 `deps` 一致：构建成功、`sync_selection` / `set_deps` 之后写回；
  `plan` / `graph` / `scheme` 不写。
- state 只保存显式意向，不把 bundle 默认值烘焙进去。bundle 默认值仍在加载时应用，
  这样 bundle 改了默认值，下一次构建会跟着变；`--reset` 或 `--feature=` 回到默认。
- `scheme` 导出 `state.features` 里的显式项（含 `-名字`），不导出 bundle 默认值；
  这和 dep 默认 feature 只写在 bundle、不写进 scheme 的做法一致。

合并算法：

```text
state = merge_dep_features(state, cli)
enabled = bundle.features 作为基底
for item in state:
    item 为正：去掉同名负项，加入 enabled
    item 为负：从 enabled 去掉同名正项
```

`merge_dep_features` 已经实现“后写符号为准、排序去重”，直接复用，不另写一套。

## 7. 构建应用

`apply_product_features` 改为：

1. 不再在 `enabled.is_empty()` 时提前返回，因为未选中项也要应用 `disable`。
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

产品 feature 在 `load_targets` 里应用时，registry 还没建好；需要把判定所需的事实
（产品系列、平台、宿主命令、已绑定依赖线）作为参数传进去，或把应用点移到
`Registry::from_targets` 之后。方案阶段先按“传入事实”设计，避免为可用性再加载一次
recipe。

`systemd` 这种需要 pkg-config 模块的条件，`commands` 只能检查 `pkg-config` 是否存在，
不能检查 `systemd.pc`。本次不新增 `requires.pkg_config`；先在 recipe 的 `configure`
前用命令检查或由构建失败提示，后续再补通用字段。

## 9. 方案与指纹

- `scheme`：`scheme_command` 增加 `--feature a,b`；有负项时写
  `--feature a,-x`，只有负项时写 `--feature=-x`。名字按字典序，正负混排时保持
  同一份规范文本。
- `scheme_digest`：把 `ProjectState.features` 计入用户输入，和 sections /
  thread_safety / configure 一样；只改 feature 集合也要改变指纹。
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
上游默认 ON 被悄悄编出来，改变默认行为。`-DWITH_NDB=OFF` 继续固定，见 10.4。

默认 bundle `features` 为空，所以每个阶段的默认构建参数和迁移前等价，只是参数顺序
和签名会变，第一次升级会触发一次产品重编。

其余固定关闭的选项（认证、NUMA、systemd、PAM、UUID UDF 等）本次不动；后续按同一张
表加 feature，或者继续固定。

### 10.2 nginx

`xcrypt` 已经是产品 feature（`recipes/products/nginx/1.31.star:39`），bundle 默认
开启（`recipes/bundles/nginx/defaults.toml:6`）。升级后自动获得：

```bash
phprt install nginx@1.31 --feature=-xcrypt
```

它同时验证“默认开启 + CLI 关闭”的路径，不需要改 recipe。

### 10.3 后续

- `systemd`：`configure = ["-DWITH_SYSTEMD=ON"]`，
  `disable = ["-DWITH_SYSTEMD=OFF"]`，`artifacts` 指向安装树里的 unit 文件；
  需要 systemd 开发包，默认关闭。
- `numa` / `PAM` / 认证类：同样按布尔开关声明，`requires.commands` / `dep` 表达
  条件。能和依赖槽绑定的，走 `needs` + `requires.dep`。

### 10.4 NDB（候选，暂不实现）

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

### M2：Feature 能力 + rocksdb

- `Feature` 增加 `disable` / `artifacts` / `verify`，放开 `requires`。
- `apply_product_features` 对未选中且可用的 feature 应用 `disable`；不再在
  effective 集合为空时提前返回。
- `artifacts` 进入签名 / rpath / 安装树记录；`verify` 在安装后执行。
- GreatSQL 只迁移 `rocksdb`：删基础 `configure` 里的 `-DWITH_ROCKSDB=OFF`，改由
  feature 的 `disable` 生成；`-DWITH_ROUTER=OFF` 继续留在基础 `configure`，
  `ndb` 仍按 10.4 不开发。
- 验收：
  - 默认 `plan` 带 `-DWITH_ROCKSDB=OFF`；
  - `--feature rocksdb` 只带 `-DWITH_ROCKSDB=ON`，没有 OFF；
  - 完整 install，`lib/plugin/ha_rocksdb.so` 存在，服务能启动并看到 ROCKSDB；
  - `scheme` 往返一致，重复 install 提示方案一致；
  - 单元 / 集成测试、clippy、fmt 全绿。

### M3：router

- GreatSQL 迁移 `router`：删基础 `configure` 里的 `-DWITH_ROUTER=OFF`，补齐
  artifacts 和 verify。
- 验收：`bin/mysqlrouter --version` 可执行，运行库从安装树解析，`scheme` 往返。

### M4：文档与通用性

- 用 nginx `xcrypt` 和 GreatSQL `rocksdb` / `router` 复核 M1-M3 的行为。
- 同步 FEATURES / CONTRACT / USER / GREATSQL 手册。
- 方案从 `plan/` 移到 `history/completed/`。

### M5（后续，不在本次）

- NDB：见 10.4，等核心机制落地后再决定是否开发。
- CMake 选项盘点：`audit = "cmake-options"` 扫描 `OPTION(WITH_*)`，每个选项必须是
  固定 / feature / ignored，否则报“未处理”。
- `requires.pkg_config` 等更细的构建环境条件。

## 12. 测试与文档

测试：

- `src/recipe.rs`：产品 feature 的字段校验、同名选项冲突、`disable` 应用。
- `src/state.rs`：v7 → v8 迁移（旧文件能正常加载、`features` 为空）、`features`
  合并、`reset`、`validate`。
- `src/marker.rs`：`scheme` 文本、`scheme_digest`。
- 新增集成测试 `tests/product_feature.rs`：
  - 默认 plan / `--feature` plan 的 configure 差异；
  - 未知 feature、不可用 feature 的报错；
  - `--feature=` 清空、`--feature=-名字` 抵消 bundle 默认；
  - `scheme` 往返。
- nginx 专项（M1，已有 feature，不需要改 recipe）：
  - `plan nginx@1.31` 与 `--feature=-xcrypt` 的依赖闭包和
    `--with-ld-opt` 差异；
  - 两次完整构建，`readelf -d sbin/nginx` 检查 `libcrypt` 的 NEEDED；
  - `scheme` 的默认 / 负项 / 抵消 / 清空四种状态。
- GreatSQL 专项（M2 / M3）：`rocksdb` 的 disable / artifacts / 完整构建；
  `router` 的产物和 verify。
- `plan --json` 增加产品 feature 列表和它们贡献的 configure / artifacts；`list`
  只保留文本，不新增 JSON（当前 `list` 也没有 JSON）。
- `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo fmt --all -- --check`。
- 每个阶段在 `tests/ci/history/` 留完整构建记录和验证脚本。

文档同步：

- `docs/design/FEATURES.md`：§2.2 改成用户可选的产品 feature，补 `disable` /
  `artifacts` / `verify` / state / 优先级。
- `docs/design/CONTRACT.md`：产品 feature 字段、`ProjectState.features`、state v8、
  CLI 语法。
- `docs/manual/USER.md`：`--feature` 一行、规则、示例、`list` / `plan` 输出。
- `docs/manual/GREATSQL.md`：开关表、示例、构建成本；把 `rocksdb` / `router` 的
  “固定关掉”改成“默认关，可 `--feature` 打开”；`ndb` 仍写固定关闭。
- `docs/README.md`：本方案登记；完成后移到 `history/completed/` 并更新索引。

## 13. 风险与未决

- **同一次构建**：所有 feature 都进同一条产品 configure，符合“一次编出来”的目标；
  但改集合会重编产品，构建时间和磁盘要写进手册。
- **参数顺序与签名**：把固定 OFF 从基础 configure 移到 feature disable 后，参数顺序
  变化会导致第一次升级重编。可接受，但提交信息要写明。
- **可用性判定位置**：产品 feature 在 registry 建好前应用；需要把产品系列 / 平台 /
  宿主命令 / 依赖线作为事实传入。若实现复杂，可把应用点后移，但要保证
  `needs` 进入依赖闭包前已经生效。
- **verify 的形状**：每条元素是一条完整命令，程序和参数写在同一串里；需要验多个
  二进制就写多个元素。不采用“argv 数组”形状，避免示例被误解成多条命令。
- **NDB 成本**：本次不开发；如果后续决定做，`WITH_NDB=ON` 默认会带
  `WITH_NDB_JAVA=ON`，必须显式关掉；构建量大，可能需要单独 CI 或标记为实验性。
- **Router 产物**：`bin/mysqlrouter` 之外可能还有 `lib/mysqlrouter/` 下的私有库，
  需要在实际构建后盘点 artifacts 和 `runtime.rpath` 规则。
- **与 domain 的边界**：产品 feature 只做布尔开关；带参数、互斥、安装动作的选择
  仍留在 domain，避免把 sapi 这类东西硬塞进 feature。

## 14. 已定的取舍

1. `--feature` 同时接受逗号分隔和重复传参；每条值里的名字按字典序导出，负项保留
   `-` 前缀。规范形式是 `--feature a,-b`；只有负项时 `--feature=-b`。
2. `Feature.verify` 是“每条元素一条完整命令”的列表；单个 feature 通常只写一条，
   需要验多个二进制（例如 NDB）就写多个元素，程序加参数放在同一条字符串里。
3. 产品 feature 的 `requires.dep` 允许；key 必须在 `needs` 里，和组件 feature 一致。
4. `plan --json` 在 M1 就带产品 feature；`list` 只保留文本，当前也没有 JSON 输出。
