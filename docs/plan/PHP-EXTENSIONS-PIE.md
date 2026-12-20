# PIE Supported 扩展批量接入方案

状态：部分实现。B1 内置 XML 四件套与 B2 zstd / brotli 已于 2026-12-20 落地，
现行支持见 [../manual/PHP.md](../manual/PHP.md) §4.1 与
[../design/PHP-8.6-EXTENSIONS.md](../design/PHP-8.6-EXTENSIONS.md) §3.5；本页后续只保留
B3 起的未实现批次。

本文按 PIE 文档 `Supported Extensions` 列表筛选值得接入的扩展，并把接入流程改成
“先批量下载/分析源码 -> 批量写 package/bundle -> 单版本集成测试 -> 统一多版本测试”，
用批量构建和共享缓存减少开发时间。现有单扩展流程和已收经验见
[PHP-EXTENSIONS.md](PHP-EXTENSIONS.md)，落地时新约束继续回写到该文档 §8。

当前全部缺口的总表和补齐批次见 [PHP-EXTENSIONS-GAPS.md](PHP-EXTENSIONS-GAPS.md)。

## 1. 目标与依据

- 以 PIE 页面的 `Supported` 列表为候选池；`Supported` 只表示扩展已支持 PIE 分发，
  不代表它 compatible PHP 8.6，也不代表可以直接写进 `compat`。
- 优先选择：无外部依赖、复用已有依赖、依赖小且能离线构建、维护活跃、实际使用面广的扩展。
- 不重复接入已有的 PHP 内置组件或已有外部扩展；不接 Windows 专用、专有 SDK、许可证受限
  或明显小众的扩展。
- 每个新包的源码 URL、sha256、支持系列和构建参数都以实际源码分析及实测结果为准；
  未实测的 PHP 系列不声明支持。
- 一个批次共用一次 PHP 构建、一次下载缓存和一组测试脚本，避免逐扩展重复编译。
- 内置扩展仍保持现有产品行为：新增 recipe 默认不写入 `[default_components]`，
  除非单独确认要改变默认产品签名。

## 2. 接入范围

### 2.1 批次划分

| 批次 | 扩展 | 来源/依赖 | 形态与默认动作 | 优先级 |
| --- | --- | --- | --- | --- |
| B3 无外部依赖 | `inotify`、`xattr`、`apfd`、`CSV`、`lzf`、`timezonedb` | PIE 各自包；优先按源码确认无外部依赖 | 外部组件（按上游能力声明 static/shared） | P1 |
| B4 小型新依赖 | `uuid` | PIE `pecl/uuid`；新增 `libuuid` dep（可从 util-linux 单独构建） | dep + 外部组件（按上游能力声明 static/shared） | P1 |
| B5 按需中型扩展 | `ev`、`event`、`decimal`、`xlswriter`、`simdjson`、`dba`、`translit`、`jsonpath`、`memprof`、`enchant` | 需要新增库或特殊设计，见 §5 | 先做源码确认和需求确认，再单独排批次 | P2 |
| B6 长期重型 | `gRPC`（`bsn4/grpc`） | PIE 列表是 Rust drop-in 替代实现；构建链和 ABI 需单独评估 | 不进入前几批 | P3 |

B3、B4 可作为下一批；B5 按实际需求选做。

参考 static-php-cli v3 调研后的合并批次方案见
[PHP-EXTENSIONS-STATIC-PHP-CLI.md](PHP-EXTENSIONS-STATIC-PHP-CLI.md)：
其中 C1 已于 2026-12-20 落地（覆盖本页 B3 / B5 的 `inotify`、`ev` 等），
C2～C3 继续覆盖本页 B3 / B4 / B5 中 static-php-cli 已有实现或参考的候选，
并补充 static-php-cli 中复用现有依赖的扩展；与本页重叠的候选以该方案为准。
本页仍保留 static-php-cli 没有的 PIE 候选（`xattr`、`apfd`、`CSV`、`lzf`、`timezonedb`、
`translit`、`jsonpath`、`memprof`、`enchant` 等）和 B6 的 `bsn4/grpc` 备选评估。

