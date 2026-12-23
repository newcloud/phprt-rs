# 求解

求解分两段：先按 `安装目标@系列` 解析版本线，再调用 recipe 得到具体 Target，最后跑依赖
闭包和拓扑。

## 1. 版本线解析

输入：

```text
产品 + 系列       命令行目标 php@8.5
bundle           该系列 [components] 组件默认线 + [deps] 依赖库默认线 + 可选 pin +
                 [component_options] / [dep_options] + [default_components]
CLI --component version: / --dep
state.bindings   之前显式保存的线
catalog          每条线的最新补丁
recipe LINES          组件自己的线支持哪些产品、依赖约束；产品自己也可以约束依赖
recipe PRODUCT_LINES  bundled 组件对同名依赖库的约束
recipe PRODUCT_DEP_LINES bundled 组件对不同名依赖槽的约束（如 gd 的 jpeg）
provider recipe      PROVIDES：某条包线能填哪个依赖槽、兼容哪些逻辑线
product recipe        bundled / bundled_disable：该版本的内置组件事实
```

优先级：

```text
CLI 显式 > state.component_bindings / state.bindings > bundle 默认 > 单线组件自动
```

Bundle 的顶层组件默认线和 `[deps]` 都可以写成 `{ version = "...", pin = "..." }`：
`version` 仍是版本线约束，`pin` 固定该线内的精确补丁版本。`pin` 只锁当前 Bundle 选用
的补丁，不代表 catalog 停止自动更新：`catalog update` 仍照常更新 `source.toml`；用户
命令的主线补丁检查会跳过被 `pin` 固定的依赖，也不会在使用时把它自动升到线内新补丁。
`pin` 必须存在于 catalog 的该线且满足版本约束，否则直接报错，不回落其他版本；解析具体
artifact 时，CLI 显式补丁 / `--lock` > Bundle `pin` > 线内最大补丁。`pin` 仅在其声明线
与当前绑定线一致时生效。示例见 `bundles/product/nginx/nginx@1.30.toml` 中注释掉的
luajit pin。

依赖的选择值可以是裸线 `1.3`，也可以是 `包@线`（如 `zlib-ng-compat@2.3`）。后者仍绑定
在依赖槽 `zlib` 上；包名是构建身份，版本来自它的源码段（`catalog`，Dep 默认同名）。
省略包名时用同名包，没有同名包时要求只有一个候选。槽集合由 catalog 段（排除产品段和
只有源码的段）和所有 `PROVIDES` 声明的槽组成；`jpeg` 这类没有同名包的 provider-only
槽也能使用 bundle 默认、`--dep` 和 state 里的选择。

对每个组件：

1. 如果显式指定了线，必须在 catalog 里。
2. 否则使用 bundle：有独立版本线的组件取顶层键，依赖库取 `[deps]`；
   bundle 没有且只有一条线时直接用它。
3. 有自己版本线的组件（swoole / xdebug / redis / lua-nginx-module / …）校验
   `LINES[线].product` 包含当前产品系列。
   - 显式线不满足 → 报错。
   - bundle 线不满足 → 报错并列出可用线，不再自动改用；错误会点名
     `bundles/product/<产品>/<产品>@<系列>.toml`，方便改正写错的默认线。
   - 只有一条 catalog 线的组件被自动绑定时不支持当前系列 → 直接跳过，
     该系列不加载这个组件（例如 protobuf 5.36 最低支持 PHP 8.2）；
     显式 `--component` 选中它时会报「不支持产品 <系列>」。
4. dep（openssl / libcurl / nghttp2）不声明产品兼容性；它的线由 bundle、CLI
   或消费组件 / 产品的约束决定。

## 2. 依赖线约束

约束来自产品 recipe 和被选中的组件，而不是 dep。未选中的内置组件即使加载了 recipe，
也不贡献 `PRODUCT_LINES` / `PRODUCT_DEP_LINES`：

1. 产品自己的 `LINES[系列]`：

```python
LINES = {
    "1.29": {"openssl": ["3.0", "3.5", "4.0"], "pcre2": ["10.49"]},
}
```

2. 组件自己的版本线里，除 `product` 外的 key：

```python
LINES = {
    "4.8": {"product": ["7.4", "8.0", "8.2"], "openssl": ["1.1.1"]},
}
```

3. bundled 组件的 `PRODUCT_LINES`：

```python
# components/php/openssl.star
PRODUCT_LINES = {
    "8.5": ["1.1.1", "3.0", "3.5", "4.0"],
}
```

4. bundled 组件对不同名依赖槽的 `PRODUCT_DEP_LINES`：

