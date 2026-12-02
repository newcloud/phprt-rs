# 文档分层与发行版手册

状态：已完成（2026-12-02，未提交）。仅作历史；现行行为见
[`docs/README.md`](../../README.md)、[`manual/README.md`](../../manual/README.md)、
[`design/README.md`](../../design/README.md)、[`agents/README.md`](../../agents/README.md)
和 [`AGENTS.md`](../../../AGENTS.md)。本文只记录当时如何重组 `docs/`、制定归档规则和
发行版文档，不改代码、不改 recipes。

## 1. 目标

1. `docs/` 按读者和用途分层，不再让 30 多个文件平铺在根目录。
2. 明确区分「现行行为」「未实现方案」「已完成方案」「一次性记录」。
3. 给用户和 agent 一份可以离线阅读的 recipe 定制手册，并打进发行包。
4. 发行版文档与仓库文档同源：打包时复制，不手写第二份。

目标结构按四个读者入口：

| 入口 | 回答什么 | 进发行包 |
| --- | --- | --- |
| `manual/` | 怎么安装、怎么执行命令、配置怎么写、输出怎么读 | 是 |
| `design/` | 项目的设计：recipes 声明式模型、bundle、catalog、domain、solver、架构 | 是 |
| `agents/` | agent 改 recipes 的约束、步骤、验收、常见错误 | 是 |
| `plan/` + `history/` | 未实现方案、已完成方案、一次性记录 | 否 |

`design/` 同时服务两类 agent：

- 仓库里开发 phprt 的 agent 用设计文档约束实现方向，避免代码偏离设计；
- 用户项目里的 agent 用同一份设计文档判断 recipes 定制是否越界。

用户会让自己的 agent 改 `recipes/` 完成定制，所以设计文档必须随发行包离线可读。

`plan/`、`history/` 只服务开发历史和方案评审，不进发行包。

## 2. 非目标

- 不改变现有文档的技术内容；允许同类文件合并时重组章节、去重、补链接，但命令、
  配置键、实际输出和错误信息必须与代码一致。
- 不改变命令、输出、state、catalog、recipe 契约的行为。
- 不做静态站点、全文搜索或文档版本号。
- 不把中文文档翻译成英文。
- 合并后的手册统一用 `USER.md` / `PHP.md` / `NGINX.md` / `OCI.md` 这类大写文件名；
  其余文件保留现有大写名，减少无意义改动。
- 不在本次引入文档生成器或新的文档格式。

## 3. 现状问题

- `docs/` 根目录平铺 30 多个文件，读者无法判断从哪开始。
- 现行文档、未实现方案、一次性记录混在同一个索引下。
- 部分方案已经落地一部分，但状态仍写成「方案，未实现」。
- `README.md`、`CLI.md`、`FLOW.md`、`DESIGN.md` 都在讲流程，入口重复。
- 发行版目前只计划带 `phprt`、`phprt.toml`、`LICENSE` 和 `recipes/`，没有用户手册。
- plan 里有带空格的中文文件名，命令里不好引用。

## 4. 目标结构

