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
- 旧 `recipes/` 中仍保留 Nginx 时代文件作为历史遗留，但 Nginx 命令不会读取它们；GreatSQL 继续走旧路径；FrankenPHP 在批次 14 切换到 Package 路径。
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

- 产品：GreatSQL；其 recipe `ctx`、`RecipeMeta`、旧 `load_targets` / `load_meta`、旧三层 Bundle、旧 `catalog.toml`、旧 `patch_check` 都保持不变。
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
- `[compat]` 外部组件产品包 `id` 兼容维度、GreatSQL 资源迁移尚未实现；PHP 无独立 Recipe 内置组件已能在 Package 索引和冲突检查中登记，但仍由产品主 Recipe 统一构建，不生成独立构建节点。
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

## 7. PHP 8.6 迁移前置：依赖/工具包与平台默认（批次 7）

PHP 产品包接入前，先把 PHP 8.6 完整闭包所需的依赖、工具和平台默认线迁到新体系：

- `packages/dep/` 新增 32 个依赖包：PHP 8.6 默认组件和可选组件/feature 所需依赖，以及旧全局默认线引用的 `libpsl`、`libssh`、`krb5`、`openldap`。Recipe 使用新 `dep()` 声明，身份、版本线、下载地址和 SHA256 在 `package.toml` / `source.toml`；`jbigkit -> jbig`、`libjpeg-turbo -> jpeg` 的 provider 关系写入 `[provides]`。
- `packages/tools/autoconf/` 迁入 autoconf 工具包，供 PHP 扩展 `phpize` 构建使用。
- `source.toml` 的 `[upstream]` 从旧 `recipes/upstream/*.star` 迁入；`version` 字段按 Source 约定允许省略（如 `sqlite` 在 `link` 正则里直接命名 `version` 组）。
- `bundles/platform/default.toml` 迁移旧全局共享配置：`zlib`、`jpeg`、`bzip2`、`xz`、`zstd`、`libunistring`、`libidn2`、`libpsl`、`libssh`、`krb5`、`openldap` 默认线，`libzip` / `libcurl` / `libtiff` 的 `[dep_features]`，以及 x86_64 上 `libjpeg-turbo = ["simd"]` 的平台默认。
- PHP 8.6 产品包、内置/外部组件和产品 Bundle 尚未迁入，`php@8.6` 仍走旧 `recipes/` 路径；Nginx 新路径不受影响。
- 回归测试覆盖全部新增依赖包和 autoconf 的 BuildDefinition 加载，以及新 Platform Bundle 的默认线/feature 合并。

## 8. PHP 8.6 产品包与组件接入（批次 8）

- `packages/product/php-8.6/`：PHP 8.6 Product Package（`id = "php-8.6"`，`series = ["8.6"]`）。
  - `package.toml` 登记全部 70 个内置组件：22 个有独立 `ext/*.star` Recipe，48 个只作为产品资源登记（如 `bcmath`、`dom`、`pdo`），无 Recipe 的内置组件显式选择时明确报错。
  - `php.star` 去掉 `BUILTIN_EXTS` 与身份字段，`BUILTIN_DISABLE`、SAPI/线程模型 domain、产品构建参数留在 Recipe；`bundled` 由 `[components]` 推导。
  - 22 个内置 Recipe 不再使用 `is_bundled` 双角色，旧 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 中的 8.6 约束迁到 `[components.<name>.deps."8.6"]`。
- `packages/components/php/ssh2/`：外部组件包，兼容矩阵覆盖 SSH2 1.5（PHP 8.0–8.5）与 1.6（PHP 8.6），依赖 `libssh2 = ["1.11"]`。
- `bundles/product/php/php-8.6.toml`：8.6 默认 Product Bundle，关联 `package = "php-8.6"`，迁移 SAPI、线程模型、组件 preset、默认组件和依赖默认线。
- PHP 8.6 路由切换到 Package 路径；当批 PHP 7.4～8.5 仍走旧 `recipes/`（8.5 在批次 10 切换），Nginx 不受影响。
- 新路径同步修正两处通用逻辑：
  - `bundle::validate_package_defaults` 的默认方案校验把默认内置组件的 `needs` 也纳入活跃槽，避免产品自身 `needs` 为空时内置组件的依赖线约束无候选。
  - `plan::resolve` 的 `dep_configure` 校验只要求实际激活 Feature 引入的依赖已绑定（如未激活 `gd.tiff` 时不要求 `libtiff`），保留未声明在任何 Feature 中的 `dep_configure` 拼写检查。
  - `load_package_targets` 把当前系列可选但未选中的外部组件按兼容矩阵加载进 Registry，`list` 能继续显示 `ssh2 available`。
