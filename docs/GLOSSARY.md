# 名词字典

这份文档只解释词义，不讲流程。流程看 [DESIGN.md](design/DESIGN.md) 和 [FLOW.md](manual/USER.md)；
字段定义看 [CONTRACT.md](design/CONTRACT.md) 和 [STATE.md](manual/USER.md)。

## 1. 三层对象

| 词 | 意思 | 例子 |
| --- | --- | --- |
| 产品 | 被构建的成品，装进自己的安装树；逻辑 Product 仍决定 Recipe / Component / Package 归属 | `php`、`nginx` |
| Product Bundle | 仓库维护的一个产品形态配置，固定 Header `product` / `series` / `package_name` / `tag`，放在 `bundles/product/<产品>/` | `php@8.6.toml`、`php-zts-embed@8.6.toml` |
| 安装目标（`target_name` / `requested_target`） | 由逻辑 Product 与 Bundle `tag` 生成的不带 `@系列` 的用户目标：default 为 `product`，否则为 `{product}-{tag}`；完整目标是 `target_name@series` | `php`、`php-zts-embed` |
| 组件 | 产品的组成部分；PHP 的扩展是组件 | `curl`、`swoole`、`zlib` |
| 依赖库 | 组件或产品需要的外部 C 库，有自己的版本线 | `openssl`、`libcurl`、`zlib` |

同一个名字可以既是组件又是依赖库：`openssl` 组件是 PHP 内置扩展（源码在产品
tarball 里），`dep:openssl` 是要单独下载编译的库。命令里靠前缀区分：
`component:openssl` 和 `dep:openssl`。

**bundled（内置组件）**：产品源码包里自带的组件，如 PHP 的 `zlib`、`mbstring`。
它没有自己的源码版本，`state.components[name].version` 记的是产品补丁。
**external（外部组件）**：有自己源码和版本线的组件，如 `swoole`、`xdebug`。
**依赖槽**：依赖在方案里的名字，如 `zlib`；`needs`、`dep:`、state `deps` 的 key 和
`--dep` 左边都用它。
**源码段**：`source.toml` 的 `[versions]` 段，按上游项目命名，如 `zlib-ng`；版本和补丁挂在这里。
**具体包**：recipe 文件名，也是构建目录、安装前缀和构建签名，如 `zlib-ng-compat`。
包默认从同名源码段取版本，写 `CATALOG` 时共用别的段。
**provider**：包名和依赖槽不同、用 `PROVIDES` 声明填槽的 dep 包，如 `zlib-ng-compat`
填 `zlib`。
**provider-only 槽**：没有同名包和同名 catalog 段、只由 provider 填充的依赖槽，如
`jpeg` 由 `libjpeg-turbo` 填；包和源码段同名，槽仍是 `jpeg`。
**opt 条目**：依赖库在共享存储里的一份构建产物，路径
`<opt>/<包名>-<build_id 前 8 位>/`；条目按 `build_id` 内容寻址，跨产品复用。
**build_id**：`build.json` 内容的 sha256，标识一次依赖构建的输入（版本、形态、命令、
环境、工具和依赖的 build_id）；是本地产物引用，不进 state / scheme。
**不区分变体的 dep**：recipe 声明了 Build Flow 但没写 `shared` / `static` 的依赖，
没有 `.a` / `.so`（如纯 Lua 数据包）。只构建一份，`build.json` 的 `variant` 为空，
按主 unit 的变体解析它自己的 `{dep:名字}`。
**组件约束（`constraints`）**：组件用 `conflicts()` 声明的一条组合冲突：`when`
（目前是组件的某个 mode）成立时，`fact` 描述的父产品状态不允许出现；`fact` 可以
是链接选择（`unit=parent` 对 `dep` 用 `shared` / `static`），也可以是线程模型
（`unit=parent` 的 `thread_safety`，在 PHP 的 `nts` / `zts` 里禁止某个值）。只做
校验，命中就报错；不改请求、不换变体或线程模型，也不进构建身份。规则按 `id`
断言和展示。

## 1.1 Toolchain 与 Linker

