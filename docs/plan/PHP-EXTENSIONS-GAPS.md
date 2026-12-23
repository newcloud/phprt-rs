# PHP 扩展缺口补齐方案（PIE / static-php-cli 对照）

状态：G0 与 `raphf` + `http` 已完成，G1～G5 待推进。

2026-12-20 对照现行 recipe、[PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md) 与
[PHP-EXTENSIONS-STATIC-PHP-CLI.md](PHP-EXTENSIONS-STATIC-PHP-CLI.md)，汇总当前尚未
覆盖的扩展、PHP 系列缺口和补齐顺序。C1（`inotify`、`dio`、`ev`、`excimer`、
`deepclone`、`spx`、`xhprof`）与 G0（声明/默认线收口、`opentelemetry` 8.0 复核、
29 个外部扩展 static/shared 双模式、依赖默认线复核）已落地；`raphf` + `http`
（31 个外部扩展中的新增 2 个）已于 2026-12-23 落地。验证记录见
`tests/ci/history/20261220-1648-ext-g0/` 与
`tests/ci/history/20261223-1509-ext-http-raphf/`；现行支持见
[../manual/PHP.md](../manual/PHP.md) §4.1 与
[../design/PHP-8.6-EXTENSIONS.md](../design/PHP-8.6-EXTENSIONS.md) §3.6 / §3.9。

## 1. 现状与口径

- PHP 支持范围：`7.4`、`8.0`、`8.1`、`8.2`、`8.3`、`8.4`、`8.5`、`8.6`。
- 内置扩展：8 个系列都有同一套 38 个可选内置 recipe；另有已默认编入的核心/基础
  扩展，以及若干可选但还没有 recipe 的内置扩展（见 §2.1）。
- 外部扩展：`packages/components/php/` 当前 31 个；其中 11 个覆盖 7.4～8.6，
  其余受上游 PHP 版本边界或 8.6 Zend API 变化限制（见 §2.3）。
- 验证目标是默认 Tag 的 `php@7.4`～`php@8.6` bundle（shared 与 `--static` 两条路径），
  不要求为 `php-full-ext@8.6` 单独跑构建测试；外部扩展经 8.6 实测通过后仍按既有
  规则同步 `php-full-ext@8.6` 默认集合，但 batch 测试以非变体 bundle 为准。
- 批内测试沿用现有流程：源码分析 → recipe/bundle → PHP 8.5 单版本集成 → 7.4～8.6
  统一矩阵；matrix 同时跑默认 shared 与 `STATIC=1` 的非变体 bundle 静态路径。
- **构建模式不是默认只做 shared**：每个扩展（包括存量和新增外部扩展）在阶段 1 都要
  核对上游 `config.m4` / phpize / `PHP_NEW_EXTENSION` / static fold 能力；上游支持
  static 且 phprt 具备折叠路径时，recipe 必须同时声明并验证 `static` 与 `shared`，
  不能因为历史习惯或省事只写 `shared`。只有上游或现有构建链确实不支持 static 时才
  只声明可用模式，并在分析表和 history 里写明原因。
- **依赖不能只选一条线了事**：新增或复用依赖时，阶段 1 列出候选版本线及其适用
  PHP 系列、C++ 标准、ABI/API、pkg-config 最小版本；选择更合适的默认线，跨系列
  不一致时按 `[compat]` / bundle `[deps]` 分线或保留可验证的备选线。分析表必须写
  选择依据；测试覆盖默认线和关键备选/跨系列线，不把“碰巧可用的一条线”当成唯一答案。
- **官方放弃的扩展不开发**：上游已移出核心、停止维护或官方明确推荐其他替代方式的
  扩展直接列入不做，不补旧 PHP 系列的 recipe，也不按 PIE/static-php-cli 的候选
  重新引入。典型例子是 `imap`：PHP 8.4 已移出核心，官方推荐改用 FFI 等方式，因此
  7.4～8.3 也不补内置 recipe；遇到同类扩展先查官方状态和替代建议再决定，不能只看
  某个参考清单里还有名字。

