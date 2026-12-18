# Package 分包迁移边界（第一阶段：Nginx）

本文记录第一阶段 Nginx 迁移完成后的实际布局、加载路径和旧 `recipes/` 的边界。
现行设计关系见 `plan/phprt Package 分包设计方案 4(没确认).md`；
本文只描述已经落地的行为和后续 PHP 迁移可以复用的接口。

## 1. 新体系布局

Nginx 第一阶段闭包的事实来源全部位于仓库根下的 `packages/` 和 `bundles/`：

| 类型 | 位置 |
| --- | --- |
| Product Package | `packages/product/nginx/`（`package.toml`、`source.toml`、`nginx.star`、`_profile.star`） |
| External Component | `packages/components/nginx/{lua-nginx-module,ngx-brotli}/` |
| Dep | `packages/dep/{openssl,pcre2,zlib-ng-compat,libxcrypt,luajit,brotli,lua-resty-core,lua-resty-lrucache}/` |
| Tool | `packages/tools/{perl,patchelf}/` |
| Platform Bundle | `bundles/platform/default.toml` |
| Product Bundle | `bundles/product/nginx/nginx-{1.29,1.30,1.31}.toml` |

- `package.toml` 保存 Package 身份、入口、角色、版本线约束、`[components]` / `[provides]` / `[compat]`。
- `source.toml` 保存版本线、下载地址、SHA256 和上游段。
- Star Recipe 按声明阶段 `ctx` 只求值一次，返回不可变 `BuildDefinition`；身份和源码记录由 Rust 从索引填充。
- 平台工具链和包名映射分别来自 `packages/toolchain.toml` 与 `packages/images.toml`。
- 旧 `recipes/` 中仍保留 Nginx 时代文件作为历史遗留，但 Nginx 命令不会读取它们；PHP、GreatSQL、FrankenPHP 继续走旧路径。
- 第二阶段迁移过渡期按“当前系列是否存在默认 Product Bundle”决定新/旧路径：已接通完整 Package 闭包的系列走新路径，尚未迁移的系列仍走旧 `recipes/`。

## 2. 运行数据流

```text
Resources::discover(recipes)
  -> packages/ + bundles/ 索引扫描（package.toml / source.toml）
  -> Bundle 合并默认选择（platform + product bundle）
  -> 产品 / 组件 / Dep / Tool Recipe 声明一次，得到 BuildDefinition
  -> 分阶段 Resolver（基础 needs -> Feature 可用性 -> Feature needs）
  -> ResolvedTarget + NeedContribution / 来源 / 变体 / mode / domain 选择
  -> behavior.rs 求值声明行为（不回写 BuildDefinition）
  -> Plan / build / install / state / marker
```

具体入口：

- `src/package.rs`：`Resources::discover`、`PackageIndex`、`SourceIndex`，并生成兼容旧消费方的 `Catalog`。
- `src/bundle.rs`：`BundleLayers::load_package`、`validate_package_defaults`。
- `src/recipe.rs`：`load_package_metas`、`load_package_product_target`、`load_package_dep_target`、`load_package_component_target`、`load_package_targets`，以及按角色的声明字段权限校验。
- `src/bind.rs`：`resolve_scoped`，只解析当前 Need 实际需求和选中的外部组件。
- `src/dep_source.rs`：消费边来源交集、`Need.configure` 分支和 `NeedContribution` 保留。
- `src/behavior.rs`：基于 `ResolvedTarget` 的 Feature needs / configure / options / artifacts / verify 与 Need 参数求值。
- `src/main.rs`：Package 路径分流、基础闭包解析、Feature needs 展开、最终 `Registry` 组装和命令执行。
- `src/buildenv.rs`：OCI 镜像路径按 Package Index 解析目标，并挂载 `recipes/` 同级的 `packages/`、`bundles/`。
- `scripts/package.sh`：发行包同时携带 `recipes/`、`packages/`、`bundles/`。

## 3. Nginx 已覆盖的行为

- Product：`1.29` / `1.30` / `1.31` 共用 `packages/product/nginx/nginx.star`，声明 `xcrypt` Feature、`configure_options`、工具链和 `modules` domain。
- 依赖：`pcre2` / `openssl` / `zlib`（由 `zlib-ng-compat` provider 填槽）为顶层 needs；`xcrypt` 激活时按 Feature needs 加入 `libxcrypt`；`lua-nginx-module` / `ngx-brotli` 选中时才加入各自依赖。
- 行为：`--with-cc-opt` / `--with-ld-opt` 基础值与 Feature 值合并；`libxcrypt` 默认 static 变体；`lua-nginx-module` dynamic 模式下的 pcre2 static 约束；`ngx-brotli` 的 `prepare` 与 `LIBRARY_PATH`；`lua-nginx-module` 的 `LUAJIT_INC` / `LUAJIT_LIB`。
- 组件模式：`lua-nginx-module` / `ngx-brotli` 支持 static / dynamic 折叠方式，`modules/*.so` 动态产物进入安装结果。
- 命令：`list`、`graph`、`plan`、`install`、`update`、`add`、`remove`、`audit`、`scheme` 均走 Package 路径。

