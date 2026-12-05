# 用户项目里的 agent：改 recipes

本目录给**用户项目里的 agent**用：用户在项目里让 agent 调整 phprt 的构建方案时，先读这里。
它只讲怎么安全地改 `recipes/`，不讲 phprt 自身的 Rust 开发流程；后者由 phprt 仓库的
`AGENTS.md` 和 [`design/DESIGN.md`](../design/DESIGN.md) 约束。

## 1. 先定位生效的 recipes

同一个 phprt 可能同时看到几份 recipes。按下面的顺序确定本次真正生效的那一份，不要凭
当前目录猜：

1. `--recipes <目录>`；
2. 项目 `phprt.toml` 里的 `recipes`；
3. 项目根 `<root>/recipes`；
4. 可执行文件同级的 `recipes/`（发行包自带）。

前两项是显式指定：路径不存在就直接报错，不会悄悄回落到发行包。后两项只有在候选目录里
存在 `catalog.toml` 时才算命中。

先用 `phprt plan <产品>@<系列>` 确认当前方案。要确认读的是哪份 catalog，可以直接看
生效目录里的 `catalog.toml`，不要改完才发现改的是另一份。

**发行包里的 recipes 是全局的。** 它被所有没有自带 recipes 的项目共用；直接改那里会影响
这台机器上的其它项目。只给当前项目定制时，先把发行包的 `recipes/` 整体复制到项目里，
再在项目的 `phprt.toml` 写：

```toml
recipes = "recipes"
```

或者每次命令显式传 `--recipes ./recipes`。复制后在项目内改动，不要回头改发行包。

## 2. 你能改什么

只改 `recipes/` 下的声明文件：

```text
recipes/
├── catalog.toml
├── bundles/
│   ├── defaults.toml
│   ├── <产品>/defaults.toml
│   └── <产品>/<系列>.toml
├── products/<产品>/<系列>.star
├── components/<产品>/<名字>.star
├── dep/<名字>.star
├── tools/<名字>.star
└── upstream/<名字>.star
```

不要改：

- `.phprt/` 安装树、`.phprt/build/`、已编译的 `.so` / 二进制 / 生成的 ini；
- `.phprt/*/state.json`（它是结果，不是输入）；
- phprt 的 Rust 源码；
- 用户没有要求新增的命令行参数、段、配置项。

构建产物和 `state.json` 由 phprt 生成。绕过它们改文件，下一次 `install` / `update` 就会
把改动覆盖掉，状态也会和磁盘不一致。

## 3. 硬规则

1. **补丁号只在 `catalog.toml`。** recipe 和 bundle 只写版本线，不写 `8.5.13` 这类补丁号。
2. **默认线只在 bundle。** 默认值按全局 `bundles/defaults.toml` → 产品 `bundles/<产品>/defaults.toml`
   → 系列 `bundles/<产品>/<系列>.toml` 三层合并；系列 > 产品 > 全局。组件线写 bundle
   顶层，依赖线写 `[deps]`。不要在每个系列或组件 recipe 里重复默认值。
   平台差异写 `[target...]`，不要用 Recipe 平台声明表达发行版默认。
3. **不造未验证的线。** 每条线都要有 catalog 地址，并且通过 `audit`、`plan`、`install`。
   “能写进 catalog”不等于“已验证”。
4. **不新增没要求的参数。** 用户没说的 CLI 参数、domain 段、配置项不要顺手加。
5. **`audit` 必须清零。** 新增或修改 component / dep recipe 后，上游选项必须全部处置成
   `configure`、`features` 或带理由的 `ignored`；不许留未处理项。
6. **`prepare` 必须幂等。** 构建可能重跑，第二次执行不能因为第一次留下的文件失败。
7. **只改对应层。** 构建参数写 recipe，默认选择写 bundle，版本和地址写 catalog；不要把
   三者的职责混在一起。

违反这些规则的改动即使这次构建成功，也会在换系列、换线或重装时失败。

## 4. 动手前先读