## 2. 缺口清单

### 2.1 内置扩展

当前有 `package.toml` 组件登记但没有 `ext/*.star` recipe、因而不能单独选择的扩展：

| PHP 系列 | 扩展 | 说明 / 备注 |
| --- | --- | --- |
| 7.4～8.6 | `dba` | 计划在 C3 接入；需要确认默认 handler 及是否引入 handler 依赖 |
| 7.4～8.6 | `enchant` | PIE B5 候选；需要新增 `libenchant` 依赖并确认多后端差异 |
| 7.4～8.6 | `odbc`、`pdo_odbc` | 需要 unixODBC；未排期，先确认产品需求 |
| 7.4～8.6 | `pdo_dblib`、`pdo_firebird` | 分别需要 FreeTDS / Firebird 客户端库；未排期 |
| 7.4～8.3 | `pspell`、`oci8`、`pdo_oci` | PHP 8.4 起移出核心；`oci8`/`pdo_oci` 计划不做；`pspell` 先确认官方维护状态与替代建议 |
| 7.4 | `xmlrpc` | PHP 8.0 起移出核心；PECL 包可单独评估 |

已默认编入、当前没有独立可选 recipe 的内置扩展不算运行缺口，不单独补组件：
`bcmath`、`calendar`、`exif`、`filter`、`phar`、`fileinfo`、`ctype`、`date`、`hash`、
`iconv`、`json`、`pcre`、`pdo`、`mysqlnd`、`posix`、`reflection`、`session`、`spl`、
`standard`、`tokenizer`、`random`（8.2+）、`lexbor` / `uri`（8.5+）。`com_dotnet`
（Windows 专用）、`dl_test` / `zend_test`（测试扩展）不纳入。

另有 `password-argon2`：`ext/standard/config.m4` 的 `--with-password-argon2` 当前
没有暴露成 PHP feature（也没有 `libargon2` dep）；`mbregex` 已包含在 `mbstring`
recipe，不算缺口。

### 2.2 尚未接入的外部扩展

**static-php-cli 方案剩余批次**（细节见同目录
[PHP-EXTENSIONS-STATIC-PHP-CLI.md](PHP-EXTENSIONS-STATIC-PHP-CLI.md)）：

| 批次 | 扩展 | 依赖 / 备注 |
| --- | --- | --- |
| C2 复用现有依赖 | `lz4`、`xz`、`fastchart`、`mysqlnd_ed25519`、`mysqlnd_parsec`（`raphf` + `http` 已完成） | `lz4` / `xz` 要把既有 dep 改名为 `liblz4` / `libxz`；`fastchart` 复用 freetype 及可选图像库；`mysqlnd_*` 复用 mysqlnd / libsodium / openssl；`raphf` + `http` 见 [../history/completed/http-raphf接入.md](../history/completed/http-raphf接入.md) |
| C3 新增小型依赖 | `uuid`、`decimal`、`xlswriter`、`simdjson`、`maxminddb`、`snappy`、`uv`、`yac`、`dba` | `dba` 为内置扩展（与 §2.1 同一项）；`uuid` -> `libuuid`、`decimal` -> `libmpdec`、`maxminddb` -> `libmaxminddb`、`snappy` -> `snappy`、`uv` -> `libuv`、`yac` -> `fastlz` |
| C4 按需重型 | `event`、`gearman`、`wikidiff2`、`luasandbox`、`swow`、`clickhouse`、`fastjson`、`phpser`、`trader`、`memcache`、`pqcrypto`、`grpc` | 依赖链长或需 C++ / Rust；`grpc` 参考官方 `grpc/grpc-php-ext` + gRPC C++ 库 |

**PIE 方案里 static-php-cli 没有的候选**（细节见
[PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md)）：

