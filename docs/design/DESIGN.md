# phprtv3 框架

这是设计文档的主入口。它从框架角度说明 phprtv3 由哪些层组成、每层只回答什么问题、
彼此如何约束；recipe 字段、命令语法、输出格式分别写在各子文档里，见第 14 节。

## 1. 起点：v2 是单版本式方案

v2 的组织方式是「一个 PHP 版本 = 一整套 recipe」：

```text
php8.5.star
├── PHP 版本 + 下载地址
├── 依赖库版本 + 下载地址
├── 扩展版本 + 下载地址
└── 全部编译参数
```

只支持一个 PHP 版本时够用，扩大支持范围后暴露四个问题：

| 问题 | 表现 |
| --- | --- |
| 重复开发 | 支持 8.2 就复制一份 8.5 的声明，改版本号、改包名；7.4 的 openssl 参数不同，再复制一份 |
| 版本焊死 | 依赖版本写在 recipe 里，一份 recipe 只能表达「openssl 3.5.9」。想换 4.0 或升 3.5.10，只能改 recipe 或再加一份 |
| 兼容关系无处安放 | “PHP 8.5 能用哪些 openssl 线”只存在于作者当时抄了哪个版本，机器无法校验，也无法解释为什么是这个版本 |
| 补丁更新污染声明 | 安全更新只改补丁号，但它和构建参数混在同一份文件里，每次更新都要重新 review 整个 recipe |

根因是把四种寿命不同的信息写在了一起：

- 兼容关系（按版本发版节奏变）
- 默认策略（偶尔变）
- 具体补丁和下载地址（每次上游发版都变）
- 本次构建的临时选择（每次命令都变）

v3 把它们拆开，同时把“只服务 PHP”推广成“产品 / 组件 / 依赖库”三层。

## 2. 目标与非目标

**目标：把四种信息拆开，每种只有一个来源；同一套模型能构建 PHP 之外的产品。**

| 目标 | 判据 |
| --- | --- |
| 新增产品系列不复制依赖 recipe | 加一个系列只新增该系列自己的声明 |
| 依赖线由约束求交决定 | 兼容关系写在 recipe，默认线写在 bundle，当前选择来自 state / CLI |
| 补丁号只来自 catalog | recipe 不写补丁号；bundle 只用声明性 `pin` 引用 catalog 已有补丁固定当前 Bundle；state 记录装过的版本，`--lock` 用它精确复用（源码仍取 catalog） |
| 产品之间不互相绑定 | 一个可执行文件 `phprt`，一份下载缓存，安装树按产品隔离 |
| 组件挂载方式由产品定义 | PHP 的 static/shared 和 nginx 的 static/dynamic 走同一套模型 |

**非目标：**

- 不做跨产品共享安装树；每个安装目标一份 `.phprt/<安装目标>-<版本>/`。
- 不做默认版本、当前产品、`phprt.toml` 项目清单；`phprt.toml` 不记录产品、版本或组件
  选择（catalog 交互开关见 [CATALOG-MODEL.md](CATALOG-MODEL.md)）。
- 不做一条命令安装多个产品。
- 不生成独立 lock 文件；补丁复用与 `--lock` 见 [LOCK.md](../manual/USER.md)。
- 不做交叉编译、`--static-all`。

## 3. 四层数据

| 层 | 文件 | 只回答 |
| --- | --- | --- |
| package + source | `packages/**/package.toml`、`packages/**/source.toml` | 包身份与约束；这条线有哪些补丁、从哪下载 |
| recipe | `packages/product/**`、`components/**`、`dep/**`、`tools/**` 的 `*.star` | 怎么编译、允许哪些线、需要哪些依赖和构建期工具 |
| bundle | `bundles/platform/*.toml`、`bundles/product/<产品>/<产品>@<系列>.toml`（或 `<产品>-<tag>@<系列>.toml`） | 默认用哪条线、当前 Bundle 可选固定哪个补丁（`pin`）、默认装哪些组件、默认选哪些 target；按平台条件覆盖 |
| state | `.phprt/<安装目标>-<系列>/state.json`（工具目录在项目根下，默认 `.phprt`，可配置） | 本机这次实际选了什么、装到哪一步 |

优先级从低到高：source/package < recipe < bundle < state < CLI。用户命令里的主线补丁检查
直接写回 `packages/**/source.toml`（追加，不删除），见 [CATALOG-MODEL.md](CATALOG-MODEL.md)。

