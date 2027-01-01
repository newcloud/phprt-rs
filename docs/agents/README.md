# 用户项目里的 agent：改 Package recipes

本目录给**用户项目里的 agent**用：用户在项目里让 agent 调整 phprt 的构建方案时，先读这里。
它只讲怎么安全地改 `packages/`、`bundles/` 里的声明，不讲 phprt 自身的 Rust 开发流程；
后者由 phprt 仓库的 `AGENTS.md` 和 [`design/DESIGN.md`](../design/DESIGN.md) 约束。

## 1. 先定位生效的资源

phprt 从资源根读取 `packages/` 和 `bundles/`，按下面的顺序确定：

1. `--resources <目录>`；
2. 项目 `phprt.toml` / `phprt.local.toml` 的 `resources`（相对路径按项目根解析）；
3. `<root>`（项目根，`--root` 默认当前目录；需含 `packages/`）；
4. 可执行文件所在目录（发行包自带；需含 `packages/`）。

前两项显式指定必须同时包含 `packages/` 和 `bundles/`，否则直接报错且不回落；后两项的
候选目录必须存在 `packages/`（且至少有一个 `package.toml`）；全部落空时报错并列出尝试过
的路径。`bundles/` 与 `packages/` 同级，从同一个资源根加载。

先用 `phprt plan <安装目标>@<系列>` 确认当前方案，再确认要改的是哪个资源根里的
`packages/` / `bundles/`，不要改完才发现改的是另一份。

**发行包里的 `packages/` 是全局的。** 它被所有没有自带资源的项目共用；直接改那里会影响
这台机器上的其它项目。只给当前项目定制时，先把发行包的 `packages/` 和 `bundles/` 整体
复制到项目根，再改项目内副本。改完不要回头改发行包。

## 2. 你能改什么

只改项目资源根下的声明文件：

```text
packages/
├── defs.star
├── toolchain.toml
├── images.toml
├── product/<产品>/          # package.toml / source.toml / 产品 Recipe / _profile / ext/*.star
├── components/<产品>/<名字>/  # package.toml / source.toml / Recipe
├── dep/<名字>/              # package.toml / source.toml / Recipe
└── tools/<名字>/            # package.toml / 可选 source.toml / Recipe

bundles/
├── platform/fedora43.toml       # default = true
├── platform/debian13.toml       # default = false
└── product/<产品>/<产品>@<系列>.toml   # 默认 Tag；非默认 Tag 用 <产品>-<tag>@<系列>.toml
```

不要改：

- `.phprt/` 安装树、`.phprt/build/`、已编译的 `.so` / 二进制 / 生成的 ini；
- `.phprt/*/state.json`（它是结果，不是输入）；
- phprt 的 Rust 源码；
- 用户没有要求新增的命令行参数、段、配置项。

构建产物和 `state.json` 由 phprt 生成。绕过它们改文件，下一次 `install` / `update` 就会
把改动覆盖掉，状态也会和磁盘不一致。

## 3. 硬规则

1. **补丁号默认只在 `source.toml`。** Recipe 和 Bundle 只写版本线，不写 `8.5.14`
   这类补丁号。唯一例外是 Bundle 用 `{ version = "...", pin = "..." }` 固定兼容补丁，
   且必须遵守第 8 条。
2. **默认线只在 Bundle。** 默认值在 Platform Bundle（`bundles/platform/*.toml`，按
   `--platform-bundle` > state > 唯一 `default = true` 选择）与 Product Bundle（`bundles/product/<产品>/<产品>@<系列>.toml`，
   非默认 Tag 为 `<产品>-<tag>@<系列>.toml`）中合并，优先级 Product > Platform。组件线写
   Product Bundle 顶层，依赖线写 `[deps]`。不要在产品 / 组件 Recipe 里重复默认值。
   Product Bundle Header 固定为 `product` / `series` / `package_name` / `tag`，不写旧的
   `package` / `name` / `default`。平台差异写 `[target...]`，不要用 Recipe 平台声明表达
   发行版默认。
3. **不造未验证的线。** 每条线都要有 `source.toml` 地址和查询规则（`[upstream]`，
   或按线引用的 `[upstreams.<名字>]`；多 upstream 示例见 `packages/dep/libpq/source.toml`），
   并且通过 `audit`、`plan`、`install`。“能写进 source”不等于“已验证”。
4. **不新增没要求的参数。** 用户没说的 CLI 参数、domain 段、配置项不要顺手加。
5. **`audit` 必须清零。** 新增或修改 component / dep recipe 后，上游选项必须全部处置成
   `configure`、`features` 或带理由的 `ignored`；不许留未处理项。