- 回归测试：`tests/php_86_package.rs` 在无旧 `recipes/` 的隔离资源根下验证 `plan/list/graph/add/remove`、可选组件 `gd`/`intl`/`ssh2`、`gd=feature:[tiff]`、无 Recipe 内置组件拒绝选择及 SAPI/线程模型 domain；真实离线安装 `php@8.6` 成功，`php -v`、`php -m`、FFI shared 与 `add/remove ssh2` 均验证通过。

## 9. PHP 8.5 前置：外部 PECL 组件与依赖包（批次 9）

PHP 8.5 的默认 Product Bundle 还会引用 12 个外部 PECL 扩展；先把它们和缺失依赖迁入新体系，产品包与路由切换留在下一批：

- `packages/components/php/` 新增 12 个外部组件包：`amqp`、`apcu`、`igbinary`、`imagick`、`memcached`、`msgpack`、`protobuf`、`rdkafka`、`redis`、`swoole`、`xdebug`、`yaml`。
  - `package.toml` 的 `[compat]` 承接旧 `LINES` 的 PHP 系列范围、依赖线约束和 `swoole` 的 Windows 平台条件；`source.toml` 承接 catalog 版本线与 PECL `upstream`。
  - 组件 Recipe 改用声明式 `component()`，不再写产品/名字/源码身份；`igbinary` 的 PHP 8.5 源码预处理保留，`swoole` 按版本线分支的 configure 参数保留。
  - 与 `ssh2` 一样，这些组件的兼容范围都不包含 PHP 8.6，因此 `php@8.6` 的组件清单不变。
- `packages/dep/` 新增 5 个依赖包及其 Recipe / Source：`libyaml 0.2`、`libmemcached 1.1`、`imagemagick 7.1`、`rabbitmq-c 0.18`、`librdkafka 2.16`；依赖槽约束迁入对应组件的 `[compat.<线>.deps]`。
- 新增索引测试和声明求值测试，覆盖上述 5 个依赖的 `load_package_dep_target` 与 12 个组件包每条兼容线的 `BuildDefinition`；当批 PHP 7.4～8.5 仍走旧 `recipes/`，PHP 8.6 路由不受影响。

## 10. PHP 8.5 产品包与路由切换（批次 10）

- `packages/product/php-8.5/`：PHP 8.5 Product Package（`id = "php-8.5"`，`series = ["8.5"]`），登记 70 个内置组件和 22 个 `ext/*.star` Recipe。
  - `package.toml` 的组件依赖约束按 8.5 事实填写：`openssl` 允许 `1.1.1/3.0/3.5/4.0`，`intl` 只允许 `icu = ["77.1"]`，其余图片/数据库/压缩依赖与旧 8.5 一致。
  - `php.star` 迁入旧 8.5 产品 Recipe，去掉身份字段与 `BUILTIN_EXTS`；保留 8.5 的 `BUILTIN_DISABLE`（不再包含 `intl`）和 SAPI 差异（`embed` / `embed-static` 不要求同时启用 `cli`）。
  - `source.toml` 携带 8.5 线全部 catalog 补丁（8.5.12 / 8.5.11 / 8.5.13，默认取最大补丁 8.5.13）和 php.net upstream；与同逻辑名 `php-8.6` 的 Source 按版本线合并。