Bundle 分为 Platform Bundle 和 Product Bundle，优先级 Product > Platform：Platform Bundle
（`bundles/platform/*.toml`）按 `--platform-bundle` > `state.platform_bundle` > 唯一
`default = true` 选择；Product Bundle
（`bundles/product/<产品>/<产品>@<系列>.toml` / `<产品>-<tag>@<系列>.toml`）由
`ProductBundleIndex` 索引，按安装目标 `target_name@series` 选择，固定 Header 为
`product` / `series` / `package_name` / `tag`，不存在没有 default 就自动选其他 Bundle
的规则。默认版本线只在 Bundle 里写一处。

平台条件由 `src/platform.rs` 的 `PlatformContext` 统一判断：编译目标来自 `build.rs`
生成的 `OUT_DIR/phprt_target.rs`，发行版事实来自当前执行环境的
`/etc/os-release`（OCI 转发后就是容器自己的文件）。Bundle 的 `[target...]`、
Recipe 的 `PLATFORM` / `LINES.<线>.platform` / `requires.platform` 都通过它匹配；
`bundle.rs`、`bind.rs`、`recipe.rs` 不各自读取发行版文件。`images.toml` 的家族匹配
复用同一套 os-release 解析，但读的是镜像 rootfs。

Tool / Toolchain 不新增层：Tool 的 recipe 在 `packages/tools/`、源码版本走各自包的
`source.toml`，构建产物放在 `.phprt/build/tools/`（可重建缓存，不进 state 的产品身份）。
Toolchain 的编译器档位是产品 recipe 的字段，只探测和合并参数；Linker 与编译器族的 LTO 配方在 `packages/toolchain.toml`，Linker 跟随编译器族（`[compilers.<族>] linker`），`--linker` 强制指定，LTO 开关像 Strip 一样分 Build Environment / Product 两个作用域：Platform `[toolchain.lto]` 只给 Build Environment 默认，Product 默认只由 Product Bundle `[product_build.lto]` 决定（不写按关闭），state 与 `--lto` / `--lto-build-environment` 分别决定两个作用域；recipe 顶层 `lto = "on" | "off" | "self"` 可声明节点跳过 LTO 或由 recipe 经 `ctx["lto"]` 管理上游开关。构建环境（`phprt buildimages`）
是执行层，不进这四层，见 [BUILD-IMAGES.md](../manual/OCI.md)；`packages/images.toml`
只放镜像家族 `[families.*]` 和包名映射 `[package_maps.*]`，后者同时服务宿主模式的
安装提示，见 [HOST-COMMANDS.md](../manual/USER.md)。把安装树产出为运行镜像仍是方案，
见 [plan/RUNTIME-IMAGE.md](../plan/RUNTIME-IMAGE.md)。用户侧只查闭包组件主线的补丁，
维护者做全量更新，见 [CATALOG-MODEL.md](CATALOG-MODEL.md) 和
[CATALOG-UPDATE.md](CATALOG-UPDATE.md)。

## 4. 三个核心概念

### 4.1 线（line）与补丁（patch）

```text
线   8.5 / 1.29 / 6.2 / 3.5
补丁 8.5.12 / 1.29.8 / 6.2.5 / 3.5.9
```

- 用户和 recipe 只写线；补丁只写在 catalog。
- 换补丁不改 recipe、bundle；state 只跟着记录实际装过的版本。
- 一个产品有多个系列时，每个系列一份产品 recipe、一份 state、一棵安装树。

### 4.2 兼容性归产品与组件，不归库

- dep（OpenSSL、libcurl、PCRE2）只描述库本身，不声明属于哪个产品。
- 产品 recipe 的 `LINES[系列]` 约束自己的依赖线。
- 组件 recipe 的 `LINES[线].product` 约束支持哪些产品系列，其他 key 约束依赖线。
- bundled 组件用 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 约束同名 / 不同名依赖。
- 默认线只在 bundle；显式线来自 state / CLI。

### 4.3 绑定（binding）

一次安装对每个组件、依赖库选一条线，求解结果是 `Bindings`：

```text
swoole = 6.2
openssl = 3.5
libcurl = 8.23
```

绑定不写进 recipe；安装成功后把用户显式指定的部分写进 `state.bindings`。