```python
# components/php/gd.star
PRODUCT_DEP_LINES = {
    "8.5": {
        "libpng": ["1.6"],
        "jpeg": ["3.1"],
        "webp": ["1.6"],
        "avif": ["1.3"],
        "freetype": ["2.13"],
    },
}
```

对每个被约束的依赖：

```text
allowed = 该槽的可用线（同名包 catalog 线 ∪ provider 的 PROVIDES 逻辑线）
        ∩ 产品允许的线
        ∩ 每个已选组件允许的线
```

`allowed` 始终是依赖槽的逻辑线。选中 provider 时再单独求交：

```text
ok = PROVIDES[package_line][槽] ∩ allowed ≠ ∅
```

`zlib-ng-compat@2.3` 的 `PROVIDES["2.3"]["zlib"]` 是 `["1.3"]`，所以消费者继续写
zlib 1.3 也能通过。`libjpeg-turbo@3.1` 的 `PROVIDES["3.1"]["jpeg"]` 是 `["3.1"]`，
消费者仍写 jpeg 3.1，包名只出现在 plan / state / 安装前缀。包线不在 `PROVIDES`、
`PROVIDES` 不覆盖当前逻辑线、包不提供这个槽、把 provider 包或源码段名直接当槽选择，
都会在求解阶段报错。

`PRODUCT_LINES` / `PRODUCT_DEP_LINES` 的含义是「该扩展被编译时允许哪些依赖线」；
未选中时扩展由产品的 `bundled_disable` 关掉，这些事实不参与当前方案。

dep 自身不参与产品兼容；它只是库。

- 显式 pin 不在 `allowed` → 报错。
- bundle 默认线在 `allowed` → 用它。
- bundle 默认线不在 `allowed` → **报错**，不会自动换线；错误点名 bundle 文件和可用的线。
- bundle 和 CLI 的线行为一致：写出来的线就是硬要求，冲突时都必须显式改。
- 只有完全没有声明（bundle 没写、CLI 没给）且 `allowed` 恰好一条时才自动使用，
  并打印提示；`allowed` 有多个或为空 → 报错，提示用 `--dep` 指定。

例：

```text
php 8.2 bundle [deps]: openssl = 3.5
--component swoole=version:4.8
swoole 4.8 只允许 openssl 1.1.1
→ error: bundle 里 openssl = 3.5 与当前产品/组件选择冲突（可用：1.1.1）

# 要换线必须显式写：
phprt plan php@8.2 --component swoole=version:4.8 --dep openssl=1.1.1
```

## 3. 取补丁

选好线后从 catalog 取：

```text
swoole.6.2 → version 6.2.5 / url / sha256
openssl.3.5 → version 3.5.9 / url / sha256
```

补丁号不会出现在 recipe 或 bundle 里；安全更新只改 catalog。

## 4. 调用 recipe

Rust 构造 ctx：

```text
product / product_series / product_version
bindings
deps.<名字> = {line, version, url, sha256}
self = 当前 recipe 同名组件的记录
is_bundled = 该组件是否在产品 recipe 的 bundled 列表里
```

provider 的 `self.line` 是包线（`2.3`）；`deps.<槽>` 的 key 仍然是槽名，
`ctx["bindings"]` 里也是包线。逻辑线（`1.3`）只用于消费者约束和组件显示。

然后：

- `TARGET` 是函数 → 调用 `TARGET(ctx)`。
- `TARGET` 是 dict → 直接使用。
- product recipe 必须是 dict；version/url/sha256 由 catalog 注入。
- 组件的 source（bundled / external）由产品 recipe 的 `bundled` 推导，
  并通过 `ctx["is_bundled"]` 注入给 `target(ctx)`。

### 4.1 默认方案

```text
无 state：方案 = bundles/product/<产品>/<产品>@<系列>.toml 的 [default_components]
                 - --disable-default-component
                 + --component
有 state：方案 = state.components
                 - --disable-default-component
                 + --component
```

- `--disable-default-component all` 清空上面公式的基线（无 state 时为 `[default_components]`，
  有 state 时为 `state.components`），之后 `--component` 可以重新加回默认组件；`all` 只能
  单独指定。`install` / `update` 成功后把最终方案写入 `state.components`（包含
  `--component` 的组件），`plan` 不写。
- `[default_components]` 只是默认安装集合，条目写 `name = {}`，必须是文件最后一个表；
  Options 写在 `[component_options.<组件>."<作用域>"]`，不决定组件是否默认安装。
