# phprt 文档

`docs/` 是 phprt 的唯一文档入口。先按你的身份选一条路，不要从文件列表里猜：

| 你是 | 从这里开始 | 内容 |
| --- | --- | --- |
| 用户 | [manual/README.md](manual/README.md) | 安装、命令、配置、输出、Package recipes 快速入门、PHP / nginx / GreatSQL / PostgreSQL / MariaDB / Redis / Memcached / Beanstalkd / Kafka / RabbitMQ / RustFS / ClamAV / OCI 专用操作 |
| 设计者 / 开发 agent | [design/README.md](design/README.md) | Package、recipes 模型、bundle、source、domain、solver、架构 |
| 用户项目里的 agent | [agents/README.md](agents/README.md) | 改 Package recipes 的硬规则、任务路由、执行步骤、验收和常见错误 |
| 查历史 | [plan/](plan/) | 未实现方案，只作设计依据，不代表当前行为 |
| 查历史 | [history/completed/](history/completed/) | 已完成方案，仅作历史；现行行为见 manual / design / agents |
| 查历史 | [history/notes/](history/notes/) | 一次性验证记录；含 [install 的 --reinstall / --reset](history/notes/INSTALL-FLAGS.md)、[多 upstream 与 Git 源方案](history/notes/GIT-SOURCE-MULTI-UPSTREAM.md) |

名词不确定时先查 [GLOSSARY.md](GLOSSARY.md)。

## 常用直达