依赖绑定可以带 provider 包：`zlib = zlib-ng-compat@2.3`。`zlib` 是依赖槽，
`zlib-ng-compat` 是具体包，`zlib-ng` 是 catalog 里的源码段。包名是构建目录和安装前缀，
源码段是版本和补丁的来源，两者由 recipe 的 `CATALOG` 关联。provider 用 `PROVIDES`
声明能填的槽和兼容的逻辑线，见 [PROVIDER.md](PROVIDER.md) 和
[CONTRACT.md](CONTRACT.md) §4.1。

### 4.4 产品域（domain）

线 / 补丁决定“用哪个版本”，feature 决定“组件内部怎么编”，domain 决定“产品本次
生成哪些目标、用哪种线程模型”：

```text
PHP:   sapi = cli / fpm / embed；thread_safety = nts / zts
nginx: modules = http_ssl / http_v2 / http_stub_status
```

- `domain` 按能力分段，段名就是命令行参数名（`sapi` → `--sapi`）。
- 条目名、configure 参数、产物和可选配置项由产品系列自己的 recipe 声明；
  通用层不硬编码产品名或段里的名字，产品模块只写“怎么解读”。
- PHP 的其余 configure 选项用 `--configure` 直接透传，追加在段参数之后；
  这条入口属于产品能力，不是 domain 段，见 [PHP-CONFIGURE.md](../manual/PHP.md)。
- FrankenPHP 的 `domain` 是产品输入表（`php_path` → `--php-path`），不是多选段；
  校验和 PATH 注入由 `src/domain/frankenphp.rs` 负责，见 [FRANKENPHP.md](../manual/PHP.md)。
- 默认选择只在 bundle 的 `[段名] default`；产品 recipe 不写默认值。
- 实际选择按 `CLI --段名 > state.sections.段名 > bundle 默认值` 决定；三者都没有时
  报错，不擅自挑一个。
- 选中的条目应用 `flags` 和 `artifacts`，允许自己的 `config`；未选中的条目
  应用 `disable_flags`，不接受配置。
- 段声明逐系列写完整，不放进 `_profile.star`，也不做共享常量；版本差异直接暴露在
  对应系列文件里。
- 选择参与 state、scheme、方案指纹和 plan 输出，规则见 [DOMAIN.md](DOMAIN.md)。

## 5. 求解流程

### 5.1 确定产品和系列

```bash
phprt install php@8.5 --sapi="cli"
```

产品、系列都来自命令行的唯一目标。没有默认产品，也没有“当前产品”。
`--sapi` 只决定构建哪些目标，不改变产品 / 系列。

### 5.2 建立初始选择

组件和依赖线的版本选择：

```text
CLI --component version: / --dep
  > state.bindings
  > 系列 Bundle
  > 产品默认 Bundle
  > 全局 Bundle
  > 组件只有一条线时直接用
  > 约束求交后唯一候选
```

产品域独立选择：

```text
CLI --sapi / --thread-safety / --modules / --configure
  > state.sections.段名 / state.thread_safety / state.configure
  > bundle 的 [段名] default

CLI --php-path > state.inputs.php_path（必填缺失直接报错）
```

### 5.3 校验并求约束交集

- 组件的 `LINES[线].product` 必须包含当前系列；不满足时显式选择报错，bundle 默认在
  只有一个候选时自动切换。
- 自动选线先排除当前平台不支持的 `LINES[线].platform`；CLI / State / Bundle 显式
  指定不支持的线直接报错，不静默换线。
- 产品 `LINES[系列]`、组件的 `LINES[线]`、`PRODUCT_LINES`、`PRODUCT_DEP_LINES`
  共同约束每条依赖线，取交集。
- 选中 provider 时，`PROVIDES[包线][依赖槽]` 必须和这个交集有非空交集。
- 交集为空、或显式 pin 不在交集里，报错并列出候选。

### 5.4 注入上下文并构造目标

Rust 把产品名、系列、补丁、绑定和依赖记录注入 `ctx`，调用 recipe 的 `target(ctx)`；
产品 recipe 的版本和下载地址默认由 catalog 注入；catalog 没有产品段时（FrankenPHP）
用 recipe 里的 `version`，没有源码包，也没有下载地址。构建目标的选择在 recipe 求值之后
注入 Registry，不进入 `ctx`，recipe 只声明 target 本身。