| 批次 | 扩展 | 备注 |
| --- | --- | --- |
| B3 剩余无外部依赖 | `xattr`、`apfd`、`CSV`、`lzf`、`timezonedb` | `inotify` 已在 C1 完成；先做源码分析确认依赖 |
| B4 | `uuid` | 与 C3 重叠 |
| B5 剩余 | `event`、`decimal`、`xlswriter`、`simdjson`、`dba`、`translit`、`jsonpath`、`memprof`、`enchant` | `event` / `decimal` / `xlswriter` / `simdjson` / `dba` 与 C3/C4 重叠；`enchant` 同时是内置扩展缺口 |
| B6 | `gRPC`（`bsn4/grpc` Rust 实现） | 与 C4 的 PECL `grpc` 二选一评估，不进入批量脚本 |

静态 `zip` 已由内置 `zip` 组件覆盖；`mailparse` 已接入。`imap` 全系列明确不做：
官方已放弃并将其移出核心，推荐使用 FFI 等替代方式；7.4～8.3 的旧内置组件登记也
不补 recipe。

### 2.3 外部扩展的 PHP 系列缺口

完整覆盖 7.4～8.6 的外部扩展（11 个）：`amqp`、`ast`、`brotli`、`dio`、`ev`、
`excimer`、`inotify`、`mailparse`、`raphf`、`xhprof`、`zstd`。

| 扩展 | 当前覆盖 | 缺的系列 | 原因 / 后续方向 |
| --- | --- | --- | --- |
| `apcu`、`igbinary`、`imagick`、`memcached`、`msgpack`、`rdkafka`、`yaml`、`pcov` | 7.4～8.5 | 8.6 | 现有版本在 8.6 因 Zend API / `XtOffsetOf` / `zval_dtor` / `INI_STR` 等不兼容；等上游适配 8.6 的稳定版后再补线 |
| `redis` | 7.4～8.5 | 8.6 | 6.3.0 编不过；6.4.0RC1 可编但仍是预发布，等 6.4 稳定版 |
| `xdebug` | 7.4～8.5 | 8.6 | 3.5.3 拒绝 8.6；3.6.0alpha1 可编但仍是预发布，等 3.6 稳定版 |
| `swoole` | 7.4～8.5 | 8.6 | 上游 6.3.0 明确 `require PHP version 8.5 or earlier`，等上游解除上限 |
| `spx` | 7.4～8.5 | 8.6 | 上游明确支持 PHP `<8.6.0`，不声明 8.6，不强行绕过 |
| `ds` | 8.2～8.5 | 7.4～8.1、8.6 | 2.0 要求 PHP >= 8.2；8.6 因 `XtOffsetOf` 失败；7.4～8.1 需另加 1.x 旧线评估 |
| `protobuf` | 8.2～8.5 | 7.4～8.1、8.6 | 5.36 要求 PHP >= 8.2；8.6 失败；7.4～8.1 需另加旧线评估 |
| `mongodb` | 8.2～8.6 | 7.4～8.1 | 2.6 要求 PHP >= 8.2；旧线未接入 |
| `deepclone` | 8.2～8.6 | 7.4～8.1 | 上游最低 PHP 8.2，属明确边界 |
| `ssh2` | 8.0～8.6 | 7.4 | 1.5 / 1.6 的 package.xml 最低 PHP 8.0；如需 7.4 需评估旧线 |
| `opentelemetry` | 8.0～8.6（compat） | 7.4 | 1.5.0 的 `package.xml` 最低写 8.1.0，但源码无 8.1 门禁；G0 实测 PHP 8.0 编译、加载、`--ri` 通过，保留 8.0 compat 与 bundle 顶线 |
| `parallel` | 8.0～8.6 | 7.4 | 上游最低 PHP 8.0，且只支持 ZTS；G0 已在 `php@8.6 --thread-safety zts` 验证 shared/static 双模式 |
| `http` | 8.0～8.6 | 7.4 | 4.x `package.xml` 最低 PHP 8.0；7.x 的 3.x 还需 `propro` 组件，未纳入本批 |

### 2.4 声明与 bundle 一致性（G0 已收口）

