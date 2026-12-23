# PHP 扩展第二批（static-php-cli 参考）接入方案

状态：部分实现。C1 已于 2026-12-20 落地、`raphf` + `http` 已于 2026-12-23 落地，
现行支持见 [../manual/PHP.md](../manual/PHP.md) §4.1 与
[../design/PHP-8.6-EXTENSIONS.md](../design/PHP-8.6-EXTENSIONS.md) §3.6 / §3.9；
本页只保留 C2 其余项与 C3～C4 未实现批次。

本文参考 static-php-cli v3 的扩展与依赖配置，规划 PHP 扩展第二批接入。
执行方式延续 [PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md) 的四阶段批量流程：
批量下载与源码分析 -> 批量写 package / bundle -> 单版本集成测试（PHP 8.5） -> 统一多版本矩阵测试（PHP 7.4～8.6 全部系列）。
本页覆盖 PIE 方案中与 static-php-cli 重叠的候选（B3 / B4 / B5 的一部分、B6 的参考实现），
并补充 static-php-cli 已支持、当前 phprt 未接入的扩展；PIE 方案里 static-php-cli
没有的候选（`xattr`、`apfd`、`CSV`、`lzf`、`timezonedb`、`translit`、`jsonpath`、`memprof`、`enchant` 等）
仍留在 [PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md)，不重复列入本页。

当前全部缺口的总表和补齐批次见 [PHP-EXTENSIONS-GAPS.md](PHP-EXTENSIONS-GAPS.md)。

## 1. 目标与参考基线

参考仓库：<https://github.com/crazywhalecc/static-php-cli>，`v3` 分支，提交
`94b63a7`（2026-12-19）。本地只读参考目录：`/home/z/testphp/static-php-cli`。

static-php-cli 的相关事实：

- `config/pkg/ext/`：1 个内置扩展表（56 个 PHP 内置扩展/组件定义）+ 62 个外部扩展 YAML；
- `config/pkg/lib/`：80 个依赖库定义；
- 外部扩展源码来源：PIE 23、GitHub tarball 15、GitHub tag tarball 9、PECL 6、Git 5、
  GitHub release 2、URL 1；
- 支持 PHP 8.1～8.6，以静态编入 PHP 本体为主，`src/Package/Extension/` 中有大量
  静态链接、Windows/macOS 和旧 API 补丁。

与 phprt 的差异和采用原则：

- phprt 覆盖 PHP 7.4～8.6；外部扩展的模式按上游 static/shared 能力和 phprt 实际折叠
  路径判断，不默认只做 shared。static-php-cli 的版本范围和补丁不能直接当作 phprt 的
  支持声明。
- static-php-cli 的 YAML 只作为**依赖关系、源码来源、configure 选项、平台限制**的参考；
  补丁按需要移植：上游支持 static 时，shared 与 static 折叠需要的最小补丁都要评估，
  不能因为只做 shared 就跳过 static。
- 每个扩展的 `compat` 只写实测通过的系列；未测系列不声明。
- 新增外部扩展写入各 PHP 系列 bundle 的顶层线，依赖库默认线写入 `[deps]`；依赖
  版本线要先比较候选版本与 PHP 系列/工具链/ABI 的兼容范围，不能只拿一条默认线了事，
  必要时按系列分线或在分析表保留替代线及选择依据。
- 经 8.6 实测通过的外部扩展同步加入 `php-full-ext@8.6.toml` 默认组件。
  新增内置组件默认不加入 `[default_components]`，除非另行确认。

## 2. 接入范围与批次

### 2.1 批次划分