```text
docs/
├── README.md                 # 唯一入口：按角色和任务导航
├── GLOSSARY.md               # 共享名词表
│
├── manual/                   # 使用手册（合并为少量核心文档）
│   ├── README.md             # 阅读顺序、常见任务
│   ├── USER.md               # 通用操作：CLI、配置、流水线、输出、状态、锁、下载、宿主命令、catalog 用户命令、提取等
│   ├── RECIPES.md            # 新增：recipes 快速入门，面向人的文件地图和常见改法
│   ├── PHP.md                # PHP 专用：./configure、扩展、FrankenPHP、xdebug、swoole、gd feature 等
│   ├── NGINX.md              # Nginx 模块安装/配置
│   └── OCI.md                # OCI 容器构建指南（buildimages）
│
├── design/                   # 项目设计，开发 agent 和用户 agent 共用
│   ├── README.md             # 新增：设计入口，带 #recipes / #catalog / #bundle 等锚点
│   ├── DESIGN.md             # 架构总览，原 docs/DESIGN.md
│   ├── RECIPES.md            # 新增：catalog / recipe / bundle / state 的关系与硬约束
│   ├── CONTRACT.md           # recipe 字段契约
│   ├── ADD-RECIPE.md         # 新增/更新 recipe 规则
│   ├── FEATURES.md           # feature 取舍、默认值判据
│   ├── PRODUCT.md            # product profile 定义
│   ├── PROVIDER.md           # provider 机制
│   ├── TOOLS.md              # 构建期工具档位
│   ├── CATALOG-MODEL.md      # catalog 数据模型
│   ├── CATALOG-UPDATE.md     # catalog 自动更新（维护者设计）
│   ├── PHP-8.6-EXTENSIONS.md # PHP 8.6 扩展的设计理由
│   ├── DOMAIN.md             # 产品域（sapi / thread_safety 等）设计
│   ├── SOLVER.md
│   └── SOLVER-SCOPE.md
│
├── agents/                   # 给用户侧 agent 的操作手册
│   ├── README.md             # 硬规则、定位 recipes、任务路由、改哪里表
│   ├── PLAYBOOK.md           # 常见定制的执行步骤
│   ├── EXAMPLES.md           # 新增：常见定制完整示例
│   ├── VALIDATION.md         # 验收命令与判定
│   └── PITFALLS.md           # 常见错误和禁区
│
├── plan/                     # 未实现方案
│   ├── PACKAGING.md
│   ├── DOCS-RESTRUCTURE.md   # 本文
│   ├── RUNTIME-IMAGE.md
│   ├── RPATH.md
│   ├── STATIC-LTO.md
│   ├── SWOOLE.md
│   ├── PHP-EXTENSIONS.md
│   ├── THREAD-SAFETY.md
│   ├── DOMAIN-BUILD-SEPARATION.md
│   ├── FRANKENPHP-DEFERRED.md
│   └── SPEC-DSL.md
│
└── history/                  # 开发历史
    ├── README.md
    ├── completed/            # 已完成方案
    │   └── README.md
    └── notes/                # 一次性验证、设计走查
        ├── BUILDIMAGES-SPIKE.md
        └── GENERIC.md
```

说明：

- `USER.md` 由 `CLI.md`、`FLOW.md`、`OUTPUT.md`、`STATE.md`、`BUILD.md`、`DOWNLOAD.md`、
  `EXTRACT.md`、`HOST-COMMANDS.md`、`LOCK.md` 和 `CATALOG-UPDATE.md` 的用户命令部分合并。
  `STATE.md` 的字段用户也要看，放 manual 可以少一批跨层链接。
- `manual/RECIPES.md` 是**给人看的 recipes 快速入门**：讲清文件地图和常见改法，例如
  「PHP 8.5 想换某个库的主线版本，改 `bundles/php/8.5.toml` 的 `[deps]`，或命令行用
  `--dep` 指定」。更完整的模型和约束链到 `design/README.md#recipes`。
- `PHP.md` / `NGINX.md` / `OCI.md` 是产品专用手册；`PHP-8.6-EXTENSIONS.md` 的扩展矩阵
  进 `PHP.md`，设计理由留在 `design/`。
- `design/README.md` 是设计域索引，用显式锚点分节（`#recipes`、`#catalog`、`#bundle`、
  `#domain`、`#solver`、`#architecture`），每一节再指向 `design/` 里的详细文档。
- `design/` 放项目的设计模型和实现约束：recipes 声明式、bundle、catalog、domain、
  solver、工具档位和架构。它同时是开发 agent 和用户 agent 的判断依据。
- `GLOSSARY.md` 留在根目录，所有入口都可能用到。
- `SPEC-DSL.md` 是未实现草案，只留在 `plan/`。
- 目录名和文件名沿用现有拼写；合并后的手册用大写文件名。

## 5. 文件归属