6. **`prepare` 必须幂等。** 构建可能重跑，第二次执行不能因为第一次留下的文件失败。
7. **只改对应层。** 构建参数写 Recipe，默认选择写 Bundle，版本和地址写
   `source.toml`，包身份和允许的线写 `package.toml`；不要把职责混在一起。
8. **`pin` 只在确有特殊兼容原因时使用，并写全说明。** `pin` 不是让测试通过的工具：
   - 只有当前线内最新补丁与目标系列确实不兼容（有上游版本要求、configure 检查或实际
     编译错误为证），且 catalog 没有其他可用兼容版本线时，才允许 pin 到同线内已存在
     且兼容的旧补丁；`pin` 引用的版本必须在 `source.toml` 中存在。
   - 禁止为了绕过构建失败、掩盖依赖不兼容、省事或“先让它编过”而 pin；禁止通过删除
     catalog 版本、修改版本数据或放宽约束来规避问题。
   - 每个 `pin` 旁必须写注释，说明：①最新补丁为什么不兼容（具体版本要求或错误）；
     ②目标系列为什么不能换到其他线；③为什么 pin 的旧补丁兼容；④catalog 仍保留新补丁
     给哪些系列。缺少说明的 `pin` 视为不合规。
   - `pin` 只写在确实受影响的系列 Bundle，不做全系列 / 全局 pin；同一产品系列默认
     Bundle 和变体 Bundle 需要固定到同一兼容补丁时保持一致。
   - 汇报时必须单列 pin 的理由、位置和 `plan` 解析结果，方便 review 核对。

违反这些规则的改动即使这次构建成功，也会在换系列、换线或重装时失败。

### 可选做法：把包内知识留在 `share/`（不强制）

如果改动里积累了值得回顾的使用方法、配置、补丁 / 变体差异或验证结果，可以按
[ADD-RECIPE.md](../design/ADD-RECIPE.md) §1.1 把它们留在对应包的 `share/` 里：
`NOTES.md` + 按需 `.example` 配置模板 + 可运行测试脚本。**这是可选做法，不是强制
约束**；目的是让知识跟着包走，以后人和 agent 打开包就能回顾，减少重复摸索和重复沟通。

- 包类型目录：产品 `packages/product/<产品>/share/`、组件
  `packages/components/<产品>/<名字>/share/`、依赖库 `packages/dep/<名字>/share/`、
  工具 `packages/tools/<名字>/share/`；
- 常见内容：systemd unit / drop-in / `EnvironmentFile`、运行时库加载
  （`LD_PRELOAD`、`MALLOC_CONF` 等）、工具补丁 / 变体说明（如 meson 打补丁与不打
  补丁两类）、踩坑和实测结果；
- 建议各包写自己的内容，避免把某个产品的配置混到另一个包的 `share/` 或手册里（例如
  PHP 的文档和 `share/` 通常不写 GreatSQL 的 my.cnf / systemd）；
- `share/` 不随 install 复制进安装树。

## 4. 动手前先读

