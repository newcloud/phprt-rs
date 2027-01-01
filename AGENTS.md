# phprtv3 开发约定

## 1. 文档必须和代码同步

文档入口是 [docs/README.md](docs/README.md)，它按读者链接 `manual/`、`design/`、
`agents/`、`plan/` 和 `history/`。README 只放使用示例，设计细节写进 `docs/`。

目录按读者和状态分五类，新文档不要放错：

| 目录 | 内容 | 规则 |
| --- | --- | --- |
| `docs/manual/` | 使用手册：安装、命令、配置、输出、recipes 快速入门、产品专用说明 | 必须与代码一致，能被直接复制执行 |
| `docs/design/` | 已实现的设计：recipes、bundle、catalog、domain、solver、架构 | 随发行包分发，供开发 agent 和用户 agent 共用 |
| `docs/agents/` | 用户项目里的 agent 改 recipes 的约束、步骤、示例、验收 | 随发行包分发；不写 Rust 开发流程 |
| `docs/plan/` | 未实现的方案 | 文首写「状态：方案，未实现」；现行文档不得把它当作已实现引用 |
| `docs/history/` | `completed/` 已完成方案、`notes/` 一次性验证记录 | 只说明当时怎么做，不作实施依据 |

- **新增功能**：改主文档的模块/决策/索引，再写对应子文档；新子文档必须在
  `docs/README.md` 登记，并在所属子索引（`manual/README.md`、`design/README.md`、
  `agents/README.md`）里加链接。
- 方案落地或被放弃时，同步移动/删除文档：落地后从 `plan/` 移到
  `history/completed/`，行为写进 `manual/`、`design/` 或 `agents/`；放弃后直接删，
  不保留「已废弃」说明。
- **修改功能**：同步更新字段表、示例、错误信息、输出格式，保证文档与
  `cargo run` 的实际输出一致。
- **删除功能**：同时删除 README、主文档、子文档里所有相关段落和示例。
  不保留「已废弃」「以前支持」之类的说明。
- 文档里的命令和输出要能直接复制执行；改了参数或输出标签就改文档。

改动与文档的对应关系：

| 改动 | 要更新的文档 |
| --- | --- |
| 项目配置、子命令、`产品@系列`、`--component`、`--dep`、错误 | `docs/manual/USER.md` |
| 安装 / add / remove 流程、输出、state、`--lock`、下载、解压 | `docs/manual/USER.md` |
| 构建顺序、环境、签名跳过、日志、rpath、ini、入口 | `docs/manual/USER.md` |
| recipes 文件地图和常见改法 | `docs/manual/RECIPES.md` |
| PHP configure、扩展、FrankenPHP | `docs/manual/PHP.md` |
| nginx 模块安装 / 配置 | `docs/manual/NGINX.md` |
| 构建环境（`buildimages`）：镜像缓存、实例、锁、自动装包 | `docs/manual/OCI.md` |
| 跑完 OCI 构建镜像测试 | `packages/images.toml` 的 `[support_oci.*]`（通过的镜像写 `image`，已知限制写 `remark`） |
| recipe 字段、ctx、LINES、catalog/bundle | `docs/design/CONTRACT.md` |
| recipes 四层模型和硬约束 | `docs/design/RECIPES.md` |
| 新增/更新版本线、补丁号、catalog 下载地址、扩展默认规则 | `docs/design/ADD-RECIPE.md` |
| 上游开关盘点、feature 取舍、默认值判据 | `docs/design/FEATURES.md` |
| 选线、依赖线交集、依赖边、子功能传播 | `docs/design/SOLVER.md` |
| 产品共享 profile、工具最低版本、安装后动作、入口模板 | `docs/design/PRODUCT.md` |
| 构建期工具与编译器档位 | `docs/design/TOOLS.md` |
| catalog 数据模型 | `docs/design/CATALOG-MODEL.md` |
| catalog 自动更新（维护者） | `docs/design/CATALOG-UPDATE.md` |
| 运行镜像（最小实现） | `docs/manual/RUNTIME-IMAGE.md`；剩余部分 `docs/plan/RUNTIME-IMAGE.md` |
| 模块职责、数据流、关键决策、目录 | `docs/design/DESIGN.md` |
| 用户 agent 的操作步骤和验收 | `docs/agents/PLAYBOOK.md`、`docs/agents/VALIDATION.md` |
| 可选：新增产品 / 组件 / 依赖库 / 工具、或增加 systemd / 运行时库 / 启动配置时记录包内知识 | 对应包各自的 `share/`（`NOTES.md`、按需 `.example` 模板、测试脚本）；说明见 `docs/design/ADD-RECIPE.md` §1.1 |