- `bundles/product/php/php-8.5.toml`：关联 `package = "php-8.5"`，承接旧 8.5 bundle 的 13 个外部 PECL 默认线、依赖默认线、SAPI/preset/默认组件和默认 `ffi shared`。
- 新路径外部组件展示修正：`load_package_targets` 对未选中的外部组件优先采用 Product Bundle 的默认线，再取兼容矩阵中的可用线；`list php@8.5` 的 `swoole` 显示默认 `6.2.7` 而不是更高的兼容线 `6.3.0`。
- 新路径 `dep:` 解析修正：`Selection::parse_lenient` 只用于 Package 路径第一遍解析，先检查组件契约和表达式语法；Feature needs 展开并重新组装 Registry 后再严格解析 `dep:`。修复 `add php@8.5 'gd=mode:shared,dep:jpeg[-simd]'` 在初始闭包尚未绑定 `jpeg` 时报错，同时保留旧路径第一遍严格校验。
- PHP 8.5 路由切换到 Package 路径；PHP 7.4～8.4、GreatSQL、FrankenPHP 仍走旧 `recipes/`（8.2～8.4 在批次 11 切换）。
- 回归测试：`tests/php_85_package.rs` 在无旧 `recipes/` 的隔离资源根下验证默认 plan、`list` 外部组件版本、`graph`、内置 `intl`/`gd`、`gd=feature:[tiff]` 在 8.5 被拒绝、13 个外部 PECL 组件与 6 个依赖闭包、`add/remove`、无 Recipe 内置组件拒绝选择及 8.5 SAPI 差异；更新 `src/package.rs` 索引测试和 `src/recipe.rs` 组件声明测试。真实离线安装 `php@8.5` 成功，`php -v`、`php -m`、`myphp-8.5` 正常；`add/remove php@8.5 yaml`（编译 `libyaml 0.2.5`）和 `add/remove php@8.5 ssh2`（1.5.0 + `libssh2 1.11.1`）均验证通过。

## 11. PHP 8.4 / 8.3 / 8.2 产品包与路由切换（批次 11）

- `packages/product/php-8.4/`、`php-8.3/`、`php-8.2/`：三条系列的 Product Package（`id = "php-<系列>"`），复用同一套 22 个 `ext/*.star` 内置组件 Recipe。
  - `package.toml` 登记内置组件：8.4 为 68 个（不再有 `imap` / `oci8` / `pdo_oci` / `pspell`），8.3 与 8.2 为 72 个（含 `random` 等）；每包都有 22 个独立 Recipe 组件。
  - 组件依赖约束按系列写在各 `[components.<name>.deps."<系列>"]`：`openssl` 允许 `1.1.1/3.0/3.5`（不含 4.0），`intl` 为 `icu = ["77.1"]`，图片、数据库、压缩等依赖线与旧系列一致。
  - `php.star` 从旧系列 Recipe 迁入，去掉身份字段与 `BUILTIN_EXTS`；保留 7.4～8.4 共用的 `BUILTIN_DISABLE`（含 `opcache -> --disable-opcache`）、SAPI 定义和工具链；8.4 / 8.3 / 8.2 的 `embed` / `embed-static` 都不要求同时启用 `cli`。
  - `source.toml` 携带各线全部 catalog 补丁与 php.net upstream：8.4 有 5 个补丁（默认取最大 8.4.28），8.3（默认 8.3.37）和 8.2（默认 8.2.36）各有 2 个补丁。