| 现在 | 落地后 |
| --- | --- |
| `docs/CLI.md` | `docs/manual/USER.md` |
| `docs/FLOW.md` | `docs/manual/USER.md` |
| `docs/OUTPUT.md` | `docs/manual/USER.md` |
| `docs/STATE.md` | `docs/manual/USER.md` |
| `docs/BUILD.md` | `docs/manual/USER.md` |
| `docs/DOWNLOAD.md` | `docs/manual/USER.md` |
| `docs/EXTRACT.md` | `docs/manual/USER.md` |
| `docs/HOST-COMMANDS.md` | `docs/manual/USER.md` |
| `docs/LOCK.md` | `docs/manual/USER.md` |
| `docs/CATALOG-UPDATE.md` 的用户命令部分 | `docs/manual/USER.md` 的「catalog 更新」章节 |
| `docs/BUILD-IMAGES.md` | `docs/manual/OCI.md` |
| `docs/PHP-CONFIGURE.md` | `docs/manual/PHP.md` |
| `docs/FRANKENPHP.md` | `docs/manual/PHP.md` |
| `docs/PHP-8.6-EXTENSIONS.md` 的扩展矩阵 | `docs/manual/PHP.md` |
| `docs/CONTRACT.md` | `docs/design/CONTRACT.md` |
| `docs/ADD-RECIPE.md` | `docs/design/ADD-RECIPE.md` |
| `docs/FEATURES.md` | `docs/design/FEATURES.md` |
| `docs/PRODUCT.md` | `docs/design/PRODUCT.md` |
| `docs/PROVIDER.md` | `docs/design/PROVIDER.md` |
| `docs/TOOLS.md` | `docs/design/TOOLS.md` |
| `docs/CATALOG-MODEL.md` | `docs/design/CATALOG-MODEL.md` |
| `docs/CATALOG-UPDATE.md` | `docs/design/CATALOG-UPDATE.md` |
| `docs/PHP-8.6-EXTENSIONS.md` | `docs/design/PHP-8.6-EXTENSIONS.md` |
| `docs/DOMAIN.md` | `docs/design/DOMAIN.md` |
| `docs/DESIGN.md` | `docs/design/DESIGN.md` |
| `docs/SOLVER.md` | `docs/design/SOLVER.md` |
| `docs/SOLVER-SCOPE.md` | `docs/design/SOLVER-SCOPE.md` |
| `docs/GLOSSARY.md` | `docs/GLOSSARY.md` |
| `docs/plan/*` | `docs/plan/*`，文件名和状态按下节调整 |
| `docs/plan/PHPRT Spec DSL 与 Bundle 配置设计.md` | `docs/plan/SPEC-DSL.md` |
| `docs/notes/GENERIC.md` | `docs/history/notes/GENERIC.md` |
| `docs/notes/BUILDIMAGES-SPIKE.md` | `docs/history/notes/BUILDIMAGES-SPIKE.md` |

新文件没有单一来源，按下面汇总：

- `docs/manual/NGINX.md`：从 `CLI.md`、`FLOW.md`、`BUILD.md`、`ADD-RECIPE.md` 的
  nginx 章节汇总命令和模块示例。
- `docs/manual/RECIPES.md`：新的 recipes 快速入门，面向人；内容以 `CONTRACT.md`、
  `CATALOG-MODEL.md`、`ADD-RECIPE.md` 和现有 `CLI.md` 示例为依据，只写文件地图和
  常见改法，详细模型链到 `design/README.md#recipes`。
- `docs/design/README.md`：新的设计域索引，用显式锚点分节并指向 `design/` 下的详细文档。
- `docs/design/RECIPES.md`：从 `CONTRACT.md`、`CATALOG-MODEL.md`、`ADD-RECIPE.md`
  提炼数据关系和硬约束，只做导航，不复制字段表。
- `docs/agents/EXAMPLES.md`：从现有 CLI / ADD-RECIPE 的示例里抽出可复制的定制流程。
- `docs/README.md`、`docs/manual/README.md`、`docs/agents/*`、`docs/history/*`：新写
  入口和约束。

`history/completed/` 当前没有整篇完成的方案，先建目录和 `README.md`；本文落地后自己移入，
`PACKAGING.md` 实现后也移入。

## 6. 方案与历史规则

### 6.1 文首状态

- `plan/` 文档必须以「状态：方案，未实现。」开头，并写清落地后要同步哪些现行文档。
- `history/completed/` 文档必须以「状态：已完成（日期，commit）。仅作历史；现行行为见 X。」
  开头，不得再作为实施依据。
- `history/notes/` 文档必须以「一次性记录，不作实施依据；现行行为见 X。」开头。