- **可选知识留存：把包内使用材料和经验放在各自包内 `share/`**（不强制）。如果新增
  产品、组件、依赖库或工具，或给现有包增加了 systemd、jemalloc / 运行时库、服务配置
  等需要使用者配置或验证的能力，可以把相关记录留在对应包目录下的 `share/`，方便以后
  人和 agent 在包里直接回顾，不用重新摸索或反复询问：
  - 产品：`packages/product/<产品>/share/`
  - 组件：`packages/components/<产品>/<名字>/share/`
  - 依赖库：`packages/dep/<名字>/share/`
  - 工具：`packages/tools/<名字>/share/`
  
  常见的记录方式是按需放 `NOTES.md`、`.example` 配置模板、可执行测试脚本：配置模板可
  记录实际可用的 systemd unit / drop-in / `EnvironmentFile`、运行时库加载（如
  `LD_PRELOAD`、`MALLOC_CONF`）和对应配置选项；工具可记录多路径 / 补丁变体（例如
  meson 打补丁与不打补丁两类）的适用条件和验证结果。目的是让知识可回顾，不要求每个包
  都具备全部文件。
- **尽量按包分开写**：同一份 `share/` 或手册通常只写该包自己的使用材料；如果两个
  产品/组件/依赖库/工具内容不同，建议写在各自的 `share/`，避免把某个产品的配置混到
  另一个包的手册里（例如 PHP 的文档和 `share/` 通常不写 GreatSQL 的 my.cnf / systemd）。

## 2. 不开发没明确要求的使用方式

与 `/home/z/AGENTS.md` 的开发原则一致：只实现明确说出的用法、参数、默认值和行为；
推荐先讨论，用户确认后再写。已实现但属于自作主张的部分要撤掉。

## 3. 不要确认显而易见的事

- 组件对必需依赖是事实，不是可选项：curl 一定依赖 libcurl，openssl 组件一定依赖
  dep openssl。直接按契约写进 recipe，不要拿这类问题让用户确认。
- 同一能力有多种等价写法时，直接选一种定下来、写进契约和文档，不要把选项抛回给用户。
- 只对真正有歧义、会影响外部行为的决策提问；能从领域常识或现有契约直接推出的，
  自己定，并在实现里体现。

## 4. 版本数据规则

- 版本声明原则（详见 `docs/design/ADD-RECIPE.md` §2）：只声明“我们主动适配”的线。
  默认用最新、ABI 兼容的依赖不逐系列重复声明；不写就是沿用 bundle 默认 / 唯一可用线。
  例外（某系列与某线不兼容）必须写进约束并注明原因。主线默认只写一处（bundle 的
  `[deps]`），组件约束只写允许/不允许的事实。
- 新增版本线的判据：产品需要、有必要主动适配最新、产品支持、有特殊功能或性能收益；
  四条都不成立就不加。“能编过”不等于“值得加”，也不追每个上游版本；加线要跑 build
  验收并在注释里写清适配理由。
- agent 不要过度使用“省略即默认”这条：
  - 已知的不兼容、构建失败、行为差异不能省；
  - 不能为了“可配置”新增未验证的线（每条线都要有 catalog 地址并通过构建）；
  - 不要把同一个默认线在每个系列里重复一遍，也不要靠约束恰好剩一条来隐式选线；
    看到 `自动使用唯一可用线` 时，要么在 bundle 写明确默认，要么把约束收敛成只写例外。
- 补丁号默认只写在 `packages/**/source.toml`；recipe、bundle 不写补丁号，唯一例外是
  bundle 的声明性 `pin`。state 只记录实际装过的 `line` / `version`，不复制 `url` /
  `sha256`；解析时 `--lock` 从 state 取版本、从 `source.toml` 取源码，详见
  `docs/manual/USER.md`。