- recipes 四层模型和硬约束：[`../design/README.md#recipes`](../design/README.md#recipes)
- recipe 字段、`ctx`、bundle 字段：[`../design/CONTRACT.md`](../design/CONTRACT.md)
- 新增 / 更新版本线、补丁、下载地址：[`../design/ADD-RECIPE.md`](../design/ADD-RECIPE.md)
- 上游开关盘点和默认值判据：[`../design/FEATURES.md`](../design/FEATURES.md)
- 产品 profile、`post_install`、入口模板：[`../design/PRODUCT.md`](../design/PRODUCT.md)
- 可选：包内使用配置与知识留存（`share/`）：[`../design/ADD-RECIPE.md`](../design/ADD-RECIPE.md) §1.1
- 产品域 `sapi` / `thread_safety` / `modules`：[`../design/DOMAIN.md`](../design/DOMAIN.md)

只改一个默认值时，也要先确认这条线在 `source.toml`、消费方 `package.toml` 约束和产品
约束里都存在。

## 5. 任务路由

| 任务 | 先读 | 再动手 |
| --- | --- | --- |
| 加一个 PHP 扩展 / PECL 组件 | [EXAMPLES.md](EXAMPLES.md) 例 1 | 组件包（`package.toml` + `source.toml` + Recipe） + Bundle `[component_options]` |
| 把 bundled 扩展改成 shared | [EXAMPLES.md](EXAMPLES.md) 例 2 | `add` 或 Bundle 的 `mode` |
| 把某个扩展设为默认安装 | [EXAMPLES.md](EXAMPLES.md) 例 7 | `[component_options]` + `[default_components]` |
| 换依赖的默认版本线 | [EXAMPLES.md](EXAMPLES.md) 例 3 | Product Bundle 的 `[deps]` |
| 某系列不能用线内最新补丁 | [PLAYBOOK.md](PLAYBOOK.md) 2.8 + 本页第 3 节第 8 条 | 同线兼容 `pin` + 说明 |
| 新增组件版本线 | [EXAMPLES.md](EXAMPLES.md) 例 4 | `source.toml` + `package.toml` 的 `[compat]` |
| 给 nginx 加模块 | [EXAMPLES.md](EXAMPLES.md) 例 5 | `packages/components/nginx/` + Bundle |
| 可选：记录新增产品 / 组件 / 依赖库 / 工具 / 运行配置的知识 | [ADD-RECIPE.md](../design/ADD-RECIPE.md) §1.1 | 对应包自己的 `share/`（`NOTES.md` + 按需 `.example` + 测试脚本） |
| 改下载源 / 代理 | [EXAMPLES.md](EXAMPLES.md) 例 6 | `source.toml` 或项目配置 |
| 不知道该改哪一层 | 本页第 6 节 | 按「改哪里」表定位 |

流程和验收分别见 [PLAYBOOK.md](PLAYBOOK.md)、[VALIDATION.md](VALIDATION.md)；容易犯的
错误见 [PITFALLS.md](PITFALLS.md)。

## 6. 改哪里

| 需求 | 改哪里 |
| --- | --- |
| 加组件 / 扩展 | `packages/components/<产品>/<名字>/` + Bundle 的 `[component_options]` |
| 改默认组件 | `bundles/product/<产品>/<产品>@<系列>.toml` 的 `[default_components]` |
| 改默认依赖线 | `bundles/product/<产品>/<产品>@<系列>.toml` 的 `[deps]` |
| 某系列固定同线兼容补丁（`pin`） | 受影响系列 Bundle 的 `[deps]` / 组件声明写 `{ version = "...", pin = "..." }` 并写全说明；先按第 3 节第 8 条确认确有必要 |
| 改组件默认 feature | Bundle 的 `[component_options.<组件>."<作用域>"]`；组件自己的固定参数才改 Recipe |
| 改依赖默认 feature / variant | Bundle 的 `[dep_options.<槽>."<包@包线>"]` |
| 加版本线 | 对应包 `source.toml` + 消费方 `package.toml` 的 `[compat]` / `[components.<名>.deps]`（单系列扁平，多系列 `."<系列>"`） |
| 升补丁 | 只改对应包 `source.toml` 的补丁数组（或 `phprt catalog update`） |
| 改下载地址 | 只改对应包 `source.toml`，按跳转规则写最终地址 |
| 加产品 | `packages/product/<产品>/` + `bundles/product/<产品>/` + `source.toml` |
| 可选：记录产品 / 组件 / 依赖库 / 工具的使用材料、知识和测试 | 对应包各自的 `share/`（`NOTES.md`、按需 `.example`、测试脚本），一般只写本包内容；见 `ADD-RECIPE.md` §1.1 |
| 改构建后动作 | 产品 `_profile.star` 的 `post_install` |

补充：

- `[default_components]` 只在没有 state 的首次安装时铺进方案。已有项目要加组件，用
  `phprt add <安装目标>@<系列> <组件>`，不要指望改 Bundle 后自动生效。
- `[component_options]` 只决定组件被选中时用什么 Options，不会让组件默认安装；外部组件
  作用域是版本线，bundled 组件作用域是产品系列。
- `[default_components]` 只写默认安装集合（条目 `{}`），且必须是文件最后一个表。
- 改产品入口、工具版本、安装后写文件，才动 `_profile.star`；不要把默认版本线写进去。

## 7. 输出要求

改完向用户汇报时，至少给出：

1. 改了哪些文件，每个文件改了什么；
2. 跑了哪些命令，按原顺序；
3. 命令的实际输出：`audit` 是否清零、`plan` 选了哪条线和补丁、`install` 是否成功；
4. 验证结果：`phprt show <安装目标>@<系列>` 的状态、目标二进制或扩展是否真的可用；
5. 没做到的部分和原因，不要用“应该可以”代替实际输出。

`audit`、`plan`、`install` 的验收清单见 [VALIDATION.md](VALIDATION.md)。