### 6.2 完成与拆分

- 整篇方案落地：从 `plan/` 移到 `history/completed/`，同时把行为写进
  `manual/`、`design/` 或 `agents/`，并改 `docs/README.md` 索引。
- 只落地一部分：已落地行为并入现行文档，`plan/` 只保留未完成部分，不把过时做法留在
  方案正文里当现状。
- 放弃的方案：直接删除，不在 `plan/` 或 `history/` 保留「已废弃」说明。
- 方案里的旧写法只作为历史时，移到 `history/`，并明确标注「旧做法，不再执行」。

本次需要按这条处理：

| 文档 | 处理 |
| --- | --- |
| `plan/THREAD-SAFETY.md` | 产品侧已落地，现行部分归 `design/DOMAIN.md`；组件侧未实现，留 `plan/` |
| `plan/PHP-EXTENSIONS.md` | intl / opcache 已落地，现行支持写进 `manual/PHP.md` 和 `design/`；其余扩展留 `plan/` |
| `plan/DOMAIN-BUILD-SEPARATION.md` | `domain` 段已落地，现行部分归 `design/DOMAIN.md`；剩余方向留 `plan/` |
| `notes/GENERIC.md` | 通用化模型已落地，作为设计走查记录放 `history/notes/` |

### 6.3 索引

- `docs/README.md` 是唯一全局索引。
- `design/README.md` 是设计域索引，按 `#recipes`、`#catalog`、`#bundle`、`#domain`、
  `#solver`、`#architecture` 分节，每节指向 `design/` 内的详细文档。
- `design/DESIGN.md` 只保留架构总览，§14 收缩成「架构子文档」表，并指回
  `design/README.md` 和 `docs/README.md`；不再维护全量索引。
- `README.md` 的文档表只保留四个入口：`manual/README.md`、`design/README.md`、
  `agents/README.md`、`docs/plan/`（`history/` 只从 `docs/README.md` 进）。
- 新增文档必须在 `docs/README.md` 登记；只改现有文档时同步它所在的子索引。

## 7. 新增文档内容

### 7.1 `docs/README.md`

第一屏给四条路：

```text
用户：安装、命令、配置、recipes 快速入门 -> manual/README.md
设计：recipes 模型、bundle、catalog、domain -> design/README.md
agent：改 recipes 的约束和步骤             -> agents/README.md
历史：已完成方案 -> history/completed/
      未实现方案 -> plan/
```

后半部分写文档规则：目录含义、状态写法、完成后的移动方式、链接要求、发行版白名单。
明确写出 `design/` 会随发行包分发，供用户 agent 修改 recipes 时对照。

### 7.2 `manual/README.md`

- 阅读顺序：安装 → 通用操作 (`USER.md`) → recipes 快速入门 (`RECIPES.md`) → PHP 专用
  (`PHP.md`) → Nginx (`NGINX.md`) → OCI (`OCI.md`)。
- 常见任务表：装 PHP、加扩展、换版本、改 recipes、用镜像构建、全局安装、导出 scheme、
  配置代理、离线安装等。
- 每个任务只给命令和链接，不重复 CLI 全文。
- `USER.md`：包含通用操作（CLI、配置、流水线、输出、状态、锁、下载、宿主命令、OCI 构建、提取等）。
- `RECIPES.md`：recipes 快速入门，给人看的文件地图和常见改法。
- `PHP.md`：包含 PHP 专用配置（`./configure`、扩展、FrankenPHP、xdebug、swoole、gd feature 等）。
- `NGINX.md`：Nginx 模块安装/配置。
- `OCI.md`：OCI 容器构建指南（buildimages）。

### 7.3 `manual/RECIPES.md`

面向人，不要求先读设计文档。目标是一次读完就能定位要改的文件，并知道哪些地方可以用
命令行覆盖。结构：

1. **文件地图**：`recipes/catalog.toml`、`bundles/<产品>/<系列>.toml`、
   `products/<产品>/<系列>.star`、`components/<产品>/<名字>.star`、`dep/<名字>.star`
   各自装什么，谁引用谁。明确 `bundles/*.toml` 是 TOML，`products/*.star` 是 Starlark，
   不要把默认版本线写进产品 recipe。