- `bundles/product/php/php-8.4.toml`、`php-8.3.toml`、`php-8.2.toml`：关联对应 `package`，承接旧系列 bundle 的 13 个外部 PECL 默认线、依赖默认线、SAPI/线程模型、preset 与默认组件。8.4 保留 `openssl` 的 `argon2` preset 和 `swoole = "6.2"`；8.3 / 8.2 没有 openssl preset，`swoole = "6.0"`。
- 新路径默认挂载方式回退：`default_mode_of` 先检查产品 `profile.defaults` 给出的来源默认方式是否在该组件的 `modes` 内；不匹配时回退到组件的第一个支持方式。Recipe 仍不声明 `default_mode`；7.4～8.4 只有 `shared` 的 `opcache` 因此按 `shared` 处理，8.5 起仍按 `static` 处理。
- PHP 8.5 全扩展回归发现并修复的依赖包声明：
  - `packages/dep/libmemcached`：`shared` 产物补齐 `libmemcachedutil`、`libhashkit`、`libmemcachedprotocol`；此前只声明 `libmemcached.so`，`memcached.so` 运行时审计解析不到 `libhashkit.so.2` 与 `libmemcachedutil.so.2`。
  - `packages/dep/imagemagick`：`shared` 产物同时声明 `libMagickWand` 与 `libMagickCore`；此前只声明 Wand，`imagick.so` 的 Core 解析到系统 `/lib64`，不在树内预期目录。
  - `packages/components/php/xdebug`：`needs` 增加 `zlib`，`[compat."3.1".deps]` 与 `[compat."3.5".deps]` 增加 `zlib = ["1.3"]`，消除运行时审计的 `libz.so.1` 声明缺漏警告。
- 验证：
  - PHP 8.5 全扩展测试：`install php@8.5 --offline` 后静态加入 `gd` 与 `intl`，再逐个 `add php@8.5 <扩展> --offline --force` 编译并加载 13 个外部 PECL 组件（`ssh2`、`yaml`、`apcu`、`igbinary`、`msgpack`、`protobuf`、`redis`、`xdebug`、`amqp`、`rdkafka`、`memcached`、`imagick`、`swoole`）；修复后上述组件全部编译成功并由 `php -m` 确认加载。
  - 8.4 / 8.3 / 8.2 的默认计划和选中全部 15 个可选组件（`gd`、`intl` + 13 个 PECL）的计划与旧路径实质一致（新路径额外显示 `source` / `sha256`）；`tests/php_84_package.rs` 在无旧 `recipes/` 的隔离资源根下覆盖三条系列的 `plan/list/graph/add/remove`、opcache shared 与移除、可选内置组件、gd feature 约束、13 个外部 PECL 闭包、无 Recipe 内置组件拒绝及 SAPI 差异；`src/package.rs` 新增三条系列 Product Package 索引契约测试。
  - 真实离线安装：`php@8.4`（8.4.28）、`php@8.3`（8.3.37）、`php@8.2`（8.2.36）均成功，`myphp-8.x -v` 正常；默认 `openssl` / `curl` / `libxml` / `mbstring` / `mysqli` / `pdo_mysql` / `pdo_sqlite` / `sqlite3` / `sodium` / `zip` / `zlib` / `FFI` 与 shared opcache（`10-opcache.ini` + `Zend OPcache`）加载正常；三条系列 `add/remove yaml` 均编译 `libyaml 0.2.5`、加载 `yaml.so` 并链接树内 `libyaml-0.so.2`，移除后清理正常。

## 12. PHP 8.1 / 8.0 产品包与路由切换（批次 12）

- `packages/product/php-8.1/`、`php-8.0/`：两条系列的 Product Package（`id = "php-8.1"` / `"php-8.0"`），复用 22 个 `ext/*.star` 内置组件 Recipe。
  - 8.1 登记 71 个内置组件（8.2 去掉 `random`），8.0 登记 70 个（再去掉 `dl_test`）。
  - 两条系列都迁入旧 Recipe 的 `xcrypt` Feature（`needs = ["libxcrypt"]`），`package.toml` 增加顶层 `[deps."<系列>"] libxcrypt = ["4.5"]` 约束。
  - 组件依赖线按系列填写：8.1 与 8.2 相同（OpenSSL `1.1.1/3.0/3.5`、libcurl `8.23`、libxml2 `2.15`、ICU `77.1`）；8.0 使用旧依赖线（OpenSSL `1.1.1`、libcurl `7.88`、libxml2 `2.11`、ICU `73.2`），并在 GCC >= 14 档位保留 `-std=gnu17 -Wno-error=incompatible-pointer-types`。
  - `source.toml` 携带 8.1.34 / 8.0.30 单补丁版本线和 php.net upstream。