- **Bundle `pin` 只用于确有特殊兼容原因的库，禁止当作测试通过的手段。** 使用前必须先确认：
  当前线内最新补丁与目标系列确实不兼容（有源码要求、configure 检查或实测错误作为依据），
  且 catalog 没有现成可用的兼容版本线。不允许为了绕过构建失败、掩盖依赖不兼容或省事而
  pin；也不允许靠删除 catalog 版本、修改版本数据或放宽约束来规避问题。
- 使用 `pin` 时必须在同一处紧邻写注释，说明：①最新补丁为什么不兼容（具体版本要求或
  错误）；②目标系列为什么不能换到其他线；③为什么 pin 的旧补丁兼容；④catalog 仍保留
  新补丁给哪些系列。没有说明的 `pin` 视为不合规。
- `pin` 只作用于确实受影响的 Bundle，限定到该系列，不做全系列 / 全局 pin；同一产品
  系列默认 Bundle 与变体 Bundle 需要固定到同一兼容补丁时保持一致。`pin` 引用的补丁必须已在
  `source.toml` 中存在，`pin` 不修改 catalog。
- 涉及 `pin` 的改动要在汇报中单列理由和 `plan` 解析结果，方便 review 确认不是为测试
  通过临时添加。
- `[components]` 只写有独立版本线的组件；依赖库默认线写 `[deps]`。bundled 组件没有版本线，不能写 `[components]`。
- catalog 上的注释不删除。改地址、改版本时同步更新注释内容，保留原意。
- catalog 的一条线是一个补丁数组：默认取数组中版本最大的补丁，和顺序无关。
  新补丁直接加进数组，旧补丁保留不删除。产品、组件、依赖库的所有线都适用；
  显式安装旧版本、`--lock`、`scheme --lock` 按版本从数组里取源码，缺失时报错，
  而不是改用最大版本。
- 填 catalog 前先按 `docs/design/ADD-RECIPE.md` 判断下载地址是否跳转：跨站点跳转写跳转后的
  最终地址并注释说明；同一发布方的临时签名跳转写稳定发布地址。
- dep recipe 不写产品关系；产品与库版本的对应写在消费组件或产品里。
- 外部组件的版本线和支持系列写在 `package.toml` 的 `[compat]`；内置组件的依赖约束和
  产品自身的依赖线写产品包 `package.toml` 的 `[components.<名>.deps]` / `[deps]`。
  产品包 `series` 为字符串时表示单系列，依赖表直接写依赖槽；为数组（至少两个元素）时
  表示多系列，依赖表按 `[deps."<系列>"]` / `[components.<名>.deps."<系列>"]` 分表。
- `target(ctx)` 只写构建参数，不判断兼容性。
- 内置组件清单写在产品包 `package.toml`：有独立 Recipe 的组件显式登记在
  `[component_recipes]`（组件名 = 当前 Package 目录内相对 `.star` 路径），默认启用的
  内置扩展（如 bcmath / calendar / ctype / exif / fileinfo / iconv / phar / posix /
  tokenizer / pdo / session）必须有 Recipe 并进入默认 Bundle 的 `[default_components]`；
  `core_components` 只列无法拆分、固定编入的 PHP 核心扩展和内部组件（如 date / filter /
  hash / json / pcre / random / reflection / spl / standard、lexbor / uri），不作为普通
  可选组件；`mysqlnd` 不单独登记，启用 mysqli / pdo_mysql 时由 PHP 隐式编入。关闭参数写在产品 Recipe 的 `bundled_disable`；component recipe 不写 `origin`、
  `static_enable`、`static_disable`，用 `ctx["is_bundled"]`。
- 上游源码要先改再编时（如删除已移除头文件的 include），或需要把只有 `config0.m4`
  的扩展准备成 `config.m4` 时，component recipe 用
  `prepare = [...]` 写 shell 命令：standalone 构建之前执行、必须幂等、会进构建签名；
  能用 configure 参数解决的事不要写 prepare；通用构建执行器不按文件名自动处理。