## 4. 与旧路径的边界

仍由旧 `recipes/` 体系提供、尚未迁移的内容：

- 产品：PHP、GreatSQL、FrankenPHP；其 recipe `ctx`、`RecipeMeta`、旧 `load_targets` / `load_meta`、旧三层 Bundle、旧 `catalog.toml`、旧 `patch_check` 都保持不变。
- `recipes/dep/*` 中被旧 PHP / GreatSQL 复用的依赖库（如 openssl、zlib、libxcrypt 等）继续保留，不能因为 Nginx 已迁移就删除。
- 两个加载体系共享 `ResolvedTarget`（旧类型别名 `Target`）、`Registry`、`plan`、`render`、`flow`、`build`、`state`、`lock`、`marker` 和 domain 层；新旧差异集中在加载、解析和声明求值入口。

新路径可复用的入口面向后续 PHP 迁移：

1. `package::Resources` / `PackageIndex` / `SourceIndex` 与 `BundleLayers::load_package`；
2. `recipe` 的五角色 `BuildDefinition` 声明缓存、字段权限与平台校验；
3. `bind::resolve_scoped` + `dep_source` 的 Need 来源交集与贡献归属；
4. `behavior` 的 `ResolvedTarget` 行为求值和 `render` / `flow` / `build` 的 Plan 接入；
5. `buildenv` 的 Package 资源挂载与 `resolve_target`，以及 `scripts/package.sh` 的发行包资源收集。

## 5. 明确的边界与未做项

- 尚未实现 Source 在线升级 / 上游查询写回 `source.toml`；Nginx 新路径继续跳过旧 `patch_check`，`catalog update` 仍只维护旧 `recipes/`，不把旧 catalog 作为 Nginx 的事实来源。
- 非默认 Platform / Product Bundle CLI 选择未实现；当前按声明选择默认 Bundle。
- 统一参数装配顺序未重设；行为求值沿用现有稳定顺序，并通过 `NeedContribution` 保留归属。
- `[compat]` 外部组件产品包 `id` 兼容维度、PHP/GreatSQL 资源迁移尚未实现；PHP 无独立 Recipe 内置组件已能在 Package 索引和冲突检查中登记，但仍由产品主 Recipe 统一构建，不生成独立构建节点。
- 旧 `recipes/` 中 Nginx 时代的文件保留原样，不参与 Nginx 加载；它们不构成第二套事实来源。

## 6. 第二阶段前置：多 Product Package 与内置组件

本批先把 PHP 迁移依赖的通用结构接入新路径，尚未迁入 PHP 资源：

- **多个 Product Package 共用逻辑产品名**
  - `package.toml` 的全局 `id` 区分同逻辑名的产品包；Series 按包各自声明。
  - `SourceIndex` 把同名产品包的 `source.toml` 按“逻辑名 + 版本线”合并到 Catalog；同一逻辑名同一条版本线在两个包里重复声明会报错，`upstream` 不一致也会报错。
  - `BundleLayers::load_package` 通过 Product Bundle 的 `package` 字段确定选中的 Product Package，并把 id 暴露给加载流程；同一 `(product, series)` 出现多个 `default = true` 的 Product Bundle 会报错。
  - `RecipeMeta` 记录 `package_id` 和组件 `builtin` 标记；产品目标、内置组件元数据和注册表加载都按选中的 Product Package 解析，允许同一系列的多个产品包用 Bundle `package` 区分。
- **内置组件登记**
  - 产品包的 `[components]` 是内置组件清单的事实来源，`bundled` 由索引推导；Package 产品 Recipe 不再声明 `bundled`，`bundled_disable` 的 key 必须在该产品包的 `[components]` 中登记。
  - 有独立 Recipe 的内置组件按 `BuiltinComponent` 角色进入 `RecipeMeta`；`[components.<name>.deps.<系列>]` 作为该组件在对应系列的依赖线约束进入 Resolver。
  - 无独立 Recipe 的内置组件保留在 Package 索引中，参与外部组件同名冲突检查、`bundled_disable` 校验和产品 `bundled` 清单，但不会成为可选择的组件目标；显式选择会明确报错。
  - 外部组件与内置组件的冲突检查仍按扫描阶段的完整 `[components]` 登记进行，不依赖是否有 Recipe。
- **按系列过渡分流**
  - 产品在 Package Index 中存在时，只有请求系列能解析且存在默认 Product Bundle 才进入 Package 路径；否则回退旧 `recipes/` 路径。这样 PHP 可以按系列逐批接通完整闭包，不会在某一批让未迁移系列失去旧路径。