- `bundles/product/php/php-8.1.toml`、`php-8.0.toml`：关联对应 package，默认启用 `features = ["xcrypt"]` 与 `[dep_variants] libxcrypt = "static"`；不包含 `protobuf`（5.36 只支持 8.2+）。8.1 默认 `swoole = "6.0"`、依赖默认线同 8.2；8.0 默认 `swoole = "5.1"`，依赖默认线为 OpenSSL 1.1.1 / libcurl 7.88 / libxml2 2.11 / ICU 73.2。
- Package schema 补充 `catalog` 可选字段：包名与源码段不同时用它声明源码段身份，默认等于 `name`。`packages/dep/zlib-ng-compat/package.toml` 声明 `catalog = "zlib-ng"`，让 SourceIndex、RecipeMeta 的 catalog 字段和下载缓存目录继续按源码段 `zlib-ng` 走，与旧 Recipe 的 `CATALOG` 一致。
- 验证：
  - 8.1 / 8.0 默认计划和选中全部可选组件的计划与旧路径实质一致（新路径仅额外显示 `source` / `sha256`，以及批次 11 对 `libmemcached` / `imagemagick` / `xdebug` 声明修复带来的差异）。
  - `tests/php_81_package.rs` 在无旧 `recipes/` 的隔离资源根下覆盖两条系列的 `plan/list/graph/add/remove`、`xcrypt` 与 `libxcrypt`、opcache shared 与移除、gd `avif` 系列边界（8.1 可用 / 8.0 拒绝）、`protobuf` 拒绝、12 个外部 PECL 组件闭包、无 Recipe 内置组件拒绝及 SAPI 差异；`src/package.rs` 新增两条系列 Product Package 索引契约测试和 `catalog` 字段测试。
  - 真实离线安装：`php@8.1`（8.1.34）、`php@8.0`（8.0.30）均成功，`myphp-8.1 -v` / `myphp-8.0 -v` 正常；默认 `openssl` / `curl` / `libxml` / `mbstring` / `mysqli` / `pdo_mysql` / `pdo_sqlite` / `sqlite3` / `sodium` / `zip` / `zlib` / `FFI` 与 shared opcache（`10-opcache.ini` + `Zend OPcache`）加载正常；`xcrypt` 静态链入树内 `libxcrypt`（8.1 链接 OpenSSL 3.5，8.0 链接 OpenSSL 1.1.1）；两条系列 `add/remove yaml` 均编译 `libyaml 0.2.5`、加载 `yaml.so`，移除后清理正常。

## 13. PHP 7.4 产品包与路由切换（批次 13）

- `packages/product/php-7.4/`：PHP 7.4 Product Package（`id = "php-7.4"`，`series = ["7.4"]`），登记 71 个内置组件（8.0 的 70 个加 `xmlrpc`，无 `dl_test` / `random`），复用 22 个 `ext/*.star` Recipe。
  - 继承 `xcrypt` Feature 与顶层 `[deps."7.4"] libxcrypt = ["4.5"]`；组件依赖线同 8.0（OpenSSL `1.1.1`、libcurl `7.88`、libxml2 `2.11`、ICU `73.2`、sqlite `3.54`、libzip `1.12` 等）。
  - `php.star` 保留 7.4 特例：embed / embed-static 产物为 `lib/libphp7.so` / `lib/libphp7.a`；ZTS 参数为 `--enable-maintainer-zts`；GCC >= 14 档位使用 `-std=gnu17 -Wno-error=incompatible-pointer-types`。
  - `source.toml` 携带 7.4.33 单补丁版本线和 php.net upstream；`ext/openssl.star` 的 7.4 分支走 `--with-openssl`（pkg-config），不走目录参数。