- 默认安装集合写在 bundle 的 `[default_components]` 表（条目只写 `{}`，必须是文件最后
  一个表）；组件被选中时的默认 `mode` / `features` / `deps` 写在
  `[component_options.<组件>."<作用域>"]`（外部组件用版本线，bundled 组件用产品系列），
  依赖 / Provider 的默认 `features` / `variant` 写在 `[dep_options.<槽>."<包@包线>"]`。
- 产品域（如 PHP 的 sapi / thread_safety、nginx 的 modules）用
  `product(domain = {...})` 声明，段名就是命令行参数名；默认值写在 bundle 的
  `[段名] default`。段必须逐系列写完整，不放进 `_profile.star`，也不做共享常量；
  版本差异直接写在该系列文件。解释段的代码放 `src/domain/<产品>.rs`。
- `disable_flags` 只能写该版本上游真实支持的禁用参数；必须查 `configure --help` /
  `configure.ac`，不能按 `--enable-*` 推断。没有就留空，未选中时不生成参数。
- 段条目的 `config` 类型只支持 `string` / `list`，模板必须含 `{value}`；未知段、
  未知条目、未知配置项、类型不匹配、重复项都必须报错，不静默忽略。
- `requires` 只看同段内的条目，缺项时报错，不自动补；说明用 `on_fail = error_msg(...)`。
- 组件被选中时的默认 feature 写在 `[component_options.<组件>."<作用域>"]`；旧
  `[component_presets]` / `[dep_features]` / `[dep_variants]` 和内联默认组件 Options
  已被拒绝，并给出迁移提示。
- 新增或修改 component / dep recipe 时，必须按 `docs/design/FEATURES.md` 盘点上游选项：
  跑 `phprt audit`，把每个选项处置成 `configure` / `features` / `ignored`（含理由），
  默认值按该文档的四条判据写进 bundle；`audit` 不通过不算做完。
- 常用 / 有需求的开关要开发，不能一律记成 `ignored`：需要新库就加 dep recipe，
  用 feature 的 `needs` 让它只在选中时引入。`ignored` 只留给少用、调试和缺依赖未排期的项。
- 组件自己的条件能力用 `requires` 声明，不写成 `target(ctx)` 里的 if：
  `feature(configure=[...], requires={"product": ["8.5","8.6"], "dep": {"openssl": ["3.5","4.0"]}})`。
  显式选择不满足时报错并说明是哪一条不满足；bundle 默认不满足时提示并丢弃。
- 新增/删除版本线时同步改对应包的 `source.toml`、消费方 `package.toml` 的约束，
  必要时改 Bundle。
- 每个产品系列必须有对应的 `bundles/product/<产品>/<产品>@<系列>.toml`（默认 Tag；
  非默认 Tag 为 `<产品>-<tag>@<系列>.toml`）和 `packages/product/<产品>/<系列>.star`；
  Product Bundle Header 固定为 `product` / `series` / `package_name` / `tag`，改完跑
  `python3 scripts/check-bundles.py`。
- 产品共享 profile 写在 `products/<产品>/_profile.star`，只定义 `PROFILE`；
  系列 recipe 用 `profile = PROFILE`，差异用 `extend_profile(PROFILE, ...)` 覆盖
  （tools 按名字合并、env 按 key 合并，其他字段传了才替换）。
- 依赖来源能力写在消费边：产品 / 组件 recipe 的 `needs` 里用
  `need("icu", sources = [...], configure = {来源: [参数]})`，dep recipe 不声明来源。
  默认来源写 bundle `[dep_sources]`，CLI 用 `--dep '槽=source:managed|bundled|system'`
  覆盖。`bundled` / `system` 等价于没有这个依赖：不选线、不加载 dep recipe、不下载 /
  构建、不生成节点；只有 managed 消费版本线。没声明来源的槽写 `source:` 直接报错。
- bundle 的 `[deps]` 和 CLI 的 `--dep` 都是硬要求：与已选组件的版本线约束冲突时
  直接报错，不会自动换线；要换必须显式写 `--dep`，并同步改 bundle，别让默认线
  和组件选择长期不一致。