| 批次 | 扩展 | 依赖与参考 | 优先级 |
| --- | --- | --- | --- |
| C2 复用现有依赖 | `lz4`、`xz`、`fastchart`、`mysqlnd_ed25519`、`mysqlnd_parsec`（`raphf` + `http` 已完成） | `lz4` / `xz` 需把既有 dep 改名为 `liblz4` / `libxz`；`fastchart` 复用 `freetype` 及可选图像库；`mysqlnd_*` 复用 `mysqlnd`、`libsodium`、`openssl`；`raphf` + `http` 见 [../history/completed/http-raphf接入.md](../history/completed/http-raphf接入.md) | P0 |
| C3 新增小型依赖 / PIE B5 | `uuid`、`decimal`、`xlswriter`、`simdjson`、`maxminddb`、`snappy`、`uv`、`yac`、`dba` | `uuid` -> `libuuid`；`decimal` -> `libmpdec`；`maxminddb` -> `libmaxminddb`；`snappy` -> `snappy`；`uv` -> `libuv`；`yac` -> `fastlz`；`xlswriter` 复用内置 `zip` / `zlib` 与 `openssl`；`simdjson` 无新库；`dba` 为内置扩展，handler 与可选 `qdbm` 在阶段 1 确认 | P1 |
| C4 按需重型 | `event`、`gearman`、`wikidiff2`、`luasandbox`、`swow`、`clickhouse`、`fastjson`、`phpser`、`trader`、`memcache`、`pqcrypto`、`grpc` | 新增 `libevent` / `libgearman` / `libthai` / `libdatrie` / `lua51` 等较大依赖，或需要 C++ / Rust（ext-php-rs）/ 大量静态补丁；`grpc` 参考 static-php-cli 的官方 `grpc/grpc-php-ext` + gRPC C++ 库方案 | P2 |
| 不做 | `sqlsrv`、`pdo_sqlsrv`、`rar`、`imap`（全系列）、`glfw`、`gmssl` | 专有 ODBC 驱动或许可证/平台限制；`imap` 已被官方放弃并从 PHP 8.4 移出核心，官方推荐 FFI 等替代方式，7.4～8.3 也不补旧 recipe | — |

C1 已于 2026-12-20 完成并落地（7 个扩展、无新增依赖；验证记录见
`tests/ci/history/20261220-1333-ext-c1/`）；`raphf` + `http` 已于 2026-12-23 完成
（验证记录见 `tests/ci/history/20261223-1509-ext-http-raphf/`）。执行顺序：完成 C2 剩余项、C3；C4 只登记候选，
按实际需求单独评估，不进入本批批量脚本。
同一批次内一次下载全部源码、一次写齐 recipe/bundle、每个 PHP 系列只构建一次 PHP。

### 2.2 各批次的阶段 1 确认点

阶段 1 除了通用的源码 / `config.m4` / 版本边界分析，还要逐项确认：

- `lz4`：源码 `kjdev/php-ext-lz4`；确认 `--enable-lz4` / `--with-lz4-includedir` 与树内
  `liblz4` 的对接；同时把 `packages/dep/lz4` 改名为 `packages/dep/liblz4`。
- `xz`：源码 `codemasher/php-ext-xz`（git main）；确认 `--with-xz` 的路径参数与树内
  `liblzma`；同时把 `packages/dep/xz` 改名为 `packages/dep/libxz`。
- `raphf` + `http`：已完成并归档，见
  [../history/completed/http-raphf接入.md](../history/completed/http-raphf接入.md)
  与 `tests/ci/history/20261223-1509-ext-http-raphf/`。
- `fastchart`：依赖 `freetype`，可选 `libpng` / `libjpeg` / `libwebp`；确认默认只开必需依赖，
  可选图形后端按现有 feature 规则处理。
- `mysqlnd_ed25519` / `mysqlnd_parsec`：先核对上游是否真的只支持 shared；只有源码/
  构建验证确实不支持 static 时才只声明 shared（需记录依据），否则补 static fold。
  需要已有 `mysqlnd`、`libsodium`、`openssl` 组件与库；确认与默认 bundle /
  `php-full-ext@8.6` 的组合。
- `uuid`：评估 `packages/dep/libuuid` 使用 static-php-cli 的 `static-php/libuuid` fork，
  还是上游 util-linux 的独立 libuuid 源码；必须同时满足 static / shared 依赖构建和
  PHP 7.4～8.6 的 `--with-uuid` 路径查找，并比较两套源码的版本线选择。
- `decimal`：依赖 `libmpdec`；static-php-cli 的模块入口符号冲突补丁是否只影响静态构建，
  确认 static / shared 构建是否需要，静态折叠补丁不能默认跳过。
- `xlswriter`：复用内置 `zip` / `zlib`，可选 `openssl`；确认 `--with-xlswriter --enable-reader`
  与 PHP 7.4～8.6 兼容性；shared 与 static 需要的补丁都按实测结果移植。
- `simdjson`：C++ 扩展，无外部库依赖；static-php-cli 覆盖 `config.m4` 的 php-config 检查；
  确认 phprt 的工具链和 C++ 编译参数。
- `maxminddb`：依赖 `libmaxminddb`；确认源码目录布局补丁（static-php-cli 在新源码结构中把
  `ext/maxminddb/ext/*` 移到扩展根）和 `--with-maxminddb` 参数。
- `snappy`：依赖 `snappy`（C++ 库和扩展）；确认 `--enable-snappy` /
  `--with-snappy-includedir` 与树内库路径。
- `uv`：依赖 `libuv` 和内置 `sockets`；上游至少 PHP 8.0（static-php-cli 校验），
  只对实测通过系列写 `compat`，7.4 不声明。