2. **改默认值**：以 PHP 8.5 为例，改某个依赖库的主线版本就改
   `recipes/bundles/php/8.5.toml` 的 `[deps]`，例如 `openssl = "3.5"`；改组件版本线
   就改同一文件顶层的 `swoole = "6.2"`。
3. **命令行覆盖**：不想动文件时用 `phprt install php@8.5 --dep openssl=4.0`
   换依赖线，或用 `--component swoole=version:6.0` 换组件线；明确说明这些只作用于
   本次方案，下次不带同样参数时回到 bundle 默认，长期生效要改 bundle 或 `add`。
4. **加扩展 / 改默认组件**：组件 recipe 放哪、`[component_presets]` 和
   `[default_components]` 怎么配合。
5. **升补丁 / 加版本线**：补丁号只改 `catalog.toml`；新版本线要同时有 catalog 地址和
   消费方的 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES`。
6. **验证**：改完跑 `phprt audit`、`phprt plan`、`phprt install`，再看 `list`。
7. **继续阅读**：模型和约束看 `../design/README.md#recipes`；字段细节看
   `../design/CONTRACT.md` 和 `../design/ADD-RECIPE.md`；可复制示例看
   `../agents/EXAMPLES.md`。

本文只写「改哪里、怎么改、怎么验证」，不复制设计文档的字段表和求解规则。

### 7.4 `design/README.md`

设计域索引，给开发 agent 和用户 agent 共用。每节用显式锚点，避免中文标题的锚点不稳定：

```markdown
<a id="recipes"></a>
## recipes

- 模型总览：[RECIPES.md](RECIPES.md)
- 字段契约：[CONTRACT.md](CONTRACT.md)
- 加/改 recipe：[ADD-RECIPE.md](ADD-RECIPE.md)
- feature 取舍：[FEATURES.md](FEATURES.md)

<a id="catalog"></a>
## catalog

- 数据模型：[CATALOG-MODEL.md](CATALOG-MODEL.md)
- 自动更新：[CATALOG-UPDATE.md](CATALOG-UPDATE.md)

<a id="bundle"></a>
## bundle

- 默认组件和依赖线：[RECIPES.md](RECIPES.md)
- 产品 profile：[PRODUCT.md](PRODUCT.md)

<a id="domain"></a>
## domain

- 产品域：[DOMAIN.md](DOMAIN.md)

<a id="solver"></a>
## solver

- [SOLVER.md](SOLVER.md)
- [SOLVER-SCOPE.md](SOLVER-SCOPE.md)

<a id="architecture"></a>
## architecture

- [DESIGN.md](DESIGN.md)
```

至少提供 `#recipes`、`#catalog`、`#bundle`、`#domain`、`#solver`、`#architecture`。
`manual/RECIPES.md` 的「继续阅读」固定链到 `../design/README.md#recipes`。

### 7.5 `design/RECIPES.md`

设计层入口，回答「四层数据是什么关系、哪些是硬约束」。不写具体操作步骤（那在
`agents/`）。

1. 四层数据：`catalog.toml`、recipe、bundle、state 各自职责和谁引用谁。
2. 硬约束：补丁号只在 catalog；默认线只在 bundle；组件只声明允许/不允许的线；
   每条线都要有 catalog 地址并通过构建；`audit` 必须清零；`prepare` 必须幂等。
3. 扩展点：组件、dep、bundle、product domain、`post_install`、`entry_template` 分别
   对应哪个文件。

详细字段仍以 `design/CONTRACT.md` / `ADD-RECIPE.md` 为准，本文只做导航和关系图。
用户 agent 改 recipes 前先读这篇和对应的字段文档，避免写出违反约束的定制。

### 7.6 `agents/EXAMPLES.md`

每个示例都写「改哪些文件 → 跑什么命令 → 看什么结果」，至少包括：

1. 给 PHP 8.5 加一个 standalone PECL 扩展。
2. 把 bundled 扩展改成 shared。
3. 换某个依赖的默认版本线。
4. 新增一条组件版本线。
5. 给 nginx 加一个模块。
6. 改下载源或代理配置。
7. 加一个默认组件并让 bundle 引用 preset。