- 新增 recipe 的硬校验（写错会直接加载失败，不静默忽略）：
  - `Target` 拒绝未知字段；旧的 `host_tools` 已删除，写了会报错；
  - `tools` 里不能写 `gcc` / `g++` / `gxx` / `cc` / `c++`，编译器只属于 `toolchain`；
  - `packages/tools/<名字>/<名字>.star`：`source.toml` 有同名条目就按版本下载构建；没有
    就是系统提供（如 perl），只读 `feature_checks`，不下载不编译。只能用
    `tool_target(...)`，不能声明 `needs` 或产品 / 组件字段；
  - `toolchain` 的档位不能重叠，`gcc` 档位只写 `cflags`、`gxx` 档位只写 `cxxflags`。
- 构建期工具统一写在 `tools`，可带版本区间：
  `tool("make", min = "4.0")`、`tool("autoconf", min = "2.68")`。
  产品 profile 的 `tools` 只作用于产品和组件；依赖不继承它，`defs.star` 的 `dep()`
  给每个依赖注入产品无关的 `make` / `ar` / `ranlib` / `sh` 基线，其余命令
  （cmake、nasm、perl）写在该 dep 的 `tools`。解析宿主优先，宿主不满足时
  复用 `.phprt/build/tools`，再否则从 `packages/tools/<名字>/<名字>.star` 构建；同名工具允许
  多版本并存。gcc / g++ 不写在 `tools` 里，由产品系列 recipe 的
  `toolchain = TOOLCHAIN` 声明档位；dep / tool 需要 C++ 等编译器时在自己的 recipe 里写
  `toolchain(gxx = [...])`，只写版本范围（只做检查），产品不替依赖声明。phprt 安装阶段自己用的
  工具（patchelf）写在 `packages/install-tools.toml`，不写进产品 profile。详见 `docs/design/TOOLS.md`。
- 安装后行为写在产品 profile 的 `post_install`：`ensure_dir` / `write_file` /
  `copy_ca_bundle` / `write_component_ini`。不往 Rust 里加产品专用分支，也不使用
  任意 shell；需要改上游源码的命令仍写在组件的 `prepare`。组件 ini 的目录由
  `write_component_ini` 声明，Rust 不写死 `etc/conf.d`。
- 入口模板放在 `products/<产品>/` 下，用 `entry_template = "entry.sh"` 引用。

## 5. 验收

按改动范围跑最小但能证明行为的测试，不要默认每次改一小处就跑全量
`cargo test --workspace`：它包含多组逐个启动 `phprt` 的完整 plan 集成测试，
单组可达 1–2 分钟，很多改动根本碰不到这些路径。

- 文档 / Bundle 文本：`python3 scripts/check-docs.py check`、`python3 scripts/check-bundles.py`。
- 单个 Rust 模块：`cargo test --bin phprt <模块>`，必要时加对应集成测试（如
  `cargo test --test strip_policy`）。
- 共享解析 / 求解 / Bundle / State / Marker / 构建逻辑：`cargo test --bin phprt`
  加直接相关的集成测试（如 `plan_lock`、`platform_bundle`、`dep_source`、`static_plan`
  中相关用例）。
- 发布：至少跑 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
  受影响范围的测试、`cargo build --workspace --release` 和上面两个检查脚本；
  不要求每次发布重复全量慢集成测试。
- CI（`.github/workflows/ci.yml`）只在推送 `v*` tag 时打包发版，不跑测试；
  发版前按上面的发布项确认，不要靠“全量全过”代替判断。

### 慢测试

全量 `cargo test --workspace` 保留作周期 / 大改回归，不作为日常迭代或每次发布的固定步骤。
默认会跳过带 `#[ignore = "slow: ..."]` 的测试；这些测试覆盖完整产品系列矩阵或逐个坏 recipe
加载，单条要 10 秒以上，全部跑一遍会占掉大部分测试时间：

| 测试 | 为什么慢 |
| --- | --- |
| `tests/recipe_smoke.rs::every_product_series_plans` | 每个产品系列都跑一次完整 `plan` |
| `tests/domain.rs::embed_is_available_before_86_without_cli` | 7.4–8.5 每个系列各跑一次 `plan` |
| `tests/domain.rs::embed_static_is_available_before_86` | 同上，静态 embed 全系列 |
| `tests/opcache.rs::legacy_series_plan_opcache_as_shared` | 7.4–8.4 每个系列各跑一次 `plan` |
| `tests/static_plan.rs::constraint_declarations_are_validated` | 每个坏 recipe 用例都重新加载一次 recipes |