### 5.5 依赖闭包与拓扑

```text
dep → fold 组件 → product → standalone 组件
```

- fold 组件是产品的子节点，只贡献源码路径和 configure 参数。
- standalone 组件在产品之后展开，依赖产品的可执行文件（phpize / php-config 等）。
- 成环检测、DFS 后序、工具依赖只在 standalone 时进 PATH，规则不变。

### 5.6 下载源码

按 catalog 的 URL 下载到共享缓存 `.phprt/downloads/<项名>/`；同一个项目录里
文件名冲突时报错。`--downloads` 在这里结束。

下载之前先做一次只读判定（`build::plan`）：按最终拓扑序算出工具签名和每个依赖的
`build_id`，再查对应 opt 条目是否完整。条目完整的依赖不下载，显示
`复用（跳过下载）`。`--downloads` 不参与判定：它的用途是预取源码供之后离线安装，
仍然全量下载。

判定的工具要求只来自依赖自己（`dep()` 注入的 `make` / `ar` / `ranlib` / `sh`
基线，加上 recipe 声明的工具），不读产品 profile；产品输入也不进依赖的 `PATH`。
同一个依赖在不同产品下因此算出相同的 `build_id`，能直接复用。

### 5.7 解压源码

产品、组件和工具按拓扑序解压到 `.phprt/build/tools/src/<名字>/<源码目录名>` 和
`.phprt/build/build-<安装目标>@<系列>/<名字>/<源码目录名>`；顶层只有一个目录时提升一层。
bundled 组件不单独下载，源码在产品 tarball 里。依赖不在这里统一解压：每个依赖在
自己的 dep 锁内按 `build-session` 解压到
`.phprt/build/deps/src/<包名>/<stem>-<short8>-<opt8>/src`（工作区根放 `build-session`），
不同 `build_id` 工作区隔离。详见 [DEP-STORE.md](DEP-STORE.md) 2.1 与 8。

### 5.8 编译与安装

按拓扑序执行 recipe / profile 生成的步骤；每个节点一份日志、一份签名（依赖的日志带
`short8` 并追加写入，状态由 `build-session` 记录）。
每个 Dep / Tool / Product 用 `build = autoconf(...) / cmake(...) / meson(...) / script(...)` 声明构建方式，
由 `src/flow/` 解释成 configure 和构建命令；Executor 不再按文件名猜清理方式，也不再
执行 recipe 清理命令。非 dep 节点签名变化时，上层删除源码/构建工作目录并重新准备源码
（有源码包重新解压，bundled 组件重新拷贝，无源码包建空目录），再执行命令并写新的
`.phprt-sig`。
产品的 configure 参数包含选中 target 的 `flags` 和配置项，未选中 target 的
`disable_flags`；产物、校验和入口只取选中的 target。
安装树是 `.phprt/<安装目标>-<版本>/`；依赖库不装在产品树里，而是装进内容寻址的
依赖共享存储 `<opt>/<包名>-<版本>-<8 位 build_id>/`，跨产品复用，详见
[DEP-STORE.md](DEP-STORE.md)。全局模式（`--global --prefix <目录>`）下安装树就是
prefix，状态和完成标记也放在里面。

每个依赖节点在执行前获取自己的 dep 锁并在锁内复核 opt 条目：完整的直接复用，不
创建/修改工作区、会话和日志；不完整的先清理未提交前缀残留，再按 `build-session`
恢复或重新准备源码，执行命令并逐步更新会话。依赖不写 `.phprt-sig`，成功后写 opt 的
`build.json` 并置会话成功，失败保留工作区。不同产品由
product 锁隔离，可以并行；同一依赖由 dep 锁串行，见 [DEP-STORE.md](DEP-STORE.md) 8。

Strip 由 Core 在所有构建命令之后统一执行：Dep 在 `build.json` 写入前、Tool 在
`.phprt-installed` 写入前使用 Build Environment Strip；Product / Extension 在
`deploy_libs` 和 `post_install` 后、`verify` 前使用 Product Strip。策略写入
`build.json` / `tool_signature` / marker `inputs`；修改产品树前先使旧 marker 失效。

## 6. 两阶段加载