- `php@7.4` bundle 顶层已补齐 `apcu`、`igbinary`、`msgpack`、`yaml`、`memcached`、
  `imagick`、`redis`、`rdkafka` 8 条默认线；plan 回归遍历 7.4～8.6，要求外部组件
  compat 含该系列时顶层必须有默认线，不兼容组件不能写顶层线。
- `opentelemetry` 8.0 实测通过，保留 compat 8.0～8.6 与 8.0 顶层线；7.4 继续拒绝。
- 31 个外部组件全部声明 `modes = ["static", "shared"]`（实际支持范围仍按 compat），
  非变体 `php@<系列>` bundle 的默认 shared 与 `STATIC=1` 两条路径 7.4～8.6 全部通过；
  `parallel` 单独在 ZTS 上验证两种模式。
- 依赖默认线复核：`libpq` 18 默认 / 19 备选；`openssl` 7.4/8.0=1.1.1、8.1～8.6=3.5
  （4.0 为 8.5/8.6 备选）；`libxml2` 7.4/8.0=2.11、8.1～8.6=2.15；`icu`
  7.4/8.0=73.2、8.1～8.5=77.1、8.6=79.1（78.3 备选）；`libcurl` 7.4/8.0=7.88、
  8.1～8.6=8.23。选择依据与备选线 plan 记录见 G0 `analysis.md` / `note.md`。

## 3. 补齐批次

### G0 声明修正与基线收口（P0，已完成 2026-12-20）

1. 给 `php@7.4` bundle 补齐 §2.4 的 8 条外部扩展默认线，并加 plan 回归确保不再
   依赖单线回退。
2. 复核 `opentelemetry` 8.0；同步修正 compat、bundle 顶线和文档说明。
3. 固化边界：`deepclone` <8.2、`parallel` <8.0、`spx` 8.6、`swoole` 8.6 等不写入
   不支持系列；`full-ext` 只同步默认集合，不作为本计划的独立测试目标。
4. 核对 `php@7.4`～`php@8.6` 的 bundle 顶层线与各组件 compat 是否一致；对 `imap`
   等官方已放弃的候选明确标注不做，不进入后续补线清单。
5. 复核存量 29 个外部组件的 `modes` 与上游 static 能力：上游支持 static 折叠且框架
   支持的外部扩展，登记并补齐 `static` / `shared` 两种模式；只在确实不支持时保留
   `shared` 并写明原因。若 phprt 外部组件 static fold 路径缺失，先作为前置能力补齐。
6. 复核现有依赖默认线：有多个候选线或跨 PHP 系列需求不一致的依赖（如 libpq 18/19、
   OpenSSL 1.1.1/3.5、libxml2 2.11/2.15、ICU 7x/79 等），确认默认线选择依据，避免
   只写一条默认线却缺少候选比较和跨系列验证记录。

### G1 PHP 8.6 外部扩展补线（等上游稳定版）

上游发布支持 PHP 8.6 的稳定版后逐项处理，不引入预发布线：

- 等待新版：`apcu`、`igbinary`、`imagick`、`memcached`、`msgpack`、`rdkafka`、`yaml`、
  `pcov`、`ds`、`protobuf`（后两者同时可考虑 8.6 修复版本）。
- 等待稳定版：`redis` 6.4、`xdebug` 3.6。
- 等待上游解除版本上限：`swoole`。
- `spx` 不列入 8.6 补齐；保持 7.4～8.5 的 compat。

每项流程：源码/包声明核对 → 新增 `source.toml` 线 → `package.toml` compat 只在
7.4～8.6 实测通过的系列声明 → `php@<系列>.toml` 顶层默认线 → 8.6 实测通过后同步
`php-full-ext@8.6` 默认组件 → 文档矩阵和 history 记录。所有新增线都要跑 PHP 8.5
单版本集成和 7.4～8.6 多版本矩阵；不允许为了 8.6 在 recipe 里伪造兼容。

### G2 旧 PHP 系列补线评估（可选，按需）

只在本轮有实际需求时评估旧版本线，先分析再决定是否加入：