| 想做的事 | 直接看 |
| --- | --- |
| 安装 PHP、nginx、GreatSQL、FrankenPHP，执行命令 | [manual/USER.md](manual/USER.md) |
| nginx + ModSecurity 使用配置包（已完成设计） | [history/completed/NGINX-MODSECURITY-SHARE.md](history/completed/NGINX-MODSECURITY-SHARE.md) |
| nginx + Coraza WAF 接入（已完成设计） | [history/completed/CORAZA-NGINX.md](history/completed/CORAZA-NGINX.md) |
| 改 recipes 的默认线、组件、补丁 | [manual/RECIPES.md](manual/RECIPES.md) |
| 加 PHP 扩展、改 `./configure` | [manual/PHP.md](manual/PHP.md) |
| 加 nginx 模块、改编译模块 | [manual/NGINX.md](manual/NGINX.md) |
| 装 GreatSQL、初始化数据目录、启动服务 | [manual/GREATSQL.md](manual/GREATSQL.md) |
| 装 PostgreSQL / PostGIS、初始化和功能支持 | [manual/PGSQL.md](manual/PGSQL.md) |
| 装 MariaDB、初始化、启动和连接 | [manual/MARIADB.md](manual/MARIADB.md) |
| 装 Redis 服务端、TLS 和 feature | [manual/REDIS.md](manual/REDIS.md) |
| 装 Memcached 内存缓存服务 | [manual/MEMCACHED.md](manual/MEMCACHED.md) |
| 装 Beanstalkd 工作队列服务 | [manual/BEANSTALKD.md](manual/BEANSTALKD.md) |
| 装 Kafka 服务端（官方二进制包） | [manual/KAFKA.md](manual/KAFKA.md) |
| 装 RabbitMQ 服务端（官方二进制包，Erlang 由宿主提供） | [manual/RABBITMQ.md](manual/RABBITMQ.md) |
| 装 RustFS 对象存储服务端（官方 gnu 二进制包） | [manual/RUSTFS.md](manual/RUSTFS.md) |
| 装 ClamAV 病毒扫描服务（官方预编译包） | [manual/CLAMAV.md](manual/CLAMAV.md) |
| RabbitMQ 产品接入方案（已完成） | [history/completed/RABBITMQ-PRODUCT.md](history/completed/RABBITMQ-PRODUCT.md) |
| Memcached 产品接入方案（已完成） | [history/completed/MEMCACHED-PRODUCT.md](history/completed/MEMCACHED-PRODUCT.md) |
| RustFS 产品接入方案（已完成） | [history/completed/RUSTFS-PRODUCT.md](history/completed/RUSTFS-PRODUCT.md) |
| RustFS 直传上传与清理 share 方案（已完成） | [history/completed/RUSTFS-UPLOAD.md](history/completed/RUSTFS-UPLOAD.md) |
| ClamAV 产品与 API 使用方案（已完成） | [history/completed/CLAMAV-PRODUCT.md](history/completed/CLAMAV-PRODUCT.md) |
| 用 OCI 镜像编译 | [manual/OCI.md](manual/OCI.md) |
| 从安装树产出最小 OCI 运行镜像 | [manual/RUNTIME-IMAGE.md](manual/RUNTIME-IMAGE.md) |
| 看 Package / recipes / bundle / source 的设计关系 | [design/README.md#recipes](design/README.md#recipes) |
| 看 Package 布局与加载流程 | [design/PACKAGE-MIGRATION.md](design/PACKAGE-MIGRATION.md) |
| 复制一个改 recipes 的完整流程 | [agents/EXAMPLES.md](agents/EXAMPLES.md) |
| Product Bundle 索引与独立实例（已完成设计） | [history/completed/Product Bundle 索引与独立安装实例.md](<history/completed/Product Bundle 索引与独立安装实例.md>) |
| LTO 产物的 Strip：按成员格式处理（已完成设计） | [history/completed/LTO-STRIP-ARTIFACTS.md](history/completed/LTO-STRIP-ARTIFACTS.md) |
| phprt 安装期工具（patchelf）与内嵌 rpath 后端验证 | [history/completed/RPATH.md](history/completed/RPATH.md) |
| 依赖和工具声明自己的编译器要求 | [history/completed/依赖和工具声明自己的编译器要求.md](<history/completed/依赖和工具声明自己的编译器要求.md>) |
| 编译器族选择统一（默认 gcc、fedora43clang、删掉 LTO 猜族） | [history/completed/编译器族选择统一.md](<history/completed/编译器族选择统一.md>) |
| Clang 支持、编译器选择与 LTO（已完成设计；受管 LLVM 下载并入 Toolchain 方案） | [history/completed/CLANG-LTO.md](history/completed/CLANG-LTO.md) |
| OCI 构建实例支持 Ubuntu（chown_unmapped = "ignore"） | [history/completed/OCI-UBUNTU-ROOTLESS.md](<history/completed/OCI-UBUNTU-ROOTLESS.md>) |
| Swoole 按版本线分 Recipe（已完成设计） | [history/completed/SWOOLE-PER-LINE-RECIPES.md](history/completed/SWOOLE-PER-LINE-RECIPES.md) |
| Platform Bundle CLI 选择（已完成设计） | [history/completed/BUNDLE-CLI.md](history/completed/BUNDLE-CLI.md) |
| feature 表达式改成加减语义、`-*` 清空（已完成设计） | [history/completed/FEATURE-EXPR.md](history/completed/FEATURE-EXPR.md) |
| libvips 按 Fedora 43 补全 feature、PHP FFI demo（已完成） | [history/completed/LIBVIPS-FEATURES.md](history/completed/LIBVIPS-FEATURES.md) |
| libvips 开发问题的核实与修改：dep `constraints`、lint（已完成） | [history/completed/LIBVIPS-REVIEW-FIXES.md](history/completed/LIBVIPS-REVIEW-FIXES.md) |
| Bundle 统一选择范围选项 DSL（已完成设计） | [history/completed/BUNDLE-LINE-SCOPED-OPTIONS.md](history/completed/BUNDLE-LINE-SCOPED-OPTIONS.md) |
| Product Package 声明精简（已完成设计） | [history/completed/Product Package 声明精简方案.md](<history/completed/Product Package 声明精简方案.md>) |
| PHP 核心组件收敛（已完成设计） | [history/completed/PHP 核心组件收敛方案.md](<history/completed/PHP 核心组件收敛方案.md>) |
| Strip 安装策略与产物处理（已完成设计） | [history/completed/STRIP-POLICY.md](history/completed/STRIP-POLICY.md) |
| 构建加速与默认产物裁剪（已完成设计） | [history/completed/构建加速与默认产物裁剪.md](<history/completed/构建加速与默认产物裁剪.md>) |
| 组件间依赖与 feature 转发（已完成设计） | [history/completed/组件间依赖与feature转发.md](<history/completed/组件间依赖与feature转发.md>) |
| 组件全禁与最小安装（已完成设计） | [history/completed/组件全禁与最小安装方案.md](<history/completed/组件全禁与最小安装方案.md>) |
| PHP 扩展 http / raphf 接入（已完成设计） | [history/completed/http-raphf接入.md](<history/completed/http-raphf接入.md>) |
| 包级 LTO 声明与原生开关（已完成设计） | [history/completed/LTO-PACKAGE-MODES.md](history/completed/LTO-PACKAGE-MODES.md) |
| PHP 产品的 GCC LTO 接入与 Zend 兼容（已完成设计） | [history/completed/PHP-LTO.md](history/completed/PHP-LTO.md) |
| 构建期运行时库隔离（已完成设计） | [history/completed/构建期运行时库隔离.md](<history/completed/构建期运行时库隔离.md>) |
| 组件与依赖命名作用域修正（已完成设计） | [history/completed/组件与依赖命名作用域修正方案.md](<history/completed/组件与依赖命名作用域修正方案.md>) |

## 未实现方案

| 方案 | 说明 |
| --- | --- |
| [nginx 第三方模块接入方案](plan/NGINX-MODULES.md) | 按项接入 geoip2、naxsi、ModSecurity v3（含 yajl / libmodsecurity 依赖）等第三方模块，每项通过构建与运行期烟测后更新进度 |
| [PHP 领域代码优化方案](<plan/PHP 领域代码优化方案.md>) | 项目锁、按命令拆分 `run_body`、命令语义修正、PHP 专属行为移入 recipe、plan 可解释性与失败报告 |
| [PHP 领域 Package 与 Bundle 优化方案](<plan/PHP 领域 Package 与 Bundle 优化方案.md>) | 内置扩展 recipe 跨系列共享加覆盖、Bundle 继承、full-ext 列表 audit 检查、新增系列固定步骤 |
| [固定范式基础重构](plan/固定范式基础重构.md) | 当前基础重构的执行方案：固定范式、单一 Plan、执行边界和分阶段验收 |
| [Package 与 Bundle 声明模型梳理及渐进式重构](<plan/Package 与 Bundle 声明模型梳理及渐进式重构.md>) | Product Package 声明形态已被已完成的 Product Package 声明精简方案取代；本页保留其他方向的讨论，不修改 Bundle 和 Component Package |
| [构建产物契约与运行时依赖解析重构](plan/构建产物契约与运行时依赖解析重构.md) | 把产物声明、产物消费、运行时加载拆成三个层次；产物 type、ELF 读取均已定。运行时部署已由 [DEPENDENCY-LAYOUT](history/completed/DEPENDENCY-LAYOUT.md) 落地，本方案余下产物契约 M1/M2 |
| [lua-resty 运行时库的落盘与查找](plan/LUA-RESTY-LIBS.md) | 已实现：`lua-resty-core` / `lua-resty-lrucache` 装进自己的 opt 前缀，安装阶段复制到产品树 `share/lua/5.1`；lua-nginx-module 按 `cycle->prefix` 把该目录加进默认 `package.path`，不需要包装脚本或改 conf |
| [扩展与依赖主线版本升级方案](plan/扩展与依赖主线版本升级方案.md) | 汇总上游扫描发现的主线 / 补丁候选，约定旧线保留、按 PHP 系列实测兼容后写 Bundle 默认线，并覆盖 PHP、nginx、GreatSQL 的测试矩阵 |
| [static-php-cli 剩余扩展接入方案](<plan/static-php-cli-剩余扩展接入方案.md>) | 汇总 static-php-cli 对比下的剩余外部/内置扩展、C2 余项、C3、C4、内置 `dba` / `odbc`、PIE 候选和版本补线；按项接入，每项测试通过后更新本页进度记录，作为剩余扩展接入的统一入口 |
| [Toolchain 层重构](plan/TOOLCHAIN.md) | Toolchain 作为完整单元统一声明、`goruntime` 推广为 `[runtime]`、编译器 wrapper（分发 / 日志 / 泄漏审计 / 强制注入）与 Zig 接入；先参考 Spack、Nix、static-php-cli 再讨论 |
| [源码补丁：patch 与 prepare 并存](plan/PATCHES.md) | 讨论稿：现有 prepare 的风险统计、patch / prepare 分界、参考 Spack / Nix、patch 不单独成包、一等 patch 草案、meson 在 prepare / make 里调用 patch 的过渡做法与缺口 |
| [编译器 wrapper：原型进度与实测](plan/CC-WRAPPER.md) | 研究原型（worktree `phprtv3-ccwrap`）：参数顺序、autoconf / cmake / meson 实测、glib 复现 meson 删 rpath 和补丁验证、并发与内存讨论、下一步 |
| [对照 static-php-cli 的构建体系改进](<plan/对照-static-php-cli-的构建体系改进.md>) | 在扩展静态编译、第三方库静态化和产物裁剪/可复现三方面对照 static-php-cli，列出 P0-2～P2 改进项和验收方式 |
| [构建后验证与组件测试方案](plan/构建后验证与组件测试方案.md) | 对照 static-php-cli 的 `--ri`、ext-tests 和 SAPI 烟测，定义安装后结构验证、组件功能烟测、SAPI 与版本升级测试分层；当前只写方案，不新增 PHP 功能测试代码 |
| [补丁回写可配置与按版本回放](plan/补丁本地源与可信复用.md) | `[catalog] write_back` 默认不回写 `source.toml`；`--lock` 回放时 `source.toml` 之外的版本先按导出的 `{项名}/{文件名}` 命中缓存，没缓存再从上游列表按版本找到并下载 |
| [版本升级开发流程](plan/版本升级开发流程.md) | 随版本升级开发持续修订的流程草案：源码回填、声明与默认线、单线最小构建、矩阵验收、失败处理和记录字段 |
| [运行镜像（OCI 产出）剩余方案](plan/RUNTIME-IMAGE.md) | 已落地部分见 [manual/RUNTIME-IMAGE.md](manual/RUNTIME-IMAGE.md)；剩余 target 入口、其余产品、compose、`plan --json` 和 base 自动拉取 |
| [OCI 构建实例自动准备 CA 证书方案](plan/OCI-CA-CERTIFICATES.md) | 保持 `copy_ca_bundle` 复制到安装树的方式；OCI 实例缺系统 CA 时在实例内自动安装 `ca-certificates` 再复制，离线缺失报错，宿主行为不变 |
| [场景环境工具（prun）](plan/STACK.md) | 讨论稿：phprt 之上另建面向应用开发者的命令，调用 phprt 的 CLI + JSON 接口组合场景（先用现有的 php-fpm + nginx + sqlite + WAF），按片段生成项目配置，前台 / systemd --user / supervisor 启停；生成文件归用户，带锁可复现 |
| [离线构建：离线包与镜像的导出导入](plan/OCI-OFFLINE.md) | 四个互相独立的 CLI 功能，用户按场景组合：`export-repo`（从 DVD / 本地仓库或按 ISO GA 基线挑出产品需要的系统包）、`buildimages export` / `import`（实例镜像导出导入）、`buildimages add-repo`（本地仓库配置进实例）；附组合用法 |
| [PostgreSQL 产品（pgsql）接入方案](plan/PGSQL-PRODUCT.md) | 新增 `pgsql@18` / `pgsql@19` 服务端产品：先最小编译，再参考 postgresbuild / Nixpkgs / Homebrew 等同类工具，按兼容优先、最新其次选择依赖并盘点 feature；复用 phprt 的跨产品依赖、bundle、lock、离线与安装树能力 |
| [MariaDB 产品（mariadb）接入方案](plan/MARIADB-PRODUCT.md) | 核心产品 `mariadb@11.4` / `mariadb@12.3` 已实现（server/client + managed 依赖）；systemd、jemalloc、mariabackup、压缩 provider、client-zstd、rocksdb、connect、spider 和 mroonga feature 已接入，其余 feature 仍按本方案逐步接入 |
| [jemalloc 接入讨论稿（GreatSQL / PHP / nginx）](plan/JEMALLOC.md) | 基础 dep 已加入；产品接入仍讨论中、未确认：记录上游事实、候选方向、风险和待确认问题 |

## 目录含义

```text
docs/
├── README.md              全局索引，只有这一份
├── GLOSSARY.md            共享名词表
├── manual/                使用手册：怎么用、怎么配、输出怎么读
├── design/                设计文档：模型、约束、架构
├── agents/                用户侧 agent 的操作约束和步骤
├── plan/                  未实现方案
└── history/
    ├── completed/         已完成方案
    └── notes/             一次性验证记录、设计走查
```

`docs/` 根目录只放 `README.md` 和 `GLOSSARY.md`。其它文档按状态放进对应目录，不要平铺在根目录。

## 文档状态规则

1. **`manual/`、`design/`、`agents/` 只写已实现的行为。** 命令、配置键、输出和错误信息必须和代码一致，示例要能直接复制执行。不得把 `plan/` 里的未实现内容当作现状引用。
2. **`plan/` 只放未实现方案。** 每篇文首写明「状态：方案，未实现。」，并写清落地后要同步哪些现行文档。读它可以理解设计意图，但不能拿它判断当前命令会做什么。
3. **`history/completed/` 放已经整篇落地的方案。** 文首写明完成状态、日期和 commit，并指向现行文档；只作历史，不再作为实施依据。
4. **`history/notes/` 放一次性记录。** 文首写明「一次性记录，不作实施依据」并指向现行文档；只说明当时怎么验证、为什么这么定。
5. **方案完成后的移动方式：**
   - 整篇落地：从 `plan/` 移到 `history/completed/`，同时把行为写进 `manual/`、`design/` 或 `agents/`，并更新本索引。
   - 只落地一部分：已落地部分并入现行文档，`plan/` 只保留未完成部分，不把过时做法留在方案正文里当现状。
   - 放弃的方案：直接删除，不在 `plan/` 或 `history/` 保留「已废弃」说明。
6. **新增文档必须在 `docs/README.md` 登记。** 只改现有文档时，同步它所在目录的子索引（`manual/README.md`、`design/README.md` 或 `agents/README.md`），不要只改正文。
7. **链接用相对路径。** 指向设计章节时用显式锚点（如 `design/README.md#recipes`），不依赖中文标题自动生成锚点。移动文件后同步改链接，不保留旧路径副本。

## 发行版包含哪些文档

发行版只带下面这些文档，不带 `plan/` 和 `history/`：

```text
docs/README.md
docs/GLOSSARY.md
docs/manual/
docs/design/
docs/agents/
```

`design/` 是**刻意随发行包分发**的：用户会让自己项目里的 agent 修改 `packages/`、`bundles/` 里的 Package、Recipe、Bundle 和 `source.toml` 做定制，agent 需要读设计文档判断改动是否违反约束。同一份设计文档也约束仓库里开发 phprt 的 agent，避免实现方向偏离设计。

`plan/` 是未实现方案，`history/` 是开发记录，两者只服务仓库内的方案评审和开发历史，不发给用户。

## 仓库开发文档

`AGENTS.md` 是 phprt 仓库自己的开发约定，面向改 Rust 和 Package recipes 的开发者，不属于发行版用户手册。文档目录怎么分层、改功能要同步哪篇文档，以 `AGENTS.md` 第 1 节为准。