示例使用发行包里的 `recipes/` 路径，保证用户复制后能直接执行。

### 7.7 `agents/README.md`

只面向用户项目里的 agent，不写 Rust 开发流程。内容：

- 你能改什么：只改 `recipes/`；不改 `.phprt/` 安装树、`state.json`、已编译产物。
- 先定位生效 recipes：`--recipes` > 项目 `phprt.toml` > `<root>/recipes` > 发行包同级。
- 发行包里的 recipes 是全局的；要给单个项目定制，先复制到项目并配 `recipes`。
- 硬规则：补丁只在 catalog、默认只在 bundle、不造未验证的线、不新增没要求的参数、
  `audit` 必须清零。
- 先读 `design/RECIPES.md` 和对应的字段文档，再动手改。
- 任务路由表：加扩展、开 feature、换依赖、加线、换下载源、加 nginx 模块分别读哪篇。
- 输出要求：列出改了哪些文件、跑了哪些命令、实际输出是什么。

「改哪里」表：

| 需求 | 改哪里 |
| --- | --- |
| 加组件 / 扩展 | `recipes/components/<产品>/<名字>.star` + bundle preset |
| 改默认组件 | `bundles/<产品>/<系列>.toml` 的 `[default_components]` |
| 改默认依赖线 | `bundles/<产品>/<系列>.toml` 的 `[deps]` |
| 改组件默认 feature | `[component_presets]` 或组件 recipe |
| 加版本线 | `catalog.toml` + 消费方的 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` |
| 升补丁 | 只改 `catalog.toml` |
| 改下载地址 | 只改 `catalog.toml`，按跳转规则写最终地址 |
| 加产品 | `products/` + `bundles/` + `catalog.toml` |
| 改构建后动作 | 产品 `_profile.star` 的 `post_install` |

### 7.8 `agents/PLAYBOOK.md`

标准流程：

1. 读 `phprt list` / `plan` / 当前 bundle 和 catalog。
2. 判断是加组件、改默认值、加线还是换源码。
3. 只改对应文件。
4. 跑 `audit`、`plan`，再跑 `install`。
5. 运行目标二进制或扩展检查。
6. 汇报改动和验证结果。

再给常见任务的分步 playbook，和 `agents/EXAMPLES.md` 一一对应。

### 7.9 `agents/VALIDATION.md`

- 必跑：`phprt audit <产品@系列>`、`phprt plan <产品@系列>`、
  `phprt install <产品@系列>`。
- 组件验证：`phprt list <产品@系列>`、产品二进制、扩展 `-m` / `php -i`。
- 离线验证：缓存齐全时用 `--offline`；只验证下载时用 `--downloads`。
- 失败判定：约束冲突、catalog 缺线、宿主缺命令、构建日志末尾的报错。
- 哪些情况必须停下来问用户：需要新增未验证版本线、需要改 Rust、需要改安装树、
  需要删除用户已有组件。

### 7.10 `agents/PITFALLS.md`

至少列：

- 把补丁号写进 recipe 或 bundle。
- 把默认线写进每个系列，而不是 bundle。
- 为了让约束「恰好剩一条」而隐式选线。
- 用 `--component` 做持久化（它不写 state，下次就没了）。
- 直接改 `.phprt` 里的文件或 `state.json`。
- 改发行包 recipes 影响所有项目，却不告诉用户。
- feature 和 target 混淆，组件和依赖混淆，bundled 和 standalone 混淆。
- `prepare` 不幂等，第二次构建失败。
- 跳过 `audit` 就交付。

## 8. 发行版文档

### 8.1 包内布局

在现有发行包布局上增加 `docs/`：

```text
phprt-<version>-x86_64-unknown-linux-gnu/
├── phprt
├── phprt.toml
├── LICENSE
├── recipes/
└── docs/
    ├── README.md
    ├── GLOSSARY.md
    ├── manual/
    ├── design/
    └── agents/