- `yac`：依赖 `fastlz`、可选 `igbinary`；static-php-cli 修补了 allocator / igbinary / json
  的条件编译；确认 static/shared 构建的最小补丁和 feature 开关。
- `dba`：内置扩展，当前 `packages/product/php-*/package.toml` 只登记组件、没有 `ext/dba.star`；
  确认 `--enable-dba` 默认 handler、是否新增 `qdbm` dep feature，按内置组件规则保持默认不启用。

## 3. 关键实现约定

### 3.1 外部组件与依赖命名

- 外部扩展统一放在 `packages/components/php/<扩展名>/`，包含 `package.toml`、`source.toml`
  和 `<扩展名>.star`；`ini = "20-<扩展名>.ini"`，普通扩展不使用 `zend_extension`。
- 模式按阶段 1 结论声明：上游 `config.m4` / phpize / `PHP_NEW_EXTENSION` 支持 static
  折叠且 phprt 具备静态路径时，必须同时声明 `static` / `shared` 并分别验证，不能
  默认只写 `shared`；只有上游或现有构建链确实不支持 static 时才只声明可用模式，并在
  分析表和 history 写明原因。
- 扩展名与现有 dep 槽同名时，按 `libzstd` / `libbrotli` / `libprotobuf` 先例先改 dep 名，
  再写组件：
  - `packages/dep/lz4` -> `packages/dep/liblz4`，同步 libtiff / GreatSQL / bundle / 测试 / 文档引用；
  - `packages/dep/xz` -> `packages/dep/libxz`，同步 libtiff / libzip / bundle / 测试 / 文档引用；
  - 新库统一使用 `libuuid`、`libmpdec`、`libmaxminddb`、`libevent`、`libuv`、`libgrpc` 等
    不与扩展名冲突的包名。
- `package.toml` 的 `[compat]` 只写经多版本矩阵实测的 PHP 系列；`package.toml` 的 `recipe`
  与目录名保持一致。源码版本线、sha256 写入 `source.toml`，recipe / bundle 不写补丁号。
- 新增或复用 dep 的版本线按现行 `ADD-RECIPE.md` 选择，但不能只默认一个版本了事：
  阶段 1 列出候选版本线及适用 PHP 系列、C++ 标准、ABI/API、pkg-config 最小版本；
  选择更合适的默认线写入 PHP bundle `[deps]`，跨系列不一致时按系列分线或保留备选线。
  分析表记录选择依据；依赖库的 static / shared 两种变体都要按消费方需要实现和验证。

### 3.2 补丁与 configure 参数

- 先使用上游 configure 参数和现有 `features` / `ignored` 机制；需要改源码时使用 component
  recipe 的 `prepare = [...]`，命令必须幂等并进入构建签名；能用 configure / pkg-config
  解决的不要写 prepare。
- static-php-cli 的补丁按下表筛选：

| 来源 | 只用于 static 的场景 | phprt 处理 |
| --- | --- | --- |
| Windows / macOS 补丁 | Windows conf、Darwin export/header 补丁 | 不移植到 Linux shared 路径，记录在分析表 |
| 静态符号/静态链接补丁（如 `decimal` 入口符号） | 编入 PHP 本体的静态构建 | 扩展声明 static 折叠时按 shared/static 实测需要移植最小补丁；不能因为只做 shared 而跳过 |
| PHP 8.6 API 兼容补丁（如 `raphf` 的 `ZEND_RESULT_CODE` / `zval_dtor`） | 影响指定 PHP 版本的源码编译 | 只对实际失败的系列应用，不全局替换 |
| 源码布局/头文件发布补丁（`dio`、`maxminddb`、`xhprof`） | 上游源码结构在 standalone 构建下找不到头文件 | 阶段 1 验证后用最小幂等 `prepare` 实现 |

- 每个组件跑 `phprt audit`，把上游选项处置为 `configure` / `features` / `ignored`；
  常用开关不能一律记成 `ignored`，需要新库时按 feature 的 `needs` 延迟引入。
- `modes` 以阶段 1 的上游能力结论为准：上游支持 static 折叠时不得只写 `shared`；
  `dba` 是内置扩展，按内置组件模式声明可构建模式，不写 `BUILTIN_DISABLE` 之外的
  臆造禁用参数。

### 3.3 Bundle 与默认行为

- 每个新外部扩展：在实测通过的 PHP 系列对应的 `bundles/product/php/php@<系列>.toml`
  顶层写扩展默认线，依赖库写 `[deps]`；`php-zts-embed@8.6.toml` 按需同步。