- `bundles/product/php/php-7.4.toml`：关联 `package = "php-7.4"`；默认只带 `swoole = "4.8"`、`xdebug = "3.1"`，依赖默认线为 OpenSSL 1.1.1 / libcurl 7.88 / libxml2 2.11 / libxcrypt 4.5 / libffi 3.8 / ICU 73.2；启用 `xcrypt` 并静态链入 libxcrypt；默认组件与 component preset 同 8.0。
- 外部组件兼容：`protobuf 5.36`、`ssh2 1.5` 不支持 7.4，选择时报错；7.4 可用外部组件为 `amqp`、`apcu`、`igbinary`、`imagick`、`memcached`、`msgpack`、`rdkafka`、`redis`、`swoole 4.8`、`xdebug 3.1`、`yaml`。
- 新增 `tests/php-series-smoke.sh`：多版本离线安装回归脚本，按系列参数执行 `install php@<系列>`、默认模块与 `10-opcache.ini` 检查、确认静态 libxcrypt，并可对 `COMPONENTS` 中的组件执行 `add/remove`；8.0 / 8.1 多版本验证通过（`ALL PASS: 8.0 8.1`）。
- 验证：
  - 7.4 默认计划、选中全部 11 个可用外部组件及 embed/ZTS 计划与旧路径实质一致（新路径仅额外显示 `source` / `sha256`，以及批次 11 依赖声明修复差异）。
  - `tests/php_74_package.rs` 在无旧 `recipes/` 的隔离资源根下覆盖 `plan/list/graph/add/remove`、`xcrypt` 与 `libxcrypt`、`--with-openssl`、opcache shared 与移除、gd `avif` 拒绝、`protobuf` / `ssh2` 拒绝、11 个外部 PECL 闭包、只登记无 Recipe 的 `bcmath` / `xmlrpc` 拒绝及 `--enable-maintainer-zts` / `libphp7.so` / `libphp7.a`；`src/package.rs` 新增 7.4 Product Package 索引契约测试。
  - 真实离线安装：`php@7.4`（7.4.33）成功，`myphp-7.4 -v` 正常；默认 `openssl` / `curl` / `libxml` / `mbstring` / `mysqli` / `pdo_mysql` / `pdo_sqlite` / `sodium` / `sqlite3` / `zip` / `zlib` / `FFI` 与 shared opcache（`10-opcache.ini` + `Zend OPcache`）加载正常，`libcrypt.so` 未出现在 `ldd` 中；`add/remove yaml` 均成功、加载 `yaml.so`，移除正常。

## 14. FrankenPHP 产品包与路由切换（批次 14）

- `packages/product/frankenphp/`：FrankenPHP 1.14 Product Package（`id = "frankenphp"`，`series = ["1.14"]`，`version = "1.14.0"`），没有 `source.toml`。
  - `package.toml` 用顶层 `version` 记录无源码产品版本，明确不进入 catalog 源码段；catalog 里仍没有 `[frankenphp]`。
  - `frankenphp.star` 从旧产品 Recipe 迁入，去掉身份/版本字段；保留 `--php-path` domain、`xcaddy build` 命令、shared / static embed 链接分支、`toolchain` 的 gcc / gxx 档位和 `needs = ["watcher", "brotli"]`。
  - `_profile.star` 迁入产品 profile：`go`、`xcaddy`、`pkg-config`、`patchelf`、`sh` 工具要求，外部 PHP 树 rpath，`go_env({"CC": "gcc", "CXX": "g++"})` 和 `{tree}/bin/frankenphp version` 验证。
- `bundles/product/frankenphp/1.14.toml`：关联 `package = "frankenphp"`，默认依赖线 `watcher = "0.14"`、`brotli = "1.2"`，没有默认组件。
- 闭包内依赖与工具迁入新布局：
  - `packages/dep/watcher/`：`source.toml` 携带 `0.14` 线（0.14.5）和 `release/` tag 的 upstream；`watcher.star` 直接编译 C 接口，支持 shared（`lib/libwatcher-c.so`）与 static（`lib/libwatcher-c.a`）两种变体，并安装 `include/wtr/watcher-c.h`；FrankenPHP 链接补 `-lstdc++` 以使用静态 C++ 包装。
  - `packages/tools/go/`：`source.toml` 携带 `1.27` 线（1.27.4 官方预编译包）；`go.star` 声明 `prebuilt = True` 与产物 `bin/go`、`pkg/tool/*/compile`、`src/runtime`。
  - `packages/tools/xcaddy/`：无源码工具，`package.toml` 的 `version = "0.4.7"` 提供版本；`xcaddy.star` 从声明 ctx 的 `self.version` 生成 `go install ...@v0.4.7`，依赖工具 `go >= 1.27` 和 `go_env()`。