| 词 | 意思 |
| --- | --- |
| recipe `toolchain(...)` | 产品系列 recipe 里的编译器版本档位（gcc / gxx 及每档 flags），只探测、选档、合并参数 |
| 能力表 | `packages/toolchain.toml` 的 `[linkers.*]`：有哪些具名 Linker、探测哪个可执行文件、允许哪些平台 |
| 接入声明 | 同一个文件的 `[flow.<flow>.linker]`：每种 Build Flow 用哪个 method 注入，参数是什么 |
| 偏好（Preference） | bundle 全局 `[toolchain]` 的 `linker` / `linker_fallback`；按链取第一个可用项，缺首选不算错误 |
| 强制（Requirement） | `--linker <名字>`；只尝试这一个值，缺工具报错，不回落 |
| `system` | 保留值：不注入、不探测、不装包，跟随编译器 / 发行版默认；不写进能力表 |

Linker 的名字和驱动值（`bfd` / `mold`）是两件事：探测命令写在能力表，Rust 不出现
Linker 名和 `-fuse-ld=` 字面量。

## 2. 版本三件套

| 词 | 意思 | 谁管 |
| --- | --- | --- |
| 系列 | 产品的主版本，如 `8.5` | 命令行目标 `php@8.5` 或 `php-zts-embed@8.6` |
| 版本线（line） | 组件 / 依赖库的版本区间，如 openssl 的 `3.5`；provider 的 state line 是源码段的包线（`2.3`），逻辑线由 `PROVIDES` 求交 | recipe 的 `LINES`、bundle 的默认线、`--dep SLOT=LINE` |
| 补丁（patch / version） | 线里的具体版本，如 `3.5.9` | 只来自 catalog |

易混点：

- **line 不是 version**。`openssl=3.5` 是选线；`--dep openssl=3.5.9` 是钉补丁。
  换线时必须丢掉同名的旧补丁，不允许 `line=3.5` + `version=4.0.x`。
- catalog 的一条线是一个补丁数组，默认取最大版本；旧补丁留在数组里，`--lock` 和
  `scheme --lock` 按版本从数组里取源码（见 [LOCK.md](manual/USER.md)）。
- `version` 不参与依赖闭包求解：它只影响最终选哪个 artifact（version / url /
  sha256）和构建元数据，不改 `needs` / `features` / `tools`（契约见 [LOCK.md](manual/USER.md) §3.2）。

## 3. 挂载方式：mode / fold / standalone

**mode** 是组件怎么挂到产品上，写在方案里，由产品 profile 定义：PHP 有
`static` / `shared`，nginx 有 `static` / `dynamic`。mode 声明里的 `strategy` 字段
才决定构建策略，只有两种：

| strategy | 含义 | 加/删它时 |
| --- | --- | --- |
| fold | 组件只贡献 configure 参数和源码，**编进产品本体** | 产品整个重编 |
| standalone | 产品编完后，组件按自己的 `steps` 单独编 | 只编组件，不重编产品 |

所以“静态添加 `zlib`、`mbstring` 当然是一次编译 PHP”：`static` → fold → 产品
configure 参数变了 → PHP 整个重编。`shared` → standalone → 只多编一个扩展。
这就是 `add` / `remove` 里 fold 组件要弹重编警告、standalone 组件不弹的原因。

不要凭产物形态猜 strategy：nginx 的 `dynamic` 产出 `modules/*.so`，但 strategy 仍是
`fold`，加删它要重编 nginx。

## 4. 方案与选择

| 词 | 意思 |
| --- | --- |
| Product Bundle Tag | Bundle 的 `tag` 字段，`default` 是保留 Tag；同一逻辑 Product / Series 可用多个 Tag 表示不同产品形态 | `default`、`zts-embed` |
| 方案（scheme） | 当前要构建的组件集合 + 每个组件的 mode / feature / dep 转授；存在 `state.components`，是权威来源 |
| 选择（Selection） | 一次解析用的方案视图：CLI 方案列表 / `--component` 与 State 显式 Options、Bundle 默认合并后的结果 |
| Options | bundle 里按作用域声明的默认 mode / feature / dep 转授 / variant：`[component_options]`、`[dep_options]` |
| migrated 快照 | 旧 State 升级时按原作用域保存的兼容 Options；同作用域生效、换线不继承，`show` 标明来源 |
| 默认组件 | bundle 里 `[default_components]` 的集合；首次安装时铺进方案 |
| feature | 组件自己的编译开关（如 openssl 的 `argon2`）；dep 的 feature 通过 `dep:NAME[feature]` 转授，`dep:NAME[-feature]` 显式关闭 |
| 完整方案列表 | `install` 的第二个位置参数，**替换**整个方案，不与默认集合并 |