- `ssh2`：7.4 是否需要新增 1.4 线；
- `ds`：7.4～8.1 是否需要新增 1.x 线；
- `protobuf`：7.4～8.1 是否需要新增 3.x/4.x 线；
- `mongodb`：7.4～8.1 是否需要新增旧线；
- `opentelemetry`：7.4 上游最低 8.1，记录为不支持，不强行加线。

每条旧线必须有上游源码和实测记录；如果不能通过 7.4～8.1 的真实构建，就不写入
compat，不用旧版本线掩盖 PHP API 不兼容。

### G3 内置扩展补齐

按价值分三档，全部遵循内置组件规则（默认不加入 `[default_components]`，选中时
按 static/shared 或上游实际模式构建）：

1. **G3a 优先**：`dba`（7.4～8.6，C3 同一项；先定默认 handler / feature 组合）、
   `enchant`（7.4～8.6，PIE B5；新增 `libenchant` dep，确认后端和 pkg-config）。
2. **G3b 可选数据库扩展**：`odbc` + `pdo_odbc`（unixODBC）、`pdo_dblib`（FreeTDS）、
   `pdo_firebird`（Firebird client）；先做依赖线和 static/shared 构建分析，再决定是否成批。
3. **G3c 旧系列补齐**：`pspell`（7.4～8.3）和 `xmlrpc`（7.4）先核对官方维护状态与
   替代建议，确认仍有维护价值再做；`imap` 全系列不做（官方已放弃并推荐 FFI 等替代），
   `oci8`/`pdo_oci` 不做。
4. **G3d 标准扩展 feature**：评估把 `--with-password-argon2` 暴露为产品 feature
   （需要新增 `libargon2` dep），再决定是否进入默认或只作为可选 feature。

已默认编入的核心扩展不重复做独立组件；`com_dotnet`、`dl_test`、`zend_test` 不做。

### G4 static-php-cli 剩余外部批次

按 [PHP-EXTENSIONS-STATIC-PHP-CLI.md](PHP-EXTENSIONS-STATIC-PHP-CLI.md) 的 C2 →
C3 → C4 顺序执行：

- **C2**：`lz4`、`xz`、`fastchart`、`mysqlnd_ed25519`、`mysqlnd_parsec`；
  先做 `lz4` / `xz` dep 改名与依赖线选择。`raphf` + `http` 已于 2026-12-23 完成，见
  [../history/completed/http-raphf接入.md](../history/completed/http-raphf接入.md)。
- **C3**：`uuid`、`decimal`、`xlswriter`、`simdjson`、`maxminddb`、`snappy`、`uv`、
  `yac`，以及内置 `dba`（G3a 一起完成）；`uv` 只对实测通过的系列写 compat。
- **C4**：只在有实际需求时逐项评估，不进当前批量脚本；`grpc` 单独做路线比较。

### G5 PIE 专有候选

按 [PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md) 的 B3 → B5 → B6 顺序：

- B3 剩余：`xattr`、`apfd`、`CSV`、`lzf`、`timezonedb`（优先低依赖的小扩展）；
- B5 剩余：`translit`、`jsonpath`、`memprof` 及与 G3/G4 重叠的 `dba`、`enchant` 等；
- `event` 与已完成的 `ev` 不重复堆叠，按需求二选一；`gRPC` 的 `bsn4/grpc`
  与 C4 的 PECL `grpc` 先做构建链/ABI 对比，不直接进入矩阵。

## 4. 测试与验收

每个批次都按以下门槛执行：

1. 源码分析表：来源、版本线、sha256、configure 选项、外部依赖、上游 PHP 版本范围
   （既有 PECL/GitHub 包解析 `package.xml` / `composer.json`，不只看 PIE 状态）；
   同时记录上游 static/shared 支持结论（含不支持原因）和依赖候选线比较（默认线、
   跨系列替代线、ABI/工具链依据）。