### 2.2 已覆盖、不需要重复接入

- PHP 内置默认或已有实现：`bcmath`、`calendar`、`ctype`、`exif`、`fileinfo`、`filter`、
  `hash`、`iconv`、`json`、`pcre`、`pdo`、`posix`、`session` 等；PIE 里的 `php/*`
  只是内置扩展的独立分发包，phprt 直接构建 PHP 本体，不需要再按 PIE 包加一遍。
- 已接入的内置组件：`openssl`、`curl`、`gd`、`intl`、`mbstring`、`mysqli`、
  `pdo_mysql`、`pdo_pgsql`、`pdo_sqlite`、`pgsql`、`sqlite3`、`zip`、`zlib`、
  `sodium`、`gettext`、`ffi`、`opcache`、`readline`、`gmp`、`tidy`、`bz2`、`ldap`、
  `ftp`、`soap`、`snmp`、`xsl`、`dom`、`simplexml`、`xml`、`xmlreader`、`xmlwriter` 等。
- 已有 catalog 的外部扩展：`amqp`、`apcu`、`ast`、`ds`、`igbinary`、`imagick`、
  `mailparse`、`memcached`、`mongodb`、`msgpack`、`opentelemetry`、`parallel`、`pcov`、
  `protobuf`、`rdkafka`、`redis`、`ssh2`、`swoole`、`xdebug`、`yaml`、`zstd`、`brotli`，
  以及 static-php-cli 参考 C1 已落地的 `inotify`、`deepclone`、`dio`、`ev`、`excimer`、`spx`、`xhprof`。
  其中一部分在 PHP 8.6 被上游 API 变化挡住，属于等待上游新版本，不是新选型。

### 2.3 明确不做

- 专有依赖：`oci8`（Oracle Instant Client）、`pdo_sqlsrv` / `sqlsrv`（Microsoft ODBC Driver）。
- 官方已放弃/移出核心并推荐替代方式：`imap`（PHP 8.4 移出核心，官方推荐 FFI 等替代；
  7.4～8.3 也不补旧 recipe）、`mcrypt` 等；同类的 `xmlrpc`、`pspell` 先确认官方维护
  状态，确认放弃则不开发。
- 许可证或平台受限：`rar`、`win32service`、`sync` 等。
- 场景过窄：`gpio`、`i2c`、`spi`、`uart`、`geospatial`、`selinux`、`rpminfo`、`xpass`、
  `varnish`。
- 遗留扩展：`mcrypt`；PIE `Work in progress` / `Not started` 里的 `memcache`、`base58`、
  `crypto`、`dbase`、`hdr_histogram`、`hrtime` 等，等上游支持稳定后再评估。

## 3. 四阶段批量开发流程

### 阶段 1：批量下载源码与源码分析

目标：在动 recipe 之前一次性把所有候选扩展的源码、依赖和版本边界摸清。

1. 建立本批分析表，放在本轮 `tests/ci/history/<时间>-<主题>/analysis.md`（或 `note.md` 的
   分析段），每项至少记录：扩展名、PIE 包名、候选版本/tag、上游源码 URL、sha256、
   许可证、源码布局、`config.m4` 选项、外部依赖、PHP 版本保护、候选支持系列、初测结果。
   另外必须记录：**static / shared 两种模式的可行性**（上游是否支持 static fold、需要
   哪些补丁；不支持时写原因）以及**依赖候选版本线比较**（候选版本、适用 PHP 系列、
   ABI/工具链/pkg-config 依据、默认线选择理由、是否需要跨系列分线）。
2. 批量下载本批全部源码包到 `/home/z/testphp/downloads/<name>/`：
   - 按仓库下载偏好优先直连并并发，失败再走代理；不要一个扩展一个扩展地停下来写 recipe。
   - 下载完成后校验 tar 完整性和 sha256；sha256 写入 `source.toml` 前必须来自完整包。
   - 源码地址写上游稳定的 PECL / GitHub release/tag 地址，不直接依赖 Packagist zipball。
   - B1 内置扩展直接使用已有 PHP 源码包，不新增下载。
