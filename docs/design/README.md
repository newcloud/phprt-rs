# 设计域索引

本页是 `docs/design/` 的入口，不是全局文档索引。全局入口是
[`docs/README.md`](../README.md)；使用手册从 [`manual/README.md`](../manual/README.md)
开始；让 agent 改 Package recipes 的操作约束从 [`agents/README.md`](../agents/README.md) 开始。

`design/` 说明项目的设计模型和实现约束，同时服务两类读者：

- 仓库里开发 phprt 的 agent：用这些文档约束实现方向，避免代码偏离设计；
- 用户项目里的 agent：用同一份文档判断 recipes 定制是否越界。

发行包包含 `docs/design/`，供用户 agent 修改 `packages/`、`bundles/` 时对照；`plan/`、`history/`
不随发行包分发。用户 agent 改 Package recipes 前先读
[`design/RECIPES.md`](RECIPES.md) 和对应的字段文档，再动手改。

建议阅读顺序：recipes → catalog → bundle → domain → solver → architecture。

<a id="recipes"></a>
## recipes

Package recipes 是声明式模型：Package 身份和约束在 `package.toml`，版本线、下载地址和
sha256 在 `source.toml`，允许的依赖、构建参数在 Recipe，默认值在 `bundles/`。硬约束是
补丁号只在 `source.toml`、默认只在 Bundle、组件只声明允许或不允许的线，不写具体补丁号。

- 四层数据关系、硬约束、扩展点：[RECIPES.md](RECIPES.md)
- recipe 字段、`ctx`、`LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES`、profile、
  `build`（autoconf / cmake / script）：[CONTRACT.md](CONTRACT.md)
- 新增或更新产品、组件、版本线、补丁，以及下载地址判定：[ADD-RECIPE.md](ADD-RECIPE.md)
- 上游开关盘点、feature 取舍、默认值判据、`audit`：[FEATURES.md](FEATURES.md)
- PHP 8.6 的扩展支持矩阵与设计理由：[PHP-8.6-EXTENSIONS.md](PHP-8.6-EXTENSIONS.md)
- Package 布局、兼容层与迁移记录：[PACKAGE-MIGRATION.md](PACKAGE-MIGRATION.md)

<a id="catalog"></a>
## catalog

源码数据分散在各 Package 的 `source.toml`，保存“源码段 + 线 → 这条线的补丁数组”和
查询规则（`[upstream]`，或版本线引用的 `[upstreams.<名字>]`）。`SourceIndex` 把同名
源码段按版本线合并成只读的 `Catalog` 供求解器使用；默认取数组里版本最大的补丁，和顺序
无关；旧补丁保留，不删除。多 upstream 示例见 `packages/dep/libpq/source.toml`。

- 数据模型、维护者和用户两类使用路径、主线补丁检查：
  [CATALOG-MODEL.md](CATALOG-MODEL.md)
- 维护者全量更新、`source.toml` 的 `[upstream]` / `[upstreams.<名字>]`、写回与备份：
  [CATALOG-UPDATE.md](CATALOG-UPDATE.md)

<a id="bundle"></a>
## bundle

Bundle 分为 Platform Bundle 和 Product Bundle：Platform Bundle 在
`bundles/platform/*.toml`（按 `--platform-bundle` > `state.platform_bundle` > 唯一
`default = true` 选择，当前 `fedora43.toml` 默认、`debian13.toml` 可选非默认）；Product Bundle 在 `bundles/product/<产品>/<产品>@<系列>.toml`
（default Tag）或 `<产品>-<tag>@<系列>.toml`（非默认 Tag），固定 Header 为 `product` /
`series` / `package_name` / `tag`；`package_name` 是 Product Package 的自然定义名，`product`
是逻辑产品。`ProductBundleIndex` 扫描全部 Product Bundle，按安装
目标 `target_name@series` 选择和校验；没有 default Bundle 的系列不会自动选其他 Tag。
Product Bundle 优先级高于 Platform Bundle。默认版本线只写在这里，不要在 Recipe 里重复；
当前 Bundle 也可以用声明性 `pin` 固定某个依赖 / 外部组件的补丁版本。
`[target...]` 平台表可以覆盖 `deps` / `dep_options` / `component_options` /
`default_components` 和 domain 白名单字段。文件名规范由 `python3 scripts/check-bundles.py` 检查。

- 默认组件、`[deps]`、`[component_options]`、`[dep_options]`、`[default_components]`：
  [RECIPES.md](RECIPES.md)；字段表见 [CONTRACT.md](CONTRACT.md) 第 3 节
- 产品默认层、系列覆盖、domain 合并：[PRODUCT.md](PRODUCT.md)
- 产品共享 profile、工具最低版本、安装后动作、入口模板：[PRODUCT.md](PRODUCT.md)
- 平台条件、`dep_options` 来源、`PLATFORM` / `requires.platform`：
  [FEATURES.md](FEATURES.md)、[CONTRACT.md](CONTRACT.md) 第 1 节

<a id="domain"></a>
## domain

domain 是产品专属声明，按能力分段，段名就是命令行参数名：PHP 的 `sapi` /
`thread_safety`，nginx 的 `modules`。它和依赖、feature 分开：domain 决定产品本次生成
哪些目标、用哪种线程模型，不是组件内部的编译开关。

- `domain` 段、`--sapi` / `--thread-safety` / `--modules` / `--configure`、默认值、
  state / scheme 与构建身份：[DOMAIN.md](DOMAIN.md)
- 系列差异和 `extend_profile`：[PRODUCT.md](PRODUCT.md) 第 3 节
- 产品域声明字段：[CONTRACT.md](CONTRACT.md) 第 6 节

<a id="solver"></a>
## solver

求解先解析版本线，再调用 recipe 得到具体 Target，最后展开依赖闭包和拓扑顺序。约束来自
产品 recipe 和被选中的组件，不来自 dep；默认线冲突时直接报错，不会自动换线。

- 选线、依赖线交集、依赖边、feature 并集：[SOLVER.md](SOLVER.md)
- 激活集合与四阶段职责、加载期校验范围、闭包缺绑定报错：
  [SOLVER-SCOPE.md](SOLVER-SCOPE.md)

<a id="architecture"></a>
## architecture

architecture 说明分层、数据流、模块职责和仓库目录；具体字段仍以 recipes 各篇为准。

- 框架总览、四层数据、求解流程、state、不变量、仓库落点：[DESIGN.md](DESIGN.md)
- 构建期 Tool 与 Toolchain：宿主优先、`.phprt/build/tools`、编译器档位：
  [TOOLS.md](TOOLS.md)
- 依赖提供者、源码段 / 具体包 / 依赖槽、`PROVIDES`：[PROVIDER.md](PROVIDER.md)
- 依赖共享存储（opt store）、`build.json` / `build_id`、链接单元与依赖变体：
  [DEP-STORE.md](DEP-STORE.md)