只跑某一条慢测试：

```bash
cargo test --test recipe_smoke every_product_series_plans -- --ignored
```

新增慢测试时同样写 `#[ignore = "slow: <原因>"]`，并更新这张表；不要用环境变量
或 `#[cfg]` 做隐式跳过，默认跳过和显式运行必须一眼能看出来。


cargo run -- audit php@8.5                        # 上游开关必须全部处置
cargo run -- install php@8.5                      # 默认组件 + PHP
cargo run -- install php@8.5 --sapi cli --disable-default-component openssl --disable-default-component curl --disable-default-component libxml  # 只装 PHP
cargo run -- add php@8.5 swoole
cargo run -- add php@8.5 xdebug
cargo run -- install php@8.5
cargo run -- remove php@8.5 xdebug
cargo run -- install php@8.5 --component 'curl=mode:shared,dep:libcurl[ssl,nghttp2]'
cargo run -- install php@8.5 --component gd
cargo run -- install php@8.5 --component 'gd=dep:jpeg[simd]'
cargo run -- install php@8.6 --component 'gd=mode:shared,dep:jpeg[-simd]'  # 显式关闭默认 SIMD
cargo run -- install php@8.5 --component 'gd=feature:[jpeg,webp,freetype,avif]'
cargo run -- install php@8.6 --component 'gd=feature:[jpeg,webp,freetype,tiff,heif,imagequant,uhdr]'  # 8.6 的 gd 新后端
cargo run -- install php@7.4 --component swoole # swoole 4.8 + openssl 1.1.1
cargo run -- install php@8.2 --component swoole=version:6.0
cargo run -- install php@8.5 --component swoole --dep openssl=4.0
cargo run -- install php@8.5 --component swoole=version:4.8 # 必须失败
cargo run -- install                            # 必须提示指定产品
cargo run -- install php@8.5 nginx@1.29         # 必须失败：一次只能一个产品
cargo run -- list
cargo run -- show php@8.5 --installed
cargo run -- show php@8.5 --pending
cargo run -- plan php@8.5 --json
cargo run -- update php@8.5

cargo run -- install php@8.5 --downloads                       # 只下载，不写 state
cargo run -- install php@8.5 --component swoole --downloads
cargo run -- install php@8.5 --downloads --offline             # 缓存空时必须失败
cargo run -- install php@8.5 --component swoole --offline      # 下载+解压+编译+写 state

cargo run -- install nginx@1.29
./.phprt/nginx-1.29.8/sbin/nginx -V
cargo run -- add nginx@1.29 lua-nginx-module
cargo run -- install nginx@1.29
ls .phprt/nginx-1.29.8/modules/

./myphp-8.5 -v
./myphp-8.5 -m | grep -E 'openssl|curl|swoole|xdebug'
```

测试和文档都对上才算改完。

### 容器里测构建

验证「构建环境里没有某工具」这类分支（如 `goruntime = "system"`）用
`tests/frankenphp-podman.sh`（podman + debian:13，整轮约 2 分钟）；坑点见
[docs/history/notes/PODMAN-BUILD.md](docs/history/notes/PODMAN-BUILD.md)。

临时的验证 / 对比测试也要落盘：脚本和一句话记录放进
`tests/ci/history/<时间戳>-<主题>/`（`test.sh` + `note.md`，格式见
[tests/ci/README.md](tests/ci/README.md)），不要只在对话里跑完就丢。

## 6. recipes 只声明约束，不提供默认行为

recipes 中所有配置都是声明约束，不是默认行为。如 `modes = ["static"]` 代表只支持
static 方式编译。当行为与声明约束冲突时报错，没有其他 fallback 行为。

CLI 参数 `--static` 是意图：用户需要把产品编译成静态程序。当 recipes 的 `modes`
中有 `static` 时，会推导出用 static 方式编译这个 recipe。bundle 中配置是默认行为，
能被 `--static` 意图修改掉。

CLI 中用户通过 `--dep` 或 `--component` 明确指定了哪个 mode 时，是用户明确指定，
能替换 `--static` 推导出的意图。