1. **元数据阶段**：只读 recipe 顶层，拿到产品的系列 / bundled 事实、
   组件的 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES`、顶层 `PLATFORM` 和每条
   `LINES.platform`，用于选线和校验。产品 `PLATFORM` 在这里立即检查；
   组件 / 依赖的顶层平台限制留到最终依赖图形成后检查。
2. **目标阶段**：带着 ctx 求值 `TARGET`，得到具体参数，再构造 `Registry`。
   工具只在被实际解析使用时检查 `PLATFORM`。

元数据阶段不做构建，不读 state；目标阶段不再改版本线。

## 7. 状态：记录方案与实际版本

```json
{
  "version": 5,
  "product": "php",
  "series": "8.5",
  "sections": { "sapi": { "cli": {}, "fpm": {} } },
  "thread_safety": "nts",
  "components": { "swoole": { "line": "6.2", "mode": "shared", "installed": true } },
  "deps": {
    "openssl": { "package": "openssl", "line": "3.5", "version": "3.5.9" },
    "zlib": { "package": "zlib-ng-compat", "line": "2.3", "version": "2.3.3" }
  }
}
```

- `state.components` 是权威方案；`plan` / `install` 都从它出发。
- `state.sections` 保存实际段选择；为空时沿用 bundle 的 `[段名] default`。
- `state.thread_safety` 保存线程模型；为空时沿用 bundle 的 `[thread_safety] default`。
- `state.inputs` 保存产品输入的实际路径（目前只有 FrankenPHP 的 `php_path`）。
- `state.deps.<槽>.variants` 保存依赖实际构建的变体（`shared` / `static`）；
  `state.default_static` 保存上次构建设定的静态意向（`--static`），只影响后续增量
  构建、`add` 的默认挂载方式和主 link unit 的链接方式，不进方案指纹。变体按 link
  unit 需求推导，见 [DEP-STORE.md](DEP-STORE.md) 第 6 节。
- `state.strip` 保存两个独立的有效 Strip 策略：`product`（Product / Extension）和
  `build_environment`（Dep / Tool）；每个范围记录 `enabled`、`tool`（当前 `gnu`）和
  `gnu` 参数。旧 v12 state 迁移后按关闭处理；`--reset` 清空并按当前 Bundle 重新解析。
- `state.lto` 保存两个独立作用域的 LTO 启用策略（`product` / `build_environment`）；
  旧 state 缺失时已安装实例按关闭处理；`--reinstall` 保留、`--reset` 重新采用 Bundle 默认。
- `state.compiler` 保存显式选择的编译器族身份（`gcc` / `clang`、命令、版本、triple、来源）；
  未写表示沿用默认 `CC` / `CXX` 行为；首期只有宿主探测，受管 LLVM 与 Clang LTO 未接入。
- 版本线记录在 state，补丁号记录实际装过的版本。
- 已装版本是否复用、`--lock` 与 catalog 旧补丁保留见 [LOCK.md](../manual/USER.md)；
  state 是版本来源，不新增 lock 文件。
- v3 读取时自动迁移成 v4（拆出 `package`）；更旧的 schema 报错要求重新安装。
- 多产品各自一份 state；`list` 扫描 `.phprt/*/state.json` 汇总。

## 8. 不变量

1. 命令只接受一个 `安装目标@系列`；多产品 = 多条命令。
2. `--component` 和位置方案列表都可以写多个组件（`;` 分隔或重复传参）；`add` 一次只加一个组件。
3. 补丁号只出现在 catalog。
4. 默认线只出现在 bundle；显式线来自 state / CLI。
5. 默认段选择只出现在 bundle 的 `[段名] default`；段条目声明在产品系列 recipe。
6. 同一个产品的多个系列并存，互不影响；不同产品不共享安装树。
7. 失败不写 state；写入是最后一步。
8. 产品 profile 只声明步骤模板、路径和验证命令，不写条件分支。
9. 同一次产品构建里，每个依赖库（dep）只能有一个版本：整个闭包共用同一份
   opt 条目（`<opt>/<包名>-<版本>-<8 位 build_id>/`），不允许同名 dep 按节点出现多个
   版本；不同产品可以复用同一个条目。
   这跟 Tool 不同：Tool 是构建期辅助程序，按节点解析，允许同名多版本并存
   （`.phprt/build/tools/<名字>-<版本>-<签名前 8 位>/`）。

## 9. 演进成本

| 变更 | 要改的地方 |
| --- | --- |
| 升补丁 | catalog 一行 |
| 换默认线 | bundle 一行 |
| 加组件 | `components/<产品>/<名字>.star` + 需要时 catalog |
| 加段条目 | 各系列产品 recipe 的 `domain` + bundle 默认值 + 该版本 configure 参数核对 |
| 加产品系列 | 产品 recipe + bundle + catalog |
| 加产品 | 产品 recipe + bundle + catalog + 需要时新 dep |
| 加依赖线 | catalog + 消费方的约束 |

## 10. 失败模式：宁可报错，不猜

- 未知产品 / 系列 / 组件 / 依赖 / 段条目：直接报错并列出候选。
- 裸名有多个候选：要求写 `kind:name`，产品节点写 `product:<名字>@<版本>`。
- 约束冲突：报冲突的线、可用线，不自动降级。
- 组件契约不支持某个 mode：报支持列表。
- state 与 recipe 不一致：报错，要求改 state 或重新安装。
- 签名变化、源码缺失、产物缺失：重编；命令失败时打印日志末尾，不写 state。

## 11. 仓库中的落点

```text
src/
├── main.rs       CLI、命令分派、状态读写
├── catalog.rs    只读 Catalog（由 SourceIndex 合并构建）
├── patch_check.rs      用户命令的主线补丁检查、询问与写回（CATALOG-MODEL.md）
├── spec.rs       构建选择的通用语法层：名字=属性:值，; / , / [] 切分，不依赖 recipe
├── recipe.rs     两阶段加载、契约校验（含 PROVIDES）、Registry、Selection（组件语义）
├── sections.rs   段选择解析、校验、规范化、scheme/指纹文本
├── domain/       产品域：mod.rs 路由，php.rs / nginx.rs / frankenphp.rs 解释各自的声明
├── bundle.rs     Package Bundle 解析 / 合并 / 平台表 / Options 作用域校验 / 离选校验
├── options.rs    Bundle Options 的作用域键、来源记录与集合表达式合并纯函数
├── platform.rs   PlatformContext：编译目标、OsRelease、cfg 匹配和统一诊断
├── bind.rs       版本线求解、依赖槽与 provider 选择
├── plan.rs       依赖边与拓扑
├── render.rs     plan 的文本 / JSON、占位符展开
├── flow/         Build Flow：autoconf / cmake / script 解释成 configure、构建命令
├── build.rs      构建步骤、环境、运行时整理、验证、入口
├── marker.rs     完成标记、方案指纹、install 判定
├── strip.rs      Strip 策略类型、GNU strip 识别、文件分类和执行
├── compiler.rs   编译器族能力表、宿主选择/探测/冒烟测试、编译器身份
├── lto.rs        LTO 开关策略、配方读取、编译器族/架构/Linker 校验、插件身份
├── manage.rs     add / remove 的现场检查、确认交互、ini 备份、产物删除
├── audit.rs      上游选项盘点
├── state.rs      state.json
├── tools.rs      构建期工具解析（宿主 / .phprt/build/tools / catalog）、版本探测
├── install_tools.rs  读 packages/install-tools.toml：phprt 安装期工具，只挂在产品节点
├── toolchain.rs  编译器探测、档位选择、CFLAGS 合并；dep / tool 编译器要求的检查
├── linker.rs     Toolchain 能力表（packages/toolchain.toml）、Linker 选择与三种注入 method
├── host_commands.rs  宿主包管理器 / 缺命令提示；接收 PlatformContext 的 OsEnvironment，不重复读 os-release
├── buildenv.rs   构建环境调度：镜像选型、实例创建 / 复用 / 锁、命令转发进容器（BUILD-IMAGES.md）；不提前 seed 默认组件；转发时把批次日志目录挂进容器
├── runlog.rs     批次日志：一个任务一个目录，console tee、batch.json、构建日志落点（USER.md §10.5.1）
├── image_family.rs  按镜像 rootfs 识别发行版家族，套用构建环境设置（BUILD-IMAGES.md §9）；复用 OsRelease 解析
├── version.rs    版本区间比较（tool / toolchain 共用）
├── layout.rs     源码 / 安装路径
├── sources.rs    下载清单
└── config.rs     配置加载（内置默认 / phprt.toml / phprt.local.toml）、下载与 catalog 交互配置

`--component` 和 `--dep` 共用 `spec.rs` 的语法层；组件语义在 `recipe::Selection`，
依赖语义在 `lock::DepSpec`（provider / version / source / variant / feature）。

crates/
├── buildimages/  OCI 镜像拉取 / 解包、用户级缓存、libcontainer 实例与 exec（BUILD-IMAGES.md）
├── download/     下载、镜像、分片续传、进度
├── upstream/     上游版本查询、source.toml [upstream] / [upstreams.<名字>] 解析与写回（CATALOG-UPDATE.md）
├── extract/      解压、原子目录、路径安全
├── build/        命令执行、签名、日志、产物检查
├── source/       下载清单类型
├── ui/           进度显示
└── logview/      批次日志查看器：只读 runlog 的根目录，浏览器里按任务列出文件并在线 tail

packages/
├── product/<产品>/         Product Package（package.toml / source.toml / recipe / _profile）
├── components/<产品>/<名字>/ 外部组件包
├── dep/<名字>/            依赖包
├── tools/<名字>/          工具包
├── toolchain.toml         Linker 能力表 [linkers.*]、编译器族与 LTO 配方 [compilers.*]
├── buildflow.toml         Build Flow 接入声明 [flow.*.linker]、[flow.meson.ccwrap]、[flow.*.jobserver]；[jobserver]
├── images.toml            镜像家族 [families.*] + 包名映射 [package_maps.*]
└── defs.star

bundles/
├── platform/fedora43.toml  跨产品共享默认（default = true）
├── platform/debian13.toml  可选非默认 Platform Bundle（--platform-bundle debian13）
└── product/<产品>/<产品>@<系列>.toml  Product Bundle（默认 Tag）
    └── <产品>-<tag>@<系列>.toml       非默认 Tag
```

旧 `recipes/` 已归档到本机 `old_recipes/`（Git 忽略），不参与加载。

`crates/download`、`crates/extract`、`crates/build` 只接收“工作目录 + 命令 + 环境 + 产物”，
不关心产品是 PHP 还是 nginx。`crates/build` 另外接收每个步骤的前置步骤下标（`after`）和
产品独占标记（`exclusive`），由 `src/build.rs` 按节点类型和 needs 算出；分层并发、共享
make jobserver 和档位都在 `crates/build/src/parallel.rs`（行为见
[USER.md](../manual/USER.md) §10.3.1）。

编译器 wrapper 在 `src/ccwrap.rs`：phprt 以 `cc` / `gcc` / `c++` / `g++` / `clang` / `clang++` 的名字运行时
（`<build-dir>/ccwrap/` 下的软链接）不解析命令行，拼好参数后 exec 真实编译器，不碰 jobserver。
软链接布局照 Spack：根目录 `cc`、`c++`，子目录 `tc-gcc/{gcc,g++}`、`tc-clang/{clang,clang++}`；节点的 PATH
前面加根目录和自己工具链的子目录。子目录**不能**叫 `gcc` / `clang`：根目录在 PATH 里，make 4.3 及以下
按 PATH 找 `gcc` 时先命中同名目录，exec 得到 EACCES 就报「gcc: 权限不够」，不接着往后找（make 4.4
会跳过目录）。单元测试 `no_subdir_named_like_a_compiler` 守着这一条。

共享 jobserver 的形式在 `src/jobserver.rs` 选（宿主 make 版本 + `buildflow.toml` 的 `[jobserver]`），
令牌池和份额在 `crates/build/src/parallel.rs`；每个步骤带 `JobserverUse`（编译工具认哪种池、接不上时追加的参数），
由 `src/build.rs` 按节点的 Build Flow 查 `[flow.<名>.jobserver]` 填。
`src/build.rs` 先用原样的节点环境算签名，执行前按推导结果（bundle 默认 + recipe 约束，见
[CONTRACT.md](CONTRACT.md)「编译器 wrapper 策略」）把依赖路径、LTO 和链接参数挪给 wrapper；
行为见 [USER.md](../manual/USER.md) §10.3.2。

## 12. 不在范围内

- 项目清单、当前产品、默认版本；`phprt.toml` 不记录产品、版本或组件选择（见
  [CATALOG-MODEL.md](CATALOG-MODEL.md)）；
- 一条命令构建多个产品；
- 跨产品共享安装树；
- 独立 lock 文件（精确版本复用见 [LOCK.md](../manual/USER.md)）；
- 交叉编译、`--static-all`。

## 13. 走查：`install php@8.5 --component openssl` 为什么是 3.5.9

```text
命令行：产品 php，系列 8.5，组件 openssl（无 version:）
bundle：php@8.5.toml 的 [deps].openssl = 3.5
state：没有显式 binding
catalog：openssl 3.5 → 3.5.9
段选择：bundle 的 [sapi] default = ["cli"]（与选线无关）
```

组件 `openssl` 的 `PRODUCT_LINES["8.5"]` 包含 3.5，所以 3.5 合法；补丁 3.5.9 来自 catalog。

如果用户写：

```bash
phprt install php@8.5 --component openssl --dep openssl=4.0
```

显式 pin 4.0 也在 `PRODUCT_LINES["8.5"]` 里，于是选 4.0.0；如果写 7.4 系列，4.0 不在
允许线里，直接报冲突。

## 14. 架构子文档

本文只保留架构总览。设计域入口是 [README.md](../README.md)，它按 recipes、catalog、
bundle、domain、solver、architecture 分节指向详细文档；全局文档入口是
[../README.md](../README.md)。

| 文档 | 内容 |
| --- | --- |
| [RECIPES.md](RECIPES.md) | recipes 四层模型、硬约束、扩展点 |
| [CONTRACT.md](CONTRACT.md) | recipe 字段、ctx、`LINES`、`PRODUCT_LINES`、profile、bundle、domain |
| [PRODUCT.md](PRODUCT.md) | 产品共享 profile、工具版本区间、toolchain 档位、安装后动作、入口模板 |
| [TOOLS.md](TOOLS.md) | 构建期 Tool 与 Toolchain：host-first / .phprt/build/tools、同名工具多版本、tool-sig、toolchain 档位与构建镜像里的编译器 |
| [DOMAIN.md](DOMAIN.md) | `domain` 段、`--sapi` / `--thread-safety` / `--modules` / `--configure`、默认值、state/scheme 与构建身份 |
| [SOLVER.md](SOLVER.md) | 选线、依赖线交集、依赖边、feature 并集 |
| [SOLVER-SCOPE.md](SOLVER-SCOPE.md) | 激活集合与四阶段职责：约束只来自已选组件、加载期校验范围、闭包缺绑定报错 |
| [CATALOG-MODEL.md](CATALOG-MODEL.md) | catalog 文件、两类使用者、用户侧主线补丁检查、交互与写回 |
| [CATALOG-UPDATE.md](CATALOG-UPDATE.md) | 上游版本查询、source.toml 查询规则（含多 upstream）、catalog 写回与备份、sha256 获取 |
| [PROVIDER.md](PROVIDER.md) | 依赖提供者：源码段 / 具体包 / 依赖槽、`PROVIDES`、state v5、scheme / lock、补丁检查 |
| [FEATURES.md](FEATURES.md) | 上游开关盘点、feature 取舍、默认值判据、`audit` |
| [ADD-RECIPE.md](ADD-RECIPE.md) | 新增产品 / 组件 / 版本线、catalog 地址判定 |
| [PHP-8.6-EXTENSIONS.md](PHP-8.6-EXTENSIONS.md) | PHP 8.6.0 的扩展支持状态与设计理由 |

面向用户的命令、输出、state、构建和 OCI 说明在 `../manual/`；agent 定制步骤在
`../agents/`；未实现方案在 `../plan/`；开发记录在 `../history/`。

## 15. 验收

```bash
cargo fmt --all --check
cargo test --workspace
cargo clippy --workspace --all-targets

cargo run -- install php@8.5 --sapi="cli"
./myphp-8.5 -v
cargo run -- plan php@8.5 --sapi="cli,fpm" --json
cargo run -- install php@8.5 --sapi="cli,fpm" --reinstall --offline
./.phprt/php-8.5.12/sbin/php-fpm -v

cargo run -- install nginx@1.29
./.phprt/nginx-1.29.8/sbin/nginx -V
cargo run -- add nginx@1.29 lua-nginx-module
cargo run -- install nginx@1.29
ls .phprt/nginx-1.29.8/modules/

cargo run -- list
cargo run -- install php@8.5 nginx@1.29   # 必须失败：一次只能一个产品
```