- 默认组件必须是当前产品系列的 component recipe：产品 `bundled` 子集，或兼容当前系列的外部组件（如 PHP 8.6 的兼容外部扩展）。外部默认组件按 profile 的 source 默认 mode 安装。
- 选中组件时的优先级：CLI 显式 `feature:[...]`（含 `[]`） > State 显式（作用域匹配）>
  `[component_options]` > 空。组件状态保存的是带作用域的显式 Options，Bundle 默认不写入
  State；旧 State 迁移为 `migrated` 快照，只在原作用域生效，换线 / 换 Provider 后不继承
  并在成功同步时清理。
- 首次 install / add / remove 只在 State 初始化 / 用户显式修改时写入显式 Options；
  已有 State 不随 `default_components` / `component_options` 变化。
- 有依赖的 bundled 组件仍要和依赖一起进入方案；依赖闭包由插件 / 组件 `needs` 和 feature
  `needs` 展开，不做隐式裁剪。
- 组件 `needs` / 选中 feature 的 `needs` 里的 `component("名字")` 目标自动进入本次
  方案与构建顺序：基础目标随父组件进入，feature 目标只在该 feature 选中时进入；
  目标组件不存在、不属于当前产品或当前系列 compat 不可用会在求解阶段报错。
- 组件闭包只补进本次方案，不写回 state；state 仍只保存显式选中的组件。依赖组件在
  拓扑序中排在父组件之前，static fold 时其 C 依赖闭包并入父节点，standalone / shared
  时只保证构建和加载顺序。
- 条件 feature 在当前产品 / 依赖线下不可用：Bundle 默认 (来自
  `[component_options]` / `[dep_options]`) 提示并丢弃，CLI / State 显式选择报错。
- 多阶段求解按 `bindings -> effective_options -> targets -> closure` 迭代到状态稳定；
  每次保存规范化状态摘要，重复出现且未收敛时报告循环和触发链。

### 4.2 产品 configure 参数

```text
base = product recipe 的 configure

for (name, flag) in product.bundled_disable:
    if name 在方案里且 strategy=fold:
        跳过 flag
    else:
        base += flag

for component in 方案里的 fold 组件:
    base += component.configure
          + 选中 feature / dep 的 configure
          + profile.modes[mode].configure（如 --add-module=...）
          + 选中 dep:NAME / component:NAME 的固定 configure 参数（dep_configure / component_configure）
          + 依赖组件转发 feature 对目标组件 configure 的影响
```

- `bundled_disable` 是产品版本事实；组件 recipe 不写关闭参数。
- 同一个 bundled 组件只会出现正向或关闭参数其中一组。
- 没有 recipe 的 bundled 组件（如 libxml/dom）只会出现关闭参数。

## 5. 依赖边

`plan::children` 按目标类型生成边：

| 目标 | 子节点 |
| --- | --- |
| dep | `needs` 里来源是 managed 的每个 `dep:*`，加上已启用 feature 的 managed `needs` |
| component | `needs` 里来源是 managed 的 `dep:*`；feature 的 managed needs；`component_needs`（含选中 feature 的 `component_needs` 和产品 feature 带入的组件目标）；standalone 时加 `tools` |
| product | `needs` 里来源是 managed 的 `dep:*`（含 bundle `features` 默认启用的产品 feature 带进来的）、产品及 feature 的 `component_needs`、加上方案里 **fold** 的组件 |

组件依赖边先于父组件访问：基础 `component_needs` 总是存在，feature 的
`component_needs` 只在该 feature 激活时加入。`component:NAME[features]` /
`component_deps` 只转发 feature 或触发 `component_configure` 参数，不额外创建依赖边；
目标必须已由 needs 带入。成环在 DFS 中报错并输出环路径。
standalone 组件不进入产品的子节点，改为在产品之后单独展开，避免成环。
`tools` 只影响构建顺序和 `PATH`，不参与 include/lib 计算。

只有实际进入闭包的节点才解析 `needs` 和已启用的 feature：激活组件引用了没有绑定的
依赖时报出组件、引用位置和候选线，并提示 `--dep`；未选中组件的声明不做运行时解析。

### 5.1 依赖来源

每个依赖槽有一个来源：`managed` / `bundled` / `system`。来源能力写在消费边的
`need(name, sources=..., configure=...)`；dep recipe 不声明来源。默认链是
**CLI `--dep source:` > state > bundle `[dep_sources]`**。

- 消费边只允许一个来源且三层 bundle 都没写默认 → 直接用这个值。
- 允许多个来源但没有默认 → 报错，不猜。
- 同一槽的所有激活消费边取交集；没有 `sources` 的裸 `needs` 按 managed-only
  参与交集。冲突报错，不自动改写。
- 只有 managed 消费 `LINES` / `PRODUCT_DEP_LINES` 的线约束；非 managed 跳过选线，
  不要求 `--dep` 给版本。