- Package schema 与加载补充：
  - `package.toml` 的 `version` 字段只允许 Product / Tool 使用；没有自己 `source.toml` 且同逻辑名 Package 也未提供该系列源码线的 Product 必须声明 `version`；同时有 `version` 与源码线会报错，避免双事实来源。
  - `load_package_metas` 为无源码产品填入 `package.version`，`product_series` / `product_version`、`select_product_patch` 与默认 Bundle 校验沿用它；无源码工具在 `load_package_targets` 中以 `package.version` 构造节点，宿主仍满足版本要求时优先用宿主。
- 真实安装发现并修复的问题：
  - `packages/dep/brotli/brotli.star` 之前只声明 `libbrotlienc` / `libbrotlicommon`，FrankenPHP 的 `caddy-cbrotli` 还会链接 `libbrotlidec`，导致运行时审计把它解析到宿主 `/lib64`；补齐 `lib/libbrotlidec.so` 与 static 的 `lib/libbrotlidec.a` 声明。
  - 所有 PHP 产品包的 `make` 阶段在 `make install` 后把构建环境的 `LDFLAGS` 追加进 `{tree}/bin/php-config` 的 `ldflags`。PHP 的 `php-config --ldflags` 原先只记录 configure 直接发现的 `-L`，漏掉 libzip 传递依赖的 bzip2 / xz / zstd；静态 embed 消费者会因此把这三个库链到宿主 `/lib64`，而不是树内构建的静态库。
- 验证：
  - FrankenPHP 默认 `plan`（含工具顺序、`xcaddy` 命令、watcher / brotli 构建与产品 `xcaddy build` 参数）与旧 `recipes/` 路径逐行一致，仅 `root` 路径不同；shared / static embed 的假 PHP 树、缺 `--php-path`、NTS、PHP < 8.2 和无 embed 错误路径均符合预期。
  - `tests/frankenphp_package.rs` 在无旧 `recipes/` 的隔离资源根下覆盖新路径 `plan`、`tools` / `dep` / 产品版本与构建参数；`src/package.rs` 增加 FrankenPHP 闭包索引契约测试与 `version` 字段约束测试；`src/recipe.rs` 增加 watcher / go / xcaddy / frankenphp 的 `BuildDefinition` 声明测试。
  - 真实安装（普通）：用 `php@8.6 --sapi cli,embed-static --thread-safety zts`（静态 embed，`libphp.a`）安装 `frankenphp@1.14` 成功；`frankenphp version`、`frankenphp php-cli -v`（PHP 8.6.0 ZTS）与内嵌 `php-cli` 执行正常，`ldd` 显示 `libwatcher-c.so` / `libbrotlicommon.so.1` / `libbrotlidec.so.1` / `libbrotlienc.so.1` 全部从树内 `lib/phprt` 解析、无动态 `libphp`；`list` / `scheme` 读取 state 正常。
  - 真实安装（全静态）：用 `php@8.6 --static --sapi cli,embed-static --thread-safety zts --offline` 编译，`bin/php` 的 `ldd` 只剩 `libm` / `libgcc_s` / `libc`；再用该 PHP 树执行 `install frankenphp@1.14 --static`，`plan` 中 `watcher` / `brotli` 均为 `static` 变体、`copy 0 shared libs`，`bin/frankenphp` 的 `ldd` 只剩 `libm` / `libstdc++` / `libresolv` / `libgcc_s` / `libc`，没有 `libphp`、`libwatcher-c`、`libbrotli*`、`libssl`、`libcurl`、`libxml2`、`libsqlite3`、`libbz2`、`liblzma`、`libzstd` 等基础库；`frankenphp version` 与内嵌 `php-cli -v`（PHP 8.6.0 ZTS）正常。