## 5. 闭包与求解

| 词 | 意思 |
| --- | --- |
| 闭包（desired closure） | `plan::resolve` 从产品出发按 `needs` / feature 展开出来的全部节点；构建期工具在下载前按节点单独解析，只有闭包里的名字才可能成为 pin |
| order | 闭包的拓扑构建顺序；产品在前，standalone 组件在产品之后 |
| bindings | `state.bindings`，用户显式钉过的版本线；不含 bundle 默认线 |
| Effective Pins | 闭包 ∩ state 生成的 `lines` + `versions`，是 resolver 的锁定输入 |
| pin | 对单个节点的锁定：line pin（选线）或 version pin（选补丁） |
| stale binding | 已删除组件或闭包外节点留在 `state.bindings` 里的历史记录；解析时按闭包过滤，`remove` 时按闭包收窄 |
| 两遍解析 | 第一遍按 CLI / bindings / bundle 取线算闭包；第二遍把 state 的 line / version 纳入 pins 重算（见 [LOCK.md](manual/USER.md) §3.2） |

## 6. 落盘

| 词 | 意思 |
| --- | --- |
| state.json | `.phprt/<安装目标>-<系列>/state.json`；方案、每个节点的 line / version、`bindings`、`installed_version`，以及 `product` / `series` / `target` / `tag` / `package_name` 身份 |
| installed_version | 哪棵安装树是当前基准；产品补丁默认复用它 |
| 安装树 | `.phprt/<安装目标>-<补丁>/`，一个安装目标多棵时按 `installed_version` 区分 |
| 完成标记 | 安装树里的 `.phprt-installed`；字段 `version` / `target` / `product` / `series` / `tag` / `package` / `scheme` / `resolution` / `scheme_cmd`，用于重复安装判定、身份校验和指纹比对 |
| resolution digest | 固定节点排序 + line + version + sha256 的哈希；版本变了才会判“解析结果不同” |

## 7. 构建环境

| 词 | 意思 |
| --- | --- |
| 构建环境 | 编译命令在哪里执行：宿主，或一个 OCI 构建实例 |
| 构建镜像 | 从 Registry 拉取、解包到用户级缓存的 OCI 镜像；`buildimages add` 管理 |
| 构建实例 | 镜像 rootfs 的副本 + 已装工具 + 运行时容器；`--image` / `--instance` 选择，用户级全局对象 |
| `state.build` | state.json 里记录构建环境的段：`mode` / `image`（digest）/ `image_ref` / `runtime` / `instance`；没有这段表示宿主构建 |
| build signature | 进方案指纹和节点签名的 `host` 或 `oci:<digest>`；实例名不参与 |

## 8. 命令面速查

| 词 | 意思 |
| --- | --- |
| `install` | 解析 + 下载 + 编译 + 写 state；可带完整方案列表 |
| `add` | 把组件加进方案并**立即构建**（不是只改 state） |
| `remove` | 把组件移出方案、删产物、按最终闭包收窄 `bindings` / `deps` |
| `update` | 保持 Scheme 和 line，只把产品补丁升到 catalog 当前 |
| `plan` / `graph` | 只读解析，不写 state |
| `scheme` | 导出已保存方案；`--lock` 附精确补丁（走两遍解析） |
| `--lock` | 把闭包内、state 有记录的节点锁到实际补丁；缺旧补丁报错不回落 |
| `--reinstall` | 按已安装的方案和版本线重装，旧安装树先备份 |
| `--reset` | 忽略已安装的组件和版本选择，按当前默认配置重新安装 |
| `--force` | `add` / `remove` / `buildimages` 跳过覆盖确认和重编确认 |
| `--downloads` / `--offline` | 只下载到缓存 / 只用缓存不联网 |
| `buildimages` | 管理构建镜像和实例：`add` / `list` / `use` / `rm` / `rm-instance`；不参与版本解析 |