- recipes 四层模型和硬约束：[`../design/README.md#recipes`](../design/README.md#recipes)
- recipe 字段、`ctx`、`LINES`、bundle 字段：[`../design/CONTRACT.md`](../design/CONTRACT.md)
- 新增 / 更新版本线、补丁、下载地址：[`../design/ADD-RECIPE.md`](../design/ADD-RECIPE.md)
- 上游开关盘点和默认值判据：[`../design/FEATURES.md`](../design/FEATURES.md)
- 产品 profile、`post_install`、入口模板：[`../design/PRODUCT.md`](../design/PRODUCT.md)
- 产品域 `sapi` / `thread_safety` / `modules`：[`../design/DOMAIN.md`](../design/DOMAIN.md)

只改一个默认值时，也要先确认这条线在 catalog、消费方约束和产品约束里都存在。

## 5. 任务路由

| 任务 | 先读 | 再动手 |
| --- | --- | --- |
| 加一个 PHP 扩展 / PECL 组件 | [EXAMPLES.md](EXAMPLES.md) 例 1 | 组件 recipe + bundle preset + catalog |
| 把 bundled 扩展改成 shared | [EXAMPLES.md](EXAMPLES.md) 例 2 | `add` 或 bundle 的 `mode` |
| 把某个扩展设为默认安装 | [EXAMPLES.md](EXAMPLES.md) 例 7 | `[component_presets]` + `[default_components]` |
| 换依赖的默认版本线 | [EXAMPLES.md](EXAMPLES.md) 例 3 | bundle 的 `[deps]` |
| 新增组件版本线 | [EXAMPLES.md](EXAMPLES.md) 例 4 | catalog + 消费方 `LINES` |
| 给 nginx 加模块 | [EXAMPLES.md](EXAMPLES.md) 例 5 | `components/nginx/` + bundle |
| 改下载源 / 代理 | [EXAMPLES.md](EXAMPLES.md) 例 6 | `catalog.toml` 或项目配置 |
| 不知道该改哪一层 | 本页第 6 节 | 按「改哪里」表定位 |

流程和验收分别见 [PLAYBOOK.md](PLAYBOOK.md)、[VALIDATION.md](VALIDATION.md)；容易犯的
错误见 [PITFALLS.md](PITFALLS.md)。

## 6. 改哪里

| 需求 | 改哪里 |
| --- | --- |
| 加组件 / 扩展 | `recipes/components/<产品>/<名字>.star` + bundle 的 `[component_presets]` |
| 改默认组件 | `recipes/bundles/<产品>/<系列>.toml` 的 `[default_components]` |
| 改默认依赖线 | `recipes/bundles/<产品>/<系列>.toml` 的 `[deps]` |
| 改组件默认 feature | bundle 的 `[component_presets]`；组件自己的固定参数才改 recipe |
| 加版本线 | `recipes/catalog.toml` + 消费方的 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` |
| 升补丁 | 只改 `recipes/catalog.toml` 的补丁数组 |
| 改下载地址 | 只改 `recipes/catalog.toml`，按跳转规则写最终地址 |
| 加产品 | `recipes/products/` + `recipes/bundles/` + `recipes/catalog.toml` |
| 改构建后动作 | 产品 `recipes/products/<产品>/_profile.star` 的 `post_install` |

补充：

- `[default_components]` 只在没有 state 的首次安装时铺进方案。已有项目要加组件，用
  `phprt add <产品>@<系列> <组件>`，不要指望改 bundle 后自动生效。
- `[component_presets]` 只决定组件被选中时用什么 feature，不会让组件默认安装。
- 默认项用 `ref = "component_presets.<同名组件>"` 引用预设，写 `ref` 时不要再重复
  `features` / `deps`。
- 改产品入口、工具版本、安装后写文件，才动 `_profile.star`；不要把默认版本线写进去。

## 7. 输出要求

改完向用户汇报时，至少给出：

1. 改了哪些文件，每个文件改了什么；
2. 跑了哪些命令，按原顺序；
3. 命令的实际输出：`audit` 是否清零、`plan` 选了哪条线和补丁、`install` 是否成功；
4. 验证结果：`phprt list` 的状态、目标二进制或扩展是否真的可用；
5. 没做到的部分和原因，不要用“应该可以”代替实际输出。

`audit`、`plan`、`install` 的验收清单见 [VALIDATION.md](VALIDATION.md)。