```

只带白名单：

- `docs/README.md`
- `docs/GLOSSARY.md`
- `docs/manual/`
- `docs/design/`
- `docs/agents/`

带 `manual/`、`design/`、`agents/`；不带 `plan/`、`history/`。

`design/` 是刻意打进去的：用户会让自己的 agent 改 `recipes/` 做定制，agent 需要设计
文档判断改动是否违反 recipes / bundle / catalog 的模型和约束。同一份文档也约束仓库里
开发 phprt 的 agent，避免实现方向偏离设计。`plan/` 是未实现方案，`history/` 是开发
记录，都不给用户。

### 8.2 打包脚本

`scripts/package.sh` 增加一步：把上面的白名单复制到 staging 的 `docs/`，权限与其它文档
一致（目录 0755、文件 0644）。不复制整个 `docs/`，避免把 plan 和历史带进发行包。

复制时同时把 `design/` 里指向 `plan/`、`history/` 的链接改写成源码仓库地址。发行包里的
`docs/` 是生成物，不改仓库里的源文件；改写后再跑一次链接检查。

`phprt.toml` 模板加一行注释指向 `docs/README.md`，不改变任何配置键。

### 8.3 链接规则

- 仓库内链接继续用相对路径。
- 发行版白名单内的文档，相对链接必须落在白名单内，或指向包根的 `recipes/`。
- 指向 `plan/`、`history/` 的链接，在打包复制时改写成源码仓库地址
  `https://github.com/newcloud/phprt-rs/blob/main/docs/...`；不能改写的直接删掉。
- 指向 `design/` 的链接保持相对路径，因为 `design/` 已在发行版白名单内。
- 只检查文件路径是否存在，不检查锚点；需要稳定锚点的页面用显式 `<a id="...">`，
  不依赖中文标题自动生成。

新增 `scripts/check-docs.py`（名称可调）提供两个模式：

```bash
python3 scripts/check-docs.py check            # 检查仓库 docs/ 的相对链接
python3 scripts/check-docs.py check --root dist/staging   # 检查发行版子集（以包根为基准）
```

`check` 遇到以下情况失败：

- 相对链接指向不存在的文件；
- 发行版子集里的相对链接指向白名单外的文件，且不是包根 `recipes/` 下的文件；
- 发行版子集里出现 `plan/`、`history/` 的相对链接；`design/` 已在白名单内，允许出现。

### 8.4 与 PACKAGING 方案的关系

`docs/plan/PACKAGING.md` 的发行包布局、`scripts/package.sh` 和验收清单要同步加上
`docs/` 白名单和链接检查。先落地本方案（纯文档，不动 Rust），再让打包方案读取已经
存在的 `manual/`、`design/`、`agents/`；两个方案都落地后，发行包才同时有 recipes 和
手册。

## 9. 迁移步骤

1. 新建 `docs/README.md`、`docs/manual/README.md`、`docs/manual/RECIPES.md`、
   `docs/design/README.md`、`docs/design/RECIPES.md`、`docs/agents/README.md`、
   `docs/agents/PLAYBOOK.md`、`docs/agents/EXAMPLES.md`、`docs/agents/VALIDATION.md`、
   `docs/agents/PITFALLS.md`、`docs/history/README.md`、
   `docs/history/completed/README.md`。
2. 建目录，用 `git mv` 按第 5 节搬文件；合并文件时按「安装 → 命令 → 配置 → 流程 →
   输出 → 状态 → lock → 下载 → 宿主命令 → 构建/解压」重组，去掉重复段落。
3. 用脚本重写相对链接，更新 `README.md`、`AGENTS.md`、`docs/README.md` 和
   `design/DESIGN.md` 的索引。
4. 按第 6.2 节拆分部分完成的 plan，改状态标注。
5. 在 `manual/USER.md` 里补「项目配置」章节，把散在 `CLI.md` 和 README 的配置说明
   集中起来。
6. 写 `manual/RECIPES.md`、`design/README.md`、`design/RECIPES.md`、
   `agents/EXAMPLES.md` 和 `agents/*`。
7. 改 `scripts/package.sh` 和 `docs/plan/PACKAGING.md`，加 `docs/` 白名单。
8. 加链接检查并在 CI 的 `test` job 里跑。
9. 验收通过后，把本文移到 `docs/history/completed/`。

## 10. 验收