- `managed`：正常进构建图，进共享 opt，可复用。
- `bundled`：产品源码自带；`plan` 不为它生成 `dep:*` 节点。
- `system`：宿主提供；同样不生成构建节点，产品 recipe 用系统路径。

非 managed 等价于没有这个依赖：不选线、不加载 dep recipe（`TARGET` 不求值）、
不下载 / 解压 / 构建，state 只保留来源意图。消费边的 `configure[source]` 在加载后
追加到消费方自己的 configure，`{dep:名字}` 正常展开。依赖级的 `variant:` 覆盖见
`build::variant_requests`，只对 managed 有意义。

## 6. 拓扑顺序

`resolve` 做 DFS 后序输出，所以依赖总在消费者之前。

- 根目标默认是当前产品。
- 先访问根（产品只带 fold 组件和产品组件依赖），再按 `components` 顺序把 standalone
  组件逐个访问并追加；每个组件的组件依赖先于它自身访问。
  结果就是：依赖 → fold 组件（含它们的组件依赖）→ 产品 → standalone 组件。
- shared / standalone 依赖组件有独立产物和运行时闭包，父组件只需加载顺序；static
  fold 的组件依赖 C 库并入父 link unit，并参与父组件签名（版本、模式、feature、
  `build_id`）；依赖变化使父组件重构建。

## 7. feature 并集

本次选择算出的集合：

```text
current(dep) = ∪ { 每个 component 的 [component_options].deps 与 dep:NAME[...] 正向 feature }
             ∪ --dep 'NAME=feature:[...]' 里的正向 feature
             ∪ 产品 deps 里声明的 feature
               - 显式关闭的 `-名字`（组件 dep: 或 --dep feature:）
```

最终构建集合：

```text
build(dep) = eval(State / CLI 表达式,
                 匹配最终 (slot, package, package_line) 的 [dep_options] 默认)
```

- `[dep_options.<槽>."<包@包线>"]` 的作用域按最终 Provider 与包线匹配；逻辑线只用于约束，
  同名包可省略包名。非 `managed` 来源不应用 dep_options。
- 未知 feature 名在 Bundle 默认、CLI、State / `migrated` 中始终报错；名字存在但
  `requires` 不满足时，Bundle 默认告警并丢弃，CLI / State 显式报错。

- 组件依赖的 feature 也分三层：`[component_options]` 默认 → state → CLI 显式；
  组件自己的 `feature:[...]` 优先级最高。父组件通过 `component:NAME[...]` 或
  `[component_options].component_deps` 转发的请求是 delta：只在目标的默认集合上加减；
  目标组件自己的 State / CLI 表达式没有 `...` 时替换转发请求，有 `...` 时在其上扩展。
  基础组件依赖目标不在方案时 Bundle 默认转发告警丢弃，CLI / State 显式转发报错。
- 组件 `dep:` / 产品 `deps` 是 delta：多个消费者的请求取并集；同一依赖同时开启和
  关闭时关闭优先。`--dep` / state 是依赖自己的表达式：没有 `...` 时替换默认集合，
  `[]` 是显式空。
- 跨命令用 state 保存表达式；`add` / `install` / `update` 在表达式上合成，不把
  bundle 默认值烘焙进去。`-名字` 用来抵消历史选择和 bundle 默认值；后来显式写
  正向 feature 会去掉它。
- `remove` 按剩余组件重算，是唯一允许收窄的动作。
- `plan` / `graph` 读取并展示求值后的集合，但不写 state。

## 8. 错误

- 未知目标：`未知目标 <id>`。
- 裸名歧义：列出所有候选，要求写成 `kind:name`；产品节点写 `product:<名字>@<版本>`。
- 成环：DFS 遇回边时输出完整路径，例如 `dep:a -> dep:b -> dep:a`。
- 版本线不存在、产品不支持、依赖线冲突：在加载 recipe 之前报错，不输出半份计划。
- 激活组件引用了未绑定的依赖：
  `component:swoole 的 needs 里的 libcurl 没有绑定版本线；用 --dep libcurl=<线> 指定（可用：7.88, 8.23）`。
  未选中组件的同类声明不检查。
- 组件依赖目标不存在 / 不属于当前产品 / 当前系列不兼容：
  `component:parent 的 needs 指向不存在的组件 component:nope` 或
  `component:parent 的 needs 指向 component:nope，但它属于产品 ...，不是 ...`。
- 组件依赖成环：`组件依赖成环: component:a -> component:b -> component:a`。
- 显式 `component:NAME` 目标未进入方案：`component:parent 的 component:NAME 需要依赖组件
  component:NAME 进入方案`；Bundle 默认同类目标只告警并丢弃。