2. 批量写 recipe/bundle：外部扩展按分析结论声明 `modes`（上游支持 static fold 且
   框架支持时同时声明 `static` / `shared`，不能默认只写 `shared`）；新外部扩展默认线
   写到每个已支持系列 bundle 顶层；新增或复用 dep 同步选定的默认线和所有消费方，
   跨系列需分线时写清各系列约束；内置扩展写 `packages/product/php-<系列>/ext/` 和
   package.toml。
3. PHP 8.5 单版本集成：一次 install 编译本批全部组件；按各组件声明的模式分别验证：
   shared 检查 `.so` / `etc/conf.d/*.ini`，static 检查实际折叠进 PHP 本体（`php -n -m`
   可见）；再做最小功能烟测和依赖默认线检查。
4. 统一多版本矩阵：`tests/ci/php-ext-matrix.sh` 覆盖 `7.4、8.0、8.1、8.2、8.3、8.4、
   8.5、8.6` 全部系列；声明 `static` / `shared` 两种模式的组件两条路径都要验证，
   并额外跑 `STATIC=1` 的非变体 `php@<系列>` bundle 静态路径（内置组件 fold、依赖库
   static 变体）；不跑 `php-full-ext@8.6` 的专项测试。
5. `phprt audit php@8.6` / `php@8.5`：新组件上游选项全部处置为 configure /
   features / ignored，不能留“不知道/漏掉”的选项。
6. 回归：`cargo test` 相关 plan / package 测试、`check-bundles.py`、
   `check-docs.py check`、`cargo fmt --all -- --check`、`git diff --check`；涉及
   Rust/solver 改动时按 `AGENTS.md` 跑全量 `cargo test --workspace`。
7. 文档同步：`docs/manual/PHP.md` 矩阵与计数、`docs/design/PHP-8.6-EXTENSIONS.md`
   接入记录、`docs/plan/PHP-EXTENSIONS.md` §8 经验、以及 PIE / static-php-cli 方案
   剩余批次；验证脚本和 `note.md` 放 `tests/ci/history/<时间>-<主题>/`。
8. 兼容规则：只在实测通过的 PHP 系列写 compat；未通过系列保持“未知组件”拒绝；
   8.6 上游未支持不伪造兼容；批次完成后再更新 full-ext 默认集合（不额外跑
   full-ext 构建测试）。

## 5. 不做与边界

- 不做：`sqlsrv`、`pdo_sqlsrv`、`rar`、`glfw`、`gmssl`、`oci8`、`pdo_oci`、
  `imap`（全系列；官方已放弃，推荐 FFI 等替代方式）、官方已放弃/停止维护且推荐替代
  方案的扩展、Windows 专用扩展、测试扩展。
- 不把已默认编入的核心扩展（`ctype`、`date`、`hash`、`json`、`pcre`、`reflection`、
  `spl`、`standard`、`tokenizer` 等）重复包装成可选组件。
- 不为了补齐 8.6 或旧系列而引入预发布扩展版本、绕过上游 PHP 版本检查或伪造
  compat。
- 不因为参考清单（PIE / static-php-cli）里还列着某个扩展就开发官方已放弃的扩展；
  先确认官方状态和替代方案（如 `imap` -> FFI 等）再决定。
- 不因为历史默认 shared 就不开发上游支持的 static 模式；不只凭现有默认线草率确定
  依赖版本，必须做候选线比较和跨系列验证。
- 不单独测试 `php-full-ext@8.6`；本计划的构建验证以非变体 PHP bundle 为准。

## 6. 每批完成后的回写

- 完成的扩展/系列从本页对应清单移除或标记完成；
- 已落地行为写入 `docs/manual/PHP.md` 和 `docs/design/PHP-8.6-EXTENSIONS.md`，
  经验写入 `docs/plan/PHP-EXTENSIONS.md` §8；
- PIE / static-php-cli 两页只保留对应批次未完成项，并同步本页剩余缺口；
- 如果某个候选经分析确认上游不可行或不做，写清原因并同步相关文档，不留下
  “待确认”的空壳。