```bash
# 1) 目录符合目标结构
find docs -maxdepth 2 -type f | sort

# 2) 仓库内链接全部可解析
python3 scripts/check-docs.py check

# 3) 现行入口没有残留旧路径
grep -rn "docs/DESIGN.md\|docs/CLI.md\|docs/notes/\|docs/recipes/" \
  README.md AGENTS.md docs/README.md docs/manual docs/design docs/agents || true

# 4) 发行版链接和内容
python3 scripts/check-docs.py check --root dist/staging
tar -tzf dist/phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz \
  | grep -E '^phprt-[^/]+/docs/'
# 应包含 manual/、design/、agents/；不应出现 plan/、history/

# 5) 解压后离线阅读并执行
mkdir -p /tmp/phprt-pkg
tar -xzf dist/phprt-0.1.0-x86_64-unknown-linux-gnu.tar.gz -C /tmp/phprt-pkg
cd /tmp/phprt-other && /tmp/phprt-pkg/*/phprt install php@8.5

# 6) 文档改动不影响代码
cargo test --workspace
```

验收还要求：

- `docs/` 根目录只保留 `README.md` 和 `GLOSSARY.md` 两个文件。
- `docs/README.md` 能到达每个目录的入口。
- 每个 `plan/` 文档文首有「未实现」状态；`history/` 文档文首有历史声明。
- `AGENTS.md` 第 1 节的目录表已改成新路径，新增功能时知道该改哪一层。
- 发行包里 `docs/README.md` 第一屏能直接找到 `manual/README.md`、
  `design/README.md`、`agents/README.md`。
- `manual/RECIPES.md` 能查到「PHP 8.5 改 `bundles/php/8.5.toml` 的 `[deps]`」和
  `--dep` / `--component version:` 的本次方案覆盖写法，并链到 `design/README.md#recipes`。
- `design/README.md` 至少有 `#recipes`、`#catalog`、`#bundle`、`#domain`、`#solver`、
  `#architecture` 六个锚点。
- 发行包里的 `design/` 没有指向 `plan/`、`history/` 的相对链接；`agents/README.md`
  能指向 `design/RECIPES.md`。

## 11. 已定的取舍

1. **历史目录用 `docs/history/completed/` 和 `docs/history/notes/`**，`docs/plan/`
   保持现名。理由是 `plan` 只表示未实现，历史统一放 `history`。
2. **发行版带白名单 `docs/` 目录树**，不生成单个大文件。相对链接可离线使用，维护时也
   不需要拼接和去重。
3. **发行版带 `design/`**。用户会让自己的 agent 改 `recipes/` 完成定制；没有设计文档，
   用户 agent 容易写出违反 recipes / bundle / catalog 约束的改动。同一份设计文档也约束
   仓库里的开发 agent，避免实现偏离设计。
4. **保留现有大写文件名**，只把带空格的中文 plan 文件名改成 `SPEC-DSL.md`。减少无意义
   的路径变动，链接重写范围也可控。
5. **recipes 说明分两篇**：`manual/RECIPES.md` 给人快速定位和常见改法，`design/README.md`
   `#recipes` 和 `design/RECIPES.md` 给需要理解模型和约束的人 / agent。前者固定链到
   后者的锚点，不复制字段表。

## 12. 风险与处理

| 风险 | 处理 |
| --- | --- |
| 移动文件后大量链接失效 | 用脚本统一重写，CI 跑链接检查 |
| 外部书签或旧链接失效 | 接受一次性变化，不保留旧路径副本 |
| 发行版文档与仓库不同步 | 打包时复制同一份文件，不手写副本；打包前跑检查 |
| 部分完成的 plan 拆分耗时 | 先搬目录和入口，再逐篇拆分，不阻塞整体迁移 |
| 仓库 `AGENTS.md` 和发行版 `agents/` 内容重复 | 明确读者不同：一个改 Rust，一个改 recipes 和设计约束；互相链接，不复制全文 |
| `design/` 进包后仍有 `plan/`、`notes/` 链接 | 打包复制时改写为仓库 URL，改写后跑一次 `check --root` |
| `DESIGN.md` 和 `docs/README.md` 两份索引 | `DESIGN.md` 只保留设计子索引，全局索引只留 `docs/README.md` |