3. 同一批内并行阅读源码并产出处置表：
   - 提取 `PHP_ARG_ENABLE` / `PHP_ARG_WITH` / `AC_ARG_*`，区分 `configure`、`feature`、
     `ignored`；
   - 检查是否自带库、是否走 `pkg-config`、是否可复用已有 dep；
   - 检查源码里的 `#if PHP_VERSION_ID`、Zend API、`zend_string` / `XtOffsetOf` / `zval_dtor`
     等系列边界；
   - 确认是否需要 `autoconf` / C++ / 特殊工具链，是否有生成文件时间戳问题。
4. 产出 go/no-go 和候选系列表：无法编译、上游已停止维护、依赖不可离线构建的扩展在阶段 1
   直接淘汰，不进入后续阶段。

阶段 1 出口：本批每个扩展都有明确的源码、sha256、依赖和候选 series 结论。

### 阶段 2：批量写 package / bundle

目标：一次成批写完同一批的 dep、component、product recipe 和 bundle 配置，再统一过静态检查。

1. 先写本批新增依赖（如果有）：`packages/dep/<dep>/` 的 `package.toml`、`source.toml`、
   recipe。复用的依赖不重复创建。
2. 写外部组件：`packages/components/php/<ext>/`，包含 `package.toml`、`source.toml`、
   recipe：
   - `[compat."<line>"]` 的 `series` 只写经分析确认的系列；初测前可先不写入未定系列；
   - recipe 用 `tools = [tool("autoconf", min = "2.68")]`、按阶段 1 结论声明 `modes`
     （上游支持 static fold 时必须同时开发并验证 `static` / `shared`，不能默认只写
     `shared`；只支持一种模式时在分析表记录原因）、`ini = "20-<名>.ini"`，按源码处置
     `configure`、`features`、`ignored`；
   - 需要外部库时写 `needs` / `dep_configure`，路径用 `{dep:<名>}`；
   - `package.toml` 的 `recipe` / `compat` 与目录名保持一致。
3. 写内置组件（B1）：`packages/product/php-<7.4..8.6>/ext/<名>.star`，并在各
   `packages/product/php-<系列>/package.toml` 写 `[components.<名>.deps."<系列>"]`
   （如需要 libxml2 线）。已经存在于 `BUILTIN_DISABLE` 的关闭参数保持不变，recipe 只提供
   选中时的启用参数。
4. 批量更新 bundle：
   - 外部扩展在对应 `bundles/product/php/php@<系列>.toml` 顶层写扩展默认线（只写已确认
     支持的系列），依赖库写 `[deps]`；
   - 扩展默认参与 `php-full-ext@8.6.toml` 时同步顶层线、`[deps]` 和
     `[default_components]`；ZTS 入口 `php-zts-embed@8.6.toml` 按需同步；
   - 内置扩展不写入 `[default_components]`（除非另行确认），仅保留可选组件形态。
5. 同步测试骨架：
   - `tests/static_plan.rs` 增加本批扩展 × 8 个系列的 plan 回归；
   - 需要新 dep 或 recipe 计数变化时更新对应单测；
   - `cargo fmt --check`、`python3 scripts/check-bundles.py`、`python3 scripts/check-docs.py check`、
     `cargo test` 中与 package/bundle 相关的部分先过一遍。

阶段 2 出口：本批全部 recipe/bundle 写完，`plan` 能解析且无约束错误，尚未进入逐扩展编译。

### 阶段 3：单一 PHP 版本集成测试

目标：先用一个 PHP 版本把整批扩展一起编起来，尽早发现批量问题，避免每个扩展单独开根。

- 首选 PHP 8.6（当前主线目标）；如果某个扩展上游明确不支持 8.6，则该扩展不写 8.6 兼容，
  并记录原因；不为它伪造 8.6 支持。
- 每个批次使用一个干净的临时根和一个共享 build/opt 目录，本批所有组件在同一次 PHP 构建里
  安装；源码用阶段 1 的缓存并优先 `--offline`。
