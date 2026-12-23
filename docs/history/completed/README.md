# 已完成方案

本目录只放 `docs/plan/` 里**整篇已经落地**的方案，作为开发历史保留，不再作为实施依据。

## 1. 文首格式

每个已完成方案必须以这一行开头：

```text
状态：已完成（日期，commit）。仅作历史；现行行为见 X。
```

- 「日期」写落地日期，「commit」写落地提交；
- 「X」指向现行文档，通常是 `manual/`、`design/` 或 `agents/` 里的入口；
- 正文可以保留当时的设计和验证记录，但不要在这里描述后续的新行为。

## 2. 归档条件

- 方案整篇落地，行为已经写进 `manual/`、`design/` 或 `agents/`；
- `docs/README.md` 和对应子索引已经登记现行文档；
- 从 `docs/plan/` 移入本目录，并改好文首状态和链接。

只落地一部分的方案留在 `docs/plan/`，只保留未完成部分；放弃的方案直接删除，
不在本目录保留「已废弃」说明。历史目录的完整规则见 [../README.md](../README.md)。

## 3. 当前状态

| 文档 | 落地行为 |
| --- | --- |
| [http-raphf接入.md](<http-raphf接入.md>) | PECL 外部扩展 `raphf` 2.0 / `http` 4.3 接入、`component("raphf")` 组件依赖、PHP 8.6 兼容宏、`libcurl` 的 `curl-config`、最小安装 shared / `--static` 验证 |
| [组件间依赖与feature转发.md](<组件间依赖与feature转发.md>) | 组件 `needs`/`feature.needs` 的 `component("名字")` 目标；组件间 feature 转发（`component_configure` / `component:NAME` / `component_deps`）；Swoole / redis / memcached / XML / PDO 硬依赖与可选 feature 迁移 |
| [DOCS-RESTRUCTURE.md](DOCS-RESTRUCTURE.md) | `docs/` 五类目录、发行包文档白名单、链接检查 |
| [Product Package 声明精简方案.md](<Product Package 声明精简方案.md>) | Product Package 的 `series` 标量/数组、`[component_recipes]`、`core_components`、单/多系列依赖表 |
| [PHP 核心组件收敛方案.md](<PHP 核心组件收敛方案.md>) | `core_components` 只保留固定核心/内部基础组件；常用可拆内置扩展转 Recipe 并默认编译；清理未构建名字 |
| [STRIP-POLICY.md](STRIP-POLICY.md) | Build Environment / Product 两个独立 Strip 范围；Bundle 默认 + Product 字段级覆盖；CLI 只覆盖 enabled；state / 构建身份 / Core 统一执行 |
| [PACKAGING.md](PACKAGING.md) | Linux x86_64 预编译包、`scripts/package.sh`、recipes 自动定位 |
| [LIBJPEG-TURBO.md](LIBJPEG-TURBO.md) | jpeg 槽改由 libjpeg-turbo 填充，保持 libjpeg v6b ABI |
| [PLATFORM-AND-DEFAULT-BUNDLE.md](PLATFORM-AND-DEFAULT-BUNDLE.md) | 三层 Bundle、平台上下文、`target` 条件表、Recipe 平台声明、OCI 默认组件时序 |
| [BUILD-FLOW.md](BUILD-FLOW.md) | Build Flow（autoconf / cmake / script）与 Kind 分离；Executor 只执行声明的命令和清理 |
| [DEP-REUSE-INJECTION.md](DEP-REUSE-INJECTION.md) | 下载前判定一次复用；复用依赖跳过下载、解压、编译并显示状态 |
| [LIBZIP-COMPRESSION.md](LIBZIP-COMPRESSION.md) | libzip 的 bzip2 / lzma / zstd 后端合成一个 `compression` dep feature，默认开；新增 bzip2 / xz / zstd 依赖 |
| [LIBTIFF-CODECS.md](LIBTIFF-CODECS.md) | libtiff 的 webp / zstd / lzma / jbig / lerc / libdeflate 逐后端 dep feature（`<Name>_ROOT`）；默认集合对齐 Fedora 43；新增 lerc / libdeflate / jbigkit 依赖 |
| [将 Static View 从 opt 移至产品构建 View](<将 Static View 从 opt 移至产品构建 View.md>) | 静态链接视图移出 opt，按产品系列放到构建根 `views/`；opt 只保留真实条目，不提供自动回收 |
| [引入 Toolchain 体系，第一阶段实现 Linker 配置](<引入 Toolchain 体系，第一阶段实现 Linker 配置.md>) | `recipes/toolchain.toml` 的能力表与 Flow 接入声明；bundle `[toolchain]` 偏好 + 有序回退，`--linker` 强制选择，`system` 不注入；`env` / `cmake_variable` / `cmake_flags` 三种 method；Linker 进构建身份和 plan 输出 |
| [构建选择的统一描述](<构建选择的统一描述.md>) | `--component` / `--dep` 共用一套 `名字=属性:值` 语法；依赖增 source / provider / version / variant / feature；state v7；scheme 统一导出 |
| [依赖来源声明的归属](<依赖来源声明的归属.md>) | `need()` 在消费边声明来源与 configure；dep recipe 不声明来源；非 managed 等价于没有这个依赖；GreatSQL 的槽表 |
| [GreatSQL 依赖来源补全](<GreatSQL 依赖来源补全.md>) | lz4 / rapidjson / editline / tirpc 补 managed 来源（默认仍 bundled）；记录 xxhash 内部头、rapidjson 1.1.0 快照、libedit 的 ncurses 头路径、libtirpc 的 distclean / C23 问题 |
| [链接单元与依赖变体](<链接单元与依赖变体.md>) | 主 unit 由 `--static` 决定，`mode:shared` 组件恒用 shared 依赖；按依赖图求变体并集，每个变体独立 `build_id` / opt 前缀；删除 `dep_build_type`、`static+shared`、`separate_builds` 和静态视图 |
| [DEP-REBUILD.md](DEP-REBUILD.md) | dep 的 `rebuild` 声明：`fresh` 在重建时删除源码工作区、从下载缓存重新解压；不参与 build_id |
| [DEPENDENCY-LAYOUT.md](DEPENDENCY-LAYOUT.md) | `dependency_layout`（`product-local` / `shared-opt`）：复制按声明图、读 ELF 仅诊断；`runtime.self_managed` 排除产品自管依赖 |
| [PARENT-FORBID-STATIC.md](PARENT-FORBID-STATIC.md) | 组件按 mode 声明 `parent_forbid_static`：父产品不得以 static 构建点名的 dep（nginx dynamic 模块的 pcre2）；`--static` 违反声明时报错，不改写变体；`plan` 输出 `constraints` |
| [PARENT-CONSTRAINTS.md](PARENT-CONSTRAINTS.md) | `parent_forbid_static` 升级为 `constraints = [conflicts(...)]`：带 id / 方向（`unit=parent`）/ 不允许的链接方式 / 可选 reason；只做校验，`plan` 保留 `only` 预览；`reason` 为空时打印规则所在 recipe 与 id |
| [LIBCURL-DEPS.md](LIBCURL-DEPS.md) | libcurl 扩到 9 个 dep feature；zlib 从探测宿主改为声明依赖；新增 libunistring / libidn2 / libpsl / libssh / krb5 / openldap；CA 不烘死宿主路径 |
| [依赖构建目录与构建会话.md](依赖构建目录与构建会话.md) | opt 目录带版本和短 build-id；依赖工作区按 build-id 隔离并带 `build-session` 增量恢复；product / dep 锁按资源加锁，等待打印锁路径；依赖日志带 short8 并追加；删除 clean 拆到未实现方案 |
| [删除构建清理命令.md](删除构建清理命令.md) | 删除 recipes / Flow / 执行器的 `clean` 字段和清理命令；非 dep 节点签名变化时删除旧源码/构建工作目录并重新准备源码，依赖继续按 `build_id` 工作区和 `build-session` 恢复 |
| [phprt Package 分包设计方案 4](<phprt Package 分包设计方案 4.md>) | Package 布局、Package/Source/Recipe 职责与身份、Bundle 关系、旧 recipes 退役与全产品迁移 |
| [SWOOLE-PER-LINE-RECIPES.md](SWOOLE-PER-LINE-RECIPES.md) | 保留单个 `swoole` 组件包和一份 `source.toml`，把按版本线分支的 Recipe 拆成 5 份 Star，由 `package.toml` 的 `[compat.<线>].recipe` 按线选择 |
| [构建加速与默认产物裁剪.md](<构建加速与默认产物裁剪.md>) | dep feature 增加 `make` 追加命令；libcurl 默认只装库并新增 `bin` feature；ncurses 关闭 debug 与另一形态；OpenSSL 3.5/4.0 新增 `apps` feature；PHP 关闭 phpdbg |
| [组件全禁与最小安装方案.md](<组件全禁与最小安装方案.md>) | `--disable-default-component all` 清空当前基线再配合 `--component` 按需添加；`install` / `update` 把最终组件方案（含 `--component`）写入 state |