- 经 8.6 实测通过的外部扩展加入 `php-full-ext@8.6.toml` 顶层线、`[deps]` 和
  `[default_components]`（与 `zstd` / `brotli` / 内置 XML 四件套的处理一致）。
- `php@<系列>.toml` 默认组件签名不因本批改变；新增 `dba` 内置 recipe 不自动加入任何
  `[default_components]`，用 `--component` / `add dba` 选择。
- 依赖改名要同步所有平台与产品 bundle（`greatsql`、`libtiff`、`libzip`、`nginx`、
  `frankenphp`、platform bundle 等），并更新历史记录中除外的现有测试和文档引用。

## 4. 四阶段批量执行流程

与 [PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md) §3 相同，以下只列本批差异：

1. **阶段 1：批量下载源码与源码分析**
   - 每个批次开始前，把本批全部扩展源码下载到 `/home/z/testphp/downloads/<name>/`，
     校验完整包和 sha256；新增 dep 源码同样先缓存。
   - 在 `tests/ci/history/<时间>-<主题>/analysis.md`（或 `note.md` 的分析段）记录：
     扩展名、来源、候选版本、sha256、许可证、`config.m4` 选项、外部依赖、
     static/shared 上游支持结论、static-php-cli 对应补丁是否必要、依赖候选版本线
     比较及默认线选择依据、PHP 7.4～8.6 的候选系列和初测结论。
   - 参考 static-php-cli 的 YAML 和 `src/Package/Extension/*.php` 时，只复制到分析表作为
     依据，不在 recipe 里引用本地 clone 路径。
2. **阶段 2：批量写 package / bundle**
   - 一次写齐本批新增 dep、ext 组件和 rename 变更，再统一跑
     `python3 scripts/check-bundles.py`、`python3 scripts/check-docs.py check`、
     `cargo fmt --check`、`cargo test` 的相关回归。
   - 更新 `tests/static_plan.rs` 的 8 系列 × 本批组件 plan 回归，以及受外部组件数量影响的
     `tests/php_74_package.rs` / `tests/php_85_package.rs` / `tests/php_86_package.rs` /
     `src/package.rs` 等断言；依赖改名同步更新对应 dep / 产品测试。
3. **阶段 3：单 PHP 版本集成测试**
   - 先用 PHP 8.5 干净临时根，一次 install 编入本批全部组件；源码用离线缓存，
     `OFFLINE=1`、`--no-refresh`。
   - 构建后验证 `php -n -m` / `php -m`，shared 的 `.so` 与 `etc/conf.d/*.ini`，声明
     static 的组件验证实际折叠进 PHP 本体（`php -n -m` 可见），并做每个扩展的最小
     功能烟测（至少覆盖：`uuid_create`、`class_exists(...)`/扩展核心类、`decimal`
     数值运算、`xlswriter` 写文件、`simdjson` 解析、`yac`/`maxminddb`/`snappy` 基本
     API；其余扩展按实际 API 补充）。两种模式都声明时两种模式都要验证；依赖默认线
     及关键跨系列/备选线也要核对实际产物。
   - 记录失败是 recipe、依赖还是上游 PHP API 问题；不伪造 8.6 兼容。
   - 单版本通过后再进入多版本矩阵，不能用单版本结果代替完整矩阵。
4. **阶段 4：统一多版本测试**
   - 每个批次新增 `tests/ci/history/<时间>-<主题>/test.sh`，调用
     `tests/ci/php-ext-matrix.sh` 并只列本批组件；自动从内置 recipe 或外部 `[compat]`
     推导系列，先跑全系列 plan 扫描，再按系列构建。
   - 多版本矩阵必须覆盖全部 8 个已支持 PHP 系列：`7.4`、`8.0`、`8.1`、`8.2`、`8.3`、
     `8.4`、`8.5`、`8.6`；任何系列都不得跳过，未通过或未实测的系列不写入 `compat`。
   - 默认 shared 矩阵外，用 `STATIC=1` 再跑一遍非变体 `php@<系列>` bundle 的静态路径
     （内置组件 fold、依赖库用 static 变体）；声明 static/shared 的组件按声明分别用
     `MODE=shared` / `MODE=static` 或对应矩阵配置验证，不能只测 shared；不要求测
     `php-full-ext@8.6`。
   - 所有声明支持的系列必须有真实编译和烟测记录；未测系列不写入 `compat`。
   - 依赖改名批次还要额外验证受影响产品/依赖的 plan、构建或现有测试。

## 5. 每批验收清单