- 测试内容：
  1. `plan`：检查选中版本线、依赖闭包、configure 选项、feature 默认值；
  2. 构建后 `audit`：本批扩展上游选项全部有 `configure` / `feature` / `ignored` 处置；
  3. `install`：本批扩展全部编译通过并写入 state；
  4. 模块与功能：`php -n -m` 看到模块；shared 检查 `.so` 与 `etc/conf.d/*.ini`，声明
     static 的验证折叠进 PHP 本体；每个扩展做一次最小功能调用（例如
     `simplexml_load_string`、`XMLReader`/`XMLWriter`、`zstd_compress` / `zstd_uncompress`、
     `brotli_compress` / `brotli_uncompress`、`inotify_init`、`xattr_set` / `xattr_get`、
     `uuid_create` 等实际 API）；
  5. 内置扩展和外部扩展都按 recipe 声明的模式验证（static/shared 两种都声明时两种都测；
     只支持一种时必须有分析依据）；
  6. 失败时区分 recipe 问题、依赖问题和上游 PHP API 不兼容；后两者只收敛 series，不写绕过。

阶段 3 出口：本批在目标版本上全部通过，或者明确记录哪些扩展不支持该版本并收敛 compat。

### 阶段 4：统一多版本测试

目标：用一个统一脚本覆盖 PHP 7.4～8.6 的版本矩阵，而不是为每个扩展复制一份测试。

1. 统一矩阵脚本复用 `tests/ci/php-ext-matrix.sh`，每个批次在
   `tests/ci/history/<时间>-<主题>/test.sh` 里只保留本批组件清单并调用它：
   ```bash
   tests/ci/php-ext-matrix.sh simplexml xml xmlreader xmlwriter zstd brotli
   ```
   脚本自动从内置 recipe（`packages/product/php-<系列>/ext/<组件>.star`）或外部
   `package.toml` 的 `[compat.*]` 推导每个系列支持的组件，分成两层执行：
   - **快速的 plan 全扫**：对 7.4～8.6 全部 8 个系列 × 本批每个组件执行 `plan`，校验
     版本线、依赖、configure 参数和无约束错误；`PLAN_ONLY=1` 可只跑这一层；
   - **实际编译矩阵**：按组件的 `[compat]` 系列逐个 PHP 系列构建；每个系列只建一次 PHP
     根，把该系列兼容的本批组件一起装入；检查 `-m` / shared ini / 内置最小功能烟测
     （`SMOKE_PHP=/path/to/extra.php` 可追加扩展专属检查）。
2. 执行策略：
   - 先跑 8.6（阶段 3 已通过），再跑边界系列 7.4 和 8.5；然后按脚本跑完已声明系列；
   - `--series "7.4 8.6"` / `SERIES="7.4 8.6"` 可筛选系列，`--matrix "7.4:ast;8.6:ast"`
     可显式指定系列和组件；`--plan-only` / `PLAN_ONLY=1` 只过快速 plan 层；
   - 如发现某系列因上游 PHP API 失败，把该系列从 `compat` 移除并在 note 记录原因，
     等上游支持后再补；
   - 任何写进正式 `compat` / bundle 的系列都必须有实际编译和功能记录；未测系列不声明；
   - 脚本支持按 `--series` 或环境变量筛选系列，便于开发中先跑子集，最终合并前跑完整声明矩阵。
3. 统一检查：
   - 内置和外部扩展都按 recipe 声明的模式覆盖所有已声明系列：shared 检查 `.so` / ini，
     声明 static 的检查实际 static fold；两种模式都声明时两种都要有实测记录；外部
     扩展不能只测 shared 而跳过上游支持的 static；
   - 新增/复用依赖的选定默认线和关键跨系列/备选线都要在对应系列验证；产物和 rpath
     在干净根中可解析，不依赖宿主同名库，static/shared 两种变体都检查；
   - `cargo test` 相关 plan 回归、`cargo fmt --check`、`check-bundles.py`、`check-docs.py`
     全部通过。