- `phprt plan`：新增组件 × 8 个 PHP 系列的 plan 通过，无“自动使用唯一可用线”意外选线。
- `phprt audit`：新增/修改组件的上游选项全部有 `configure` / `features` / `ignored` 处置。
- 单版本集成：PHP 8.5 一次构建通过，`-n -m` / shared ini / 声明模式的 static fold /
  功能烟测通过；依赖默认线与关键跨系列线已验证。
- 多版本矩阵：`tests/ci/php-ext-matrix.sh` 覆盖 PHP 7.4～8.6 全部 8 个系列并通过，记录在
  `tests/ci/history/<时间>-<主题>/`。
- `python3 scripts/check-bundles.py`、`python3 scripts/check-docs.py check`、
  `cargo fmt --all -- --check`、`git diff --check` 通过。
- 合入前按 `AGENTS.md` 跑 `cargo test --workspace`；改了通用 Rust/solver/feature 语义时再跑
  `cargo clippy --workspace --all-targets -- -D warnings`、`cargo build --workspace --release`
  和 `cargo test --workspace -- --include-ignored`。

## 6. 落点与文档同步

- 新增/改名依赖：`packages/dep/lib<名称>/`（`package.toml`、`source.toml`、`<名称>.star`）。
- 新增外部组件：`packages/components/php/<扩展名>/`；新增内置组件：`packages/product/php-<系列>/ext/<扩展名>.star`
  和对应 `package.toml` 的 `[components.<扩展名>]`。
- Bundle：`bundles/product/php/php@7.4.toml`～`php@8.6.toml`、
  `bundles/product/php/php-full-ext@8.6.toml`、`bundles/product/php/php-zts-embed@8.6.toml`，
  以及受 dep 改名影响的 `bundles/product/greatsql/`、`bundles/platform/` 等。
- 文档落地后同步：
  - `docs/manual/PHP.md`：扩展矩阵、依赖线、示例命令和 full-ext 组件数量；
  - `docs/design/PHP-8.6-EXTENSIONS.md`：8.6 兼容矩阵和本批实测记录；
  - `docs/design/FEATURES.md`、`docs/design/PACKAGE-MIGRATION.md`、`docs/design/PRODUCT.md`
    如受组件/feature/依赖命名影响；
  - `docs/plan/PHP-EXTENSIONS.md` §8 追加接入经验和踩坑记录；
  - 本页在全部落地后移到 `docs/history/completed/`，未落地部分只保留剩余批次；
  - `docs/README.md` 索引同步（本页当前已登记在“未实现方案”）。
- 验证记录：`tests/ci/history/<时间>-<批量主题>/{note.md,test.sh,analysis.md}`；
  依赖改名、上游补丁、失败系列的原因都写入 `note.md`。

## 7. 主要风险与处理

| 项 | 风险 | 处理 |
| --- | --- | --- |
| static-php-cli 版本范围不同 | 它支持 8.1～8.6，phprt 要覆盖 7.4～8.6，且它主要为静态构建 | 阶段 1 检查 `config.m4` / 源码的 PHP 版本保护；每个系列实编，失败系列从 `compat` 移除 |
| 依赖槽与扩展名同名 | `lz4` / `xz` 与现有 dep 同名会触发 Package id / catalog / bundle 冲突，改名波及多个产品 | 按 `libzstd` / `libbrotli` 先例先改 dep 名并全仓同步引用，再接入扩展 |
| 上游源码布局差异 | `dio`、`maxminddb`、`xhprof` 等在 standalone 构建下找不到头文件 | 用幂等 `prepare` 修复，写进分析表和 history note；能用 configure 解决的不写 prepare |
| 新依赖构建系统 | `libuuid`（fork / util-linux 选择）、`libmpdec`、`libuv`、`fastlz`、`libmaxminddb`、`snappy` 可能要求 CMake/特殊共享构建 | 阶段 1 先确认库的 shared/static 构建能力；recipe 固定工具链和安装布局，未验证不并入 |
| PHP 源码 API 变化 | `raphf`、`mysqlnd_*`、`xlswriter`、`simdjson` 等跨 7.4～8.6 可能有 Zend API 差异 | 逐系列实编；只对实际失败系列应用最小补丁，不把 static-php-cli 的 8.1+ 假设带入 7.4 |
| 长尾重型扩展拖慢批次 | `grpc`、`swow`、`gearman`、`wikidiff2` 等依赖链长，不适合和轻量扩展混批 | 列入 C4 按需处理；C2～C3 先完成并验收，不进入当前批量矩阵 |
| 默认组件与 full-ext 漂移 | 新外部扩展加入 bundle 后默认签名、计数测试和 full-ext plan 可能不一致 | 每批同步更新 bundle、`tests/static_plan.rs`、`tests/php_*_package.rs`、`src/package.rs` 和文档 |