阶段 4 出口：统一脚本通过，验证记录和失败边界写入 history note。

## 4. 批次执行建议

1. **下一批（P1）**：B3 无外部依赖小扩展 + B4 `uuid` / `libuuid`。
   - B1/B2（simplexml/xml/xmlreader/xmlwriter + zstd/brotli）已完成，见
     `tests/ci/history/20261220-1241-pie-batch1/`；
   - 先批量分析确认 `apfd`、`CSV`、`lzf`、`timezonedb` 的实际外部依赖；
   - `uuid` 的 `libuuid` 作为独立 dep 先过 dep 构建，再进单版本测试。
2. **后续按需批次（P2，按需求触发）**：从 B5 选择 1～2 个，不一次全做。
   - `ev` 与 `event` 二选一优先，避免重复事件循环栈；
   - `dba` 先定 handler（如 gdbm/lmdb）再写 recipe feature；
   - `gRPC` 只做单独评估方案，不进入批量脚本。

## 5. 各批次的主要风险

| 项 | 风险 | 处理 |
| --- | --- | --- |
| PIE `Supported` ≠ PHP 8.6 兼容 | 上游声明的 PHP 范围与实际 Zend API 不一致 | 阶段 1 读源码 + 阶段 3 编译确认；失败系列不写 compat |
| 外部扩展模式声明 | 上游明明支持 static 却只写 shared，或写错 ini / 误用 `zend_extension` | 阶段 1 核对上游 static/shared 能力，支持 static 时必须声明并验证两种模式；普通扩展 `ini = "20-<名>.ini"`，检查 `-m` 和 `.so`；只声明一种时写清原因 |
| 依赖版本线 | 只默认一条线，忽略更合适的版本或跨系列不兼容 | 阶段 1 列候选线比较并按 PHP 系列/工具链/ABI 选择默认线和备选/分线；复用既有 dep 先看 `LINES`；新库按 §ADD-RECIPE 原则分线，未测不共用 |
| 构建时间 | 逐扩展开根会重复编译 PHP 和依赖 | 每批一次下载、每个测试系列一次 PHP 构建、共享 `--opt-dir` / `--build-dir` 缓存 |
| 多版本测试膨胀 | 每个扩展单独写脚本 | 统一 `tests/ci/history/<时间>-<主题>/test.sh` 按批次和系列循环，记录通过矩阵 |
| 扩展与依赖槽同名 | 组件名和已用依赖槽同名会冲突（B2 的 zstd/brotli 已通过改名 `libzstd`/`libbrotli` 解决，同 `libprotobuf` 先例） | 候选扩展先查现有 dep 槽名；同名依赖统一用 `lib<名>` 命名 |
| 新依赖的工具链 | 新 dep 可能要求 CMake 或 C++ 标准 | 先复用 `packages/dep` 现有构建模式，必要时在 recipe 里固定工具链选项 |

## 6. 落地时需要同步的文档和记录

方案完成后：

- 每个批次的验证脚本和记录放到 `tests/ci/history/<时间>-<主题>/`，至少包含 `note.md`
  （做了什么、通过/失败矩阵、未测系列原因）和 `test.sh`；阶段 1 的源码分析表也保存在该目录。
- 现行支持情况写入 [../manual/PHP.md](../manual/PHP.md)：扩展矩阵、依赖线和版本范围；
  PHP 8.6 兼容性更新同步 [../design/PHP-8.6-EXTENSIONS.md](../design/PHP-8.6-EXTENSIONS.md)。
- 新约束、失败边界和踩坑记录追加到 [PHP-EXTENSIONS.md](PHP-EXTENSIONS.md) §8；
  如涉及通用 recipe 规则，再改 [../design/ADD-RECIPE.md](../design/ADD-RECIPE.md) 或
  [../design/CONTRACT.md](../design/CONTRACT.md)。
- 若方案全部落地，按 `docs/README.md` 的状态规则把本文移到
  `docs/history/completed/`，并更新文档索引；本页只保留未完成部分。
