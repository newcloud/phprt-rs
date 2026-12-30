# static-php-cli 剩余扩展接入方案

状态：方案，进行中（按项接入；每完成一项并通过验证后立即更新本文件进度；
全部目标完成后归档）。

本文汇总当前 `phprt` 与 `static-php-cli`（commit `94b63a7`，`config/pkg/ext/`）
对比后尚未接入的 PHP 扩展，以及此前扩展方案里遗留的版本补线和 PIE 候选。
`raphf` 2.0.2 / `http` 4.3.1 已于 2026-12-23 接入；本方案不重复处理已完成项。

当前进行项：C2 余下四项（`xz`、`fastchart`、`mysqlnd_ed25519`、`mysqlnd_parsec`）
已完成 7.4～8.6 / 8.1～8.6 / 8.2～8.6 对应声明系列的合并安装矩阵、fastchart
PNG/JPEG/WebP feature 组合与 8.5 / 8.6 `audit` 检查，均通过。C3 的 `uuid`、
`decimal`、`xlswriter`、`simdjson`、`maxminddb`、`snappy`、`uv`、`yac` 也已完成，
C3 全部完成；C2、C3 均已完成。P1 内置 `dba` 已完成（2026-12-25），内置 `odbc` / `pdo_odbc` 已完成（2026-12-26）。PIE 候选 `xattr` 已完成（2026-12-28），PIE 候选 `lzf`、`timezonedb` 已完成（2026-12-29），PIE 候选 `apfd`、`json_post` 已完成（2026-12-30，联合测试）。下一项：§3.2 剩余非 static-php-cli 内置候选（`pdo_firebird` / `pspell` / `xmlrpc`；`pdo_dblib` 暂不接入）与 §3.3 剩余 PIE 候选按需评估。
`xlswriter` 子计划见 [xlswriter-接入子计划](xlswriter-接入子计划.md)。

## 1. 对比基线与现状

| 类别 | static-php-cli | 当前 phprt |
| --- | --- | --- |
| 内置扩展清单 | `builtin-extensions.yml` 56 项 | 49 个内置 Recipe + 11 个核心组件 |
| 外部扩展 | 62 个 `ext-*.yml` | 49 个 `packages/components/php/*` |
| 已完成外部批 | — | C1 的 7 个扩展；C2 的 `raphf` / `http` / `lz4` / `xz` / `fastchart` / `mysqlnd_ed25519` / `mysqlnd_parsec`；C3 的 `uuid` / `decimal` / `xlswriter` / `simdjson` / `maxminddb` / `snappy` / `uv` / `yac`；`mailparse` 为 phprt 额外外部组件 |

口径说明：

- `static-php-cli` 的 `ext-zip.yml` 对应功能由 phprt 内置 `zip` 组件覆盖，不列为
  外部缺口；php 内置 `zip` 与 static-php-cli 外部 zip 的差异不作为本方案目标。
- 内置条目中的 `mbregex` 已包含在 `mbstring` Recipe；`mysqlnd` 按现行规则不登记为
  独立组件，随 `mysqli` / `pdo_mysql` 隐式构建；`com_dotnet` 为 Windows 专用；
  `password-argon2` 是 `standard` 的 configure feature，不是独立扩展。
- 若按 PHP 源码内置扩展口径，还存在 `enchant`、`pdo_dblib`、`pdo_firebird` 及旧系列
  `pspell` / `oci8` / `pdo_oci` / `xmlrpc`；它们不在 static-php-cli 的 56 项内置
  清单里，作为历史扩展方案遗留项在 §3.2 单独列出。

## 2. 进度与更新规则

本方案是**按项推进的活文档**，一次性开发不完，不允许把整批拖到最后才记录。
每次只做一个扩展（或一个明确的小批，在 §5 写明范围），按以下循环执行：

1. 从 §3 选一个未完成项，先完成只读源码 / 依赖 / configure 分析。
2. 写 recipe / package / bundle / dep；每个外部扩展先确认 static 与 shared 支持，
   再用最小安装方式验证。C4、PIE 候选与“非 static-php-cli 内置候选”需先确认要做，
   不在无需求时自动开工。
3. 跑真实构建、PHP 功能烟测、`audit` 和相关回归；测试记录放到
   `tests/ci/history/<时间>-<主题>/`。
4. **只有实际构建和功能测试通过后**，才把 §3 对应项从 `[ ]` 改成 `[x]`，并在 §5
   进度记录追加一行：日期、扩展、版本线、通过系列与模式、失败/未测项、记录路径、
   日志路径。未通过（`[~]` 阻塞或保持 `[ ]`）不得标记完成。
5. 每完成一项立即同步：
   - 对应项的 `[ ]` / `[~]` / `[x]` 状态；
   - 顶部“当前进行项 / 下一项”；
   - §1 的“当前 phprt”数量与“已完成外部批”汇总；
   - 受影响的现行文档和索引（规则见 §8）；
   - 若某系列失败，从 compat / bundle 默认线撤回并写入进度记录，不留半套声明；
   - 若确定不做（上游放弃、平台限制等），移入 §3.1 的“不做 / 平台限制”清单并写原因。
   尚未完成或只完成部分系列时，只允许在 §5 记录 `[~]` 或保持 `[ ]`，不得提前改成 `[x]`。
6. 下一项继续从当前优先级批次取未阻塞项；某一项阻塞（例如等待上游 8.6 稳定版）
   就标记 `[~]` 并跳过，先做下一项，不等待整批结束。
7. 全部必需项（C2、C3、选定 C4、必需内置）完成并验证通过后，更新文档和
   `docs/README.md`，把本方案移入 `docs/history/completed/`；不做项与未选做项在
   归档时保留结论，不单独删除历史记录。

状态记号（本页统一使用）：

- `[ ]`：待开始 / 待继续
- `[~]`：阻塞或失败，原因见 §5 进度记录
- `[x]`：已接入并通过构建与功能测试，记录见 §5
- `[-]`：确定不做或非扩展缺口

## 3. 待接入清单与当前进度

### 3.1 外部扩展（12 个待接入 / 按需 + 6 个不做）

#### C2 复用现有依赖（5 个，P0）

| 状态 | 扩展 | 接入要点 |
| --- | --- | --- |
| [x] | `lz4` | 0.8.2（`kjdev/php-ext-lz4`）；依赖槽保持 `lz4`，组件不手写 id，内部键/源码段按 `(php, lz4)` 生成 `php-lz4`；7.4～8.6 shared / `--static` 通过，记录见 §5 |
| [x] | `xz` | 1.2.2（`codemasher/php-ext-xz`）；依赖槽保持 `xz`，组件按作用域生成 `php-xz`；`--with-xz` 通过树内 xz 的 pkg-config 链接 liblzma；compat 7.4～8.6；7.4～8.6 shared / `--static`、烟测与 `audit` 通过，记录见 §5；不把 dep 改成 `libxz` |
| [x] | `fastchart` | 1.9.0（`iliaal/fastchart`）；复用 `freetype`；PNG/JPEG/WebP 是默认关闭的组件 feature，分别用 `--with/--without-fastchart-lib*` 控制自动探测；compat 8.1～8.6；8.1～8.6 shared / `--static`、feature 组合、烟测与 `audit` 通过，记录见 §5 |
| [x] | `mysqlnd_ed25519` | 1.0.2（`mariadb-corporation/mysqlnd_ed25519`）；依赖 libsodium / openssl，并通过 `component("mysqli")` 隐式启用 PHP `mysqlnd`（不登记 mysqlnd 组件）；PHP 8.6 auth callback 参数兼容补丁；compat 8.2～8.6；8.2～8.6 shared 与 PHP `--static` 组合（插件仍以 shared `.so` 加载）、烟测与 `audit` 通过，记录见 §5 |
| [x] | `mysqlnd_parsec` | 1.0.2（`mariadb-corporation/mysqlnd_parsec`）；依赖 libsodium / openssl，并通过 `component("mysqli")` 隐式启用 PHP `mysqlnd`；PHP 8.6 auth callback 参数兼容补丁；compat 8.2～8.6；8.2～8.6 shared 与 PHP `--static` 组合（插件仍以 shared `.so` 加载）、烟测与 `audit` 通过，记录见 §5 |

#### C3 小型依赖（8 个，P1）

| 状态 | 扩展 | 接入要点 |
| --- | --- | --- |
| [x] | `uuid` | 1.3.0（PECL `uuid`）；新增 `libuuid` 1.0 依赖（static-php fork 1.0.3 固定提交 5f76e50，CMake 构建 shared/static；不含可选 md5/sha1/time64/v6/v7）；组件 `modes = ["static", "shared"]`，`--with-uuid={dep:libuuid}`；7.4～8.6 shared / `--static` 与 `audit` 通过，记录见 §5 |
| [x] | `decimal` | 2.0.1（`php-decimal/ext-decimal`）；新增 `libmpdec` 4.0 / 4.0.1 依赖；static fold 入口符号补丁为必需；PHP 8.6 兼容 `ZEND_PARSE_PARAMS_THROW` / `INI_INT` 移除；compat 8.2～8.6，shared / `--static` 与 `audit` 通过，记录见 §5 |
| [x] | `xlswriter` | 3.0.0（PECL `xlswriter`）；随包 libxlsx writer/reader、expat、minizip，不依赖外部 zip/expat；复用 `zlib` 1.3 依赖槽，prepare 用 pkg-config 定位树内 zlib 并补 PHP 8.6 `php_idate()` 新签名包装；reader 在 3.0.0 无条件启用（无 `--enable-reader`）；可选 `openssl` feature 默认关闭；7.4～8.6 shared / `--static` 与 `audit` 通过，记录见 §5 |
| [x] | `simdjson` | 4.0.0（PECL `simdjson`）；无外部库，随包 C++17 simdjson；`PHP_REQUIRE_CXX()` 链接 `-lstdc++`；`prepare` 兼容 static fold 的 PHP 版本探测（优先 `PHP_VERSION_ID`）、显式声明 `ZEND_MOD_REQUIRED("spl")` 保证 `SimdJsonException` 父类，PHP 8.6 展开 `EMPTY_SWITCH_DEFAULT_CASE()`；compat 7.4～8.6，shared / `--static` 与 `audit` 通过，记录见 §5 |
| [x] | `maxminddb` | 1.15.0（PECL `maxminddb`）；新增 `libmaxminddb` 1.14 / 1.14.1（CMake shared/static），configure `--with-maxminddb`；`prepare` 展平 PECL 1.15 的 `ext/` 源码布局；`--with-maxminddb-bundled` / `--enable-maxminddb-debug` 记 ignored；compat 7.4～8.6，shared / `--static`、上游 3 PHPT、官方 IPv4/IPv6 `.mmdb` 烟测与 `audit` 通过，记录见 §5 |
| [x] | `snappy` | 0.2.3（`kjdev/php-ext-snappy` GitHub tag，PECL 无包）；新增 `snappy` 1.3 / 1.3.1 C++ dep（CMake shared/static，SONAME `libsnappy.so.1`）；`--enable-snappy --with-snappy-includedir={dep:snappy}` 走外部库分支，组件 `env = {"LIBS": "-lstdc++"}` 供 static 链接；compat 7.4～8.6，shared / `--static`、上游 6 个有效 PHPT 与 `audit` 通过，记录见 §5 |
| [x] | `uv` | 0.3.1（`amphp/ext-uv` GitHub tag，PHP License 3.01）；新增 `libuv` 1.53 / 1.53.0 dep（CMake shared/static），硬依赖内置 `sockets`（`component("sockets")`）；`--with-uv={dep:libuv}` 走显式目录分支，组件 `env = {"LIBS": "-lpthread -ldl -lrt -lm"}` 供 static 链接 libuv.a；无需 prepare 补丁；compat 8.0～8.6，shared / `--static`、烟测、上游 PHPT 与 `audit` 通过，记录见 §5 |
| [x] | `yac` | 3.0.3（PECL `yac`）；3.0 起随包 LZ4，无外部依赖，不新增 fastlz dep 或 igbinary feature；`--enable-yac`，`--enable-debug` / `--with-system-lz4` 记 ignored；`prepare` 在 7 个底层文件补 `php_config.h` 包含供 static fold 读取 `HAVE_SHM_MMAP_ANON` / `HAVE_SSE_CRC32`；compat 7.4～8.6，shared / `--static`、烟测、上游 PHPT 与 `audit` 通过，记录见 §5 |

#### C4 重型 / 按需（12 个，P2）

| 状态 | 扩展 | 说明 |
| --- | --- | --- |
| [ ] | `event` | 与已接入 `ev` 不重复堆叠，按使用需求二选一；新增 `libevent` 时走新依赖流程 |
| [ ] | `gearman` | 需要 `libgearman`；按需评估 |
| [ ] | `wikidiff2` | 需要 `libthai` / `libdatrie`；按需评估 |
| [ ] | `luasandbox` | 需要 `lua51`；按需评估 |
| [ ] | `swow` | 需要 Rust / C++ 工具链与多依赖；按需评估 |
| [ ] | `clickhouse` | 先评估客户端依赖与构建方式 |
| [ ] | `fastjson` | 无外部库候选，按需评估 |
| [ ] | `phpser` | 依赖 `session`，按需评估 |
| [ ] | `trader` | 按需评估 |
| [ ] | `memcache` | 依赖 `zlib` / `session`，按需评估 |
| [ ] | `pqcrypto` | 无外部库候选，按需评估 |
| [ ] | `grpc` | 先比较 PECL `grpc` 与 `bsn4/grpc`（Rust，见 §3.3）的构建链与 ABI |

C4 只在有实际需求时逐项确认，不批量硬塞进 C2/C3 矩阵；每次选做一项按 §2 循环。

#### 不做 / 平台限制（6 个）

| 状态 | 扩展 | 原因 |
| --- | --- | --- |
| [-] | `imap` | 上游已从 PHP 8.4 核心移除，官方推荐 FFI 等方式；7.4～8.3 也不补旧 Recipe |
| [-] | `glfw` | 平台 / 图形窗口依赖限制，不做 |
| [-] | `gmssl` | 专有替代协议栈，不做 |
| [-] | `rar` | 专有依赖限制，不做 |
| [-] | `sqlsrv` | 专有 ODBC for SQL Server，不做 |
| [-] | `pdo_sqlsrv` | 专有 ODBC for SQL Server，不做 |

同类：Windows 专用扩展、PHP 源码测试扩展不纳入。

### 3.2 static-php-cli 内置缺口与其他内置候选

需要补齐的内置扩展：

| 状态 | 扩展 | 接入要点 |
| --- | --- | --- |
| [x] | `dba` | 7.4～8.6；六个 handler 都是 feature，`php@` bundle 默认开 `cdb` / `inifile` / `flatfile`；新增 `berkeley-db` 5.3、`qdbm` 1.8、`lmdb` 0.9 / 1.0（默认 1.0）；不进 `[default_components]`；记录见 §5 |
| [x] | `odbc` | 7.4～8.6；新增 `unixodbc` 2.3（2.3.14），`--with-unixODBC`（pkg-config `odbc`）；7.4～8.4 旧 flavour 与 8.5/8.6 剩余 flavour 记 ignored；shared 独立构建由 `prepare` 补 `[no],[no]`；不进 `[default_components]` / `php-full-ext`；记录见 §5 |
| [x] | `pdo_odbc` | 7.4～8.6；依赖 `unixodbc` 与组件 `pdo`；7.4～8.3 传 `--with-pdo-odbc=unixODBC,{dep:unixodbc}`，8.4～8.6 走 pkg-config；不进默认组件集；记录见 §5 |

非扩展缺口（`[-]`）：

- `mbregex`：`mbstring` Recipe 已包含功能。
- `mysqlnd`：按现行规则不登记独立组件。
- `com_dotnet`：Windows 专用，不做。
- `password-argon2`：属于 `standard` 的 configure feature；如确需暴露为产品
  feature，再新增 `libargon2` dep，不按独立扩展接入。

非 static-php-cli 内置清单、但原扩展方案仍跟踪的项目：

| 状态 | 扩展 | 说明 |
| --- | --- | --- |
| [ ] | `enchant` | 待评估，需要 libenchant 及后端 / pkg-config 分析；当前探索与待定问题见 [enchant-接入方案](enchant-接入方案.md)（草稿，未定方案） |
| [ ] | `pdo_dblib` | 需要 FreeTDS 客户端库，待评估 |
| [ ] | `pdo_firebird` | 需要 Firebird 客户端库，待评估 |
| [ ] | `pspell` | 7.4～8.3；先确认官方状态与替代建议 |
| [-] | `oci8` / `pdo_oci` | 7.4～8.3；不做 |
| [ ] | `xmlrpc` | 7.4；先确认官方状态与替代建议 |

### 3.3 PIE 独有候选（非 static-php-cli 清单）

如仍需保留 PIE 方向的候选，按项评估、不进入 static-php-cli 对照的自动批次：

| 状态 | 候选 | 说明 |
| --- | --- | --- |
| [x] | `xattr` | 1.4.2（PECL `xattr`）；无外部依赖（glibc `sys/xattr.h`），仅 Linux；7.4～8.6 shared / `--static`、烟测与 `audit` 通过，记录见 §5 |
| [x] | `apfd` | 1.0.3（PECL `apfd`）；无外部依赖；RINIT 为非 POST 请求调用已注册 SAPI 表单处理器；7.4～8.6 shared / `--static`、SAPI 烟测与 `audit` 通过，记录见 §5 |
| [x] | `json_post` | 1.1.0（PECL `json_post`）；无外部库，依赖内置 `json`；PHP 8.6 `prepare` 适配 `error_details.code` 与 `zval_ptr_dtor_nogc`；7.4～8.6 shared / `--static`、SAPI 烟测与 `audit` 通过，记录见 §5 |
| [ ] | `CSV` | 无外部依赖小扩展 |
| [x] | `lzf` | 1.7.1（PECL `lzf`）；无外部依赖（随包 liblzf），7.4～8.6 shared / `--static`、烟测与 `audit` 通过，记录见 §5 |
| [x] | `timezonedb` | 2026.6（PECL `timezonedb`）；无外部依赖（随包 tzdata，替换 date 时区库）；7.4～8.6 shared / `--static`、烟测与 `audit` 通过，记录见 §5 |
| [ ] | `translit` | 按需评估 |
| [ ] | `jsonpath` | 按需评估 |
| [ ] | `memprof` | 按需评估 |
| [ ] | `enchant` | 与 §3.2 内置候选重复，只做一次 |
| [ ] | `gRPC` | 与 C4 的 PECL `grpc` 二选一，先比较 `bsn4/grpc` 与官方 grpc 方案 |

### 3.4 已有扩展的版本 / 系列补线（来自原扩展方案遗留）

以下不新增扩展，但要保留在计划中，待上游稳定版或按需补：

| 状态 | 扩展 / 版本补线 | 条件 / 目标 |
| --- | --- | --- |
| [ ] | `apcu`、`igbinary`、`imagick`、`memcached`、`msgpack`、`rdkafka`、`yaml`、`pcov` | 等待适配 PHP 8.6 的稳定版 |
| [ ] | `redis` 6.4 | 等 6.4 稳定版（当前 6.4.0RC1 不写入） |
| [ ] | `xdebug` 3.6 | 等 3.6 稳定版（当前 alpha 不写入） |
| [ ] | `swoole` | 等上游解除 PHP 8.6 上限 |
| [-] | `spx` 8.6 | 上游不支持 8.6，不列入 |
| [ ] | `ssh2` 7.4 | 旧系列按需评估 |
| [ ] | `ds`、`protobuf`、`mongodb` 7.4～8.1 | 旧系列按需评估 |
| [-] | `opentelemetry` 7.4 | 上游不支持，不强行加线 |

任何补线都必须有真实源码和实测记录；未通过或未测系列不写入 compat、Bundle 顶层线
或 `[default_components]`。

## 4. 接入顺序与批次

1. **第一批（P0，已完成）**：C2 的 `lz4` 与余下 4 个（`xz` / `fastchart` /
   `mysqlnd_ed25519` / `mysqlnd_parsec`）；`xz` 保持 dep 原名，`fastchart` /
   `mysqlnd_*` 复用现有依赖，全部完成系列验证。
2. **第二批（P1）**：C3 的 8 个外部扩展 + 内置 `dba`；其中 `uv` 只在实测通过的
   PHP 系列写 compat，`dba` 不进入任何默认组件集。
3. **第三批（P2，按需求）**：C4 的重型 / 按需扩展，逐项评估依赖链和构建成本；
   先做被选中的候选分析，不预先承诺全部接入。
4. **并行小批**：C3 的 `simdjson` / `yac` 等无重型新依赖的先做；内置 `odbc` /
   `pdo_odbc` 先做 unixODBC 源码与 static/shared 分析；PIE 独有候选按单独需求评估。
5. **版本补线**：按 §3.4 单独跟踪，不阻塞上述新扩展，也不把失败系列写成 compat。

每完成 §4 中一项，按 §2 规则更新 §3 状态与 §5 进度记录，再进入下一项。

## 5. 进度记录

每次通过一个扩展（或小批）后，在下表追加一行；未通过 / 阻塞也要记录状态和原因：

| 日期 | 扩展 / 事项 | 版本线 | 通过系列 / 模式 | 测试记录 | 未测 / 阻塞 |
| --- | --- | --- | --- | --- | --- |
| 2026-12-23 | `lz4` | 0.8 / 0.8.2；`lz4` 1.10 / 1.10.0 | 7.4～8.6，最小安装 shared + `--static`；block/raw/frame 往返；`audit` 8.5 / 8.6 | `tests/ci/history/20261223-1801-ext-lz4/` | `php-full-ext@8.6` 只做 plan，未跑完整静态安装；未单独跑 ZTS 变体 |
| 2026-12-24 | `snappy`（C3） | `snappy` 0.2 / 0.2.3；`snappy` 1.3 / 1.3.1 | 7.4～8.6 最小安装 shared + `--static`；固定压缩向量、空/二进制/大文本往返与非法输入警告烟测；各系列上游 6 个有效 PHPT PASS；`audit` 8.5 / 8.6 的 `component:snappy` | `tests/ci/history/20261224-2240-ext-snappy/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；static `bin/php` 仍动态依赖系统 `libstdc++` / `libgcc_s`（C++ 基础运行库） |
| 2026-12-24 | `maxminddb`（C3） | `maxminddb` 1.15 / 1.15.0；`libmaxminddb` 1.14 / 1.14.1 | 7.4～8.6 最小安装 shared + `--static`；官方 IPv4/IPv6 测试库 metadata / `get` / `getWithPrefixLen` / 异常烟测；各系列上游 3 个 PHPT 3/3 PASS；`audit` 8.5 / 8.6 的 `component:maxminddb` | `tests/ci/history/20261224-2101-ext-maxminddb/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体 |
| 2026-12-24 | `simdjson`（C3） | `simdjson` 4.0 / 4.0.0 | 7.4～8.6 最小安装 shared + `--static`；`simdjson_is_valid` / `simdjson_decode`（数组/对象）/ `key_value` / `key_exists` / `key_count`、`SimdJsonException` / `SimdJsonValueError` 父类与抛出；`audit` 8.5 / 8.6 的 `component:simdjson` | `tests/ci/history/20261224-1914-ext-simdjson/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；static `bin/php` 仍动态依赖系统 `libstdc++` / `libgcc_s`（C++ 基础运行库） |
| 2026-12-24 | `xlswriter`（C3） | `xlswriter` 3.0 / 3.0.0；`zlib` 1.3（解析 zlib-ng-compat 2.3 / 2.3.3） | 7.4～8.6 最小安装 shared + `--static`；`Vtiful\Kernel\Excel` 多 sheet 写读、`=SUM(B2:B3)` 缓存、`--ri` reader enabled；`audit` 8.5 / 8.6 的 `component:xlswriter`；可选 `openssl` feature shared/static 与 PHP `openssl` 静态共存 | `tests/ci/history/20261224-1812-ext-xlswriter/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；openssl feature 只测 8.5；3.0.0 已移除旧 `--enable-reader` / `--with-libxlsxwriter` |
| 2026-12-24 | `decimal`（C3） | `decimal` 2.0 / 2.0.1；`libmpdec` 4.0 / 4.0.1 | 8.2～8.6 最小安装 shared + `--static`；`Decimal\Decimal` 四则运算 / trim / isInteger、`Decimal\Rational`；`audit` 8.5 / 8.6 | `tests/ci/history/20261224-1135-ext-decimal/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；上游 2.0.2 tag 无 release，按 2.0.1 接入 |
| 2026-12-24 | `uuid`（C3） | `uuid` 1.3 / 1.3.0；`libuuid` 1.0 / 1.0.3-5f76e50 | 7.4～8.6 最小安装 shared + `--static`；`uuid_create` / `uuid_is_valid` / `uuid_compare` / `uuid_is_null` / `uuid_type` / `uuid_variant` / `uuid_parse` / `uuid_unparse` / `uuid_time`；`audit` 8.5 / 8.6 | `tests/ci/history/20261224-1105-ext-uuid/` | fork 不含可选 `uuid_generate_md5` / `uuid_generate_sha1` / `uuid_time64` / v6/v7（对应 PECL 用例 skip）；未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体 |
| 2026-12-23 | C2 部分：`xz` / `fastchart` / `mysqlnd_ed25519` / `mysqlnd_parsec` | `xz` 1.2.2、`fastchart` 1.9.0、两个 mysqlnd 插件 1.0.2 | `xz`：8.5 shared 与 static fold；`fastchart`：8.5 shared（默认关闭 PNG/JPEG/WebP）、开启三个编码 feature 的 shared、static fold；两个 mysqlnd 插件：8.5 / 8.6 shared（PHP 8.6 auth callback 补丁） | 待补 | 已验证 CLI plan、模块加载和基础功能（xz 编解码、fastchart SVG）；完整 7.4～8.6 矩阵、`audit`、真实 MariaDB 认证和多系列静态安装待恢复测试后补 |
| 2026-12-25 | `uv`（C3） | `uv` 0.3 / 0.3.1；`libuv` 1.53 / 1.53.0 | 8.0～8.6 最小安装 shared + `--static`；`uv_async` / `uv_timer`、`Socket` 经 `uv_tcp_open` 读写、stream 资源 `uv_poll` 烟测；各系列上游 57 个 PHPT 54 PASS / 2 SKIP / 1 无 tty 环境失败（`800-uv_tty.phpt` pty 下 PASS）；`audit` 8.5 / 8.6 的 `component:uv` | `tests/ci/history/20261225-0850-ext-uv/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；`uv_poll_init` 在 PHP 8 只接受 stream 资源，`Socket` 对象仅经 `uv_tcp_open` / `uv_udp_open`（上游既有行为） |
| 2026-12-25 | `yac`（C3） | `yac` 3.0 / 3.0.3 | 7.4～8.6 最小安装 shared + `--static`；`set`/`get`/`add`/`delete`、多键/前缀、数组/对象/二进制往返、压缩与 flush 烟测；各系列上游 70 个 PHPT 61 PASS / 9 SKIP / 0 FAIL；`audit` 8.5 / 8.6 的 `component:yac`；另验证 PHP 8.5.14 NTS + clang 21.1.8 + LTO 的 shared / `--static` 最小安装与 smoke | `tests/ci/history/20261225-1800-ext-yac/` | 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；3.0 起随包 LZ4，旧计划的 fastlz dep / igbinary feature 已不适用 |
| 2026-12-25 | C2 余下四项（合并批）：`xz` / `fastchart` / `mysqlnd_ed25519` / `mysqlnd_parsec` | `xz` 1.2 / 1.2.2；`fastchart` 1.9 / 1.9.0；两个 mysqlnd 插件 1.0 / 1.0.2；依赖 `xz` 5.8.5、`freetype` 2.13.3、`libpng` 1.6.59、`zlib-ng-compat` 2.3.3、`libsodium` 1.0.23、`openssl` 3.5.10，feature 组合另带 `libjpeg-turbo` 3.1.4.1、`webp` 1.6.0 | 合并安装矩阵 24/24 通过：16 个按系列/模式合并的默认用例（`xz` 7.4～8.6、`fastchart` 8.1～8.6、两个 mysqlnd 插件 8.2～8.6；每系列 shared / `--static` 各一次）+ 8 个 `fastchart=feature:[png,jpeg,webp]` 用例（shared 8.1～8.6，`--static` 8.5 / 8.6）；状态、树内库解析、`--ri` 与各扩展烟测通过；8.5 / 8.6 `audit` 的四个目标组件选项全部处置 | `tests/ci/history/20261225-1812-ext-c2-matrix/` | 未跑上游 PHPT（`xz` 上游 `xzencode_error_php8.phpt` 在 PHP 8.2 因测试自身引用未定义常量 `FORCE_DEFLATE` 失败；`fastchart` 529 项耗时过大；mysqlnd 插件需真实服务器）；未做真实 MariaDB 认证、ZTS、`php-full-ext@8.6` 完整静态安装；shared PHP 8.2～8.6 安装存在 `bin/php` 需树内 `libz.so.1` 的非致命声明闭包警告；`mysqlnd_ed25519` `--ri` 显示源码内 1.0.1，包版本为 1.0.2 |
| 2026-12-25 | `mysqli` / `pdo_mysql` 补 `zlib` 依赖（修复 C2 观察到的声明闭包警告） | `zlib` 1.3（解析 `zlib-ng-compat` 2.3 / 2.3.3） | 7.4～8.6 共 16 个只读 `plan` 均带入 `dep:zlib`；实装 `php@8.2` shared 合并 `xz` / `fastchart` / 两个 mysqlnd 插件、`php@8.6` shared 仅 `pdo_mysql`、`php@7.4` `--static` 仅 `pdo_mysql` 均成功且无警告；shared 的 `bin/php` 将 `libz.so.1` 解析到树内 `lib/phprt`，static 不动态链接 `libz` | `tests/ci/history/20261225-2013-ext-mysqli-zlib/` | 未重跑完整 C2 24 用例矩阵、上游 PHPT、`audit`、真实 MariaDB 认证、ZTS 和 `php-full-ext@8.6` 完整静态安装 |
| 2026-12-25 | `dba`（P1 内置） | `berkeley-db` 5.3 / 5.3.28；`qdbm` 1.8 / 1.8.78；`lmdb` 0.9 / 0.9.36、1.0 / 1.0.2 | 36/36 通过、无警告：7.4～8.6 × 产品 shared / `--static` × lmdb 0.9 / 1.0 的 32 个六 handler 用例，7.4 / 8.5 / 8.6 的 `dba.so` 3 个，8.5 bundle 默认 feature 1 个；六个 handler 读写 / 替换 / 删除 / 遍历 / 重开烟测；shared 树内库解析、static 不动态链接；7.4 / 8.5 / 8.6 `audit` 的 `component:dba` 选项全部处置 | `tests/ci/history/20261225-2300-ext-dba/` | 未跑上游 PHPT、ZTS；未加入 `php-full-ext` bundle；`berkeley-db` 未打补丁时有 250 条 `-Wbuiltin-declaration-mismatch` 警告，改名补丁后抽查重编 `bt_compare.c` 为 0 条，未对整库重新统计 |
| 2026-12-26 | `odbc` / `pdo_odbc`（内置） | `unixodbc` 2.3 / 2.3.14 | 19/19 通过、无警告：7.4～8.6 × 产品 shared / `--static` 的 16 个最小安装（`odbc` + `pdo_odbc`），7.4 / 8.4 / 8.6 的 shared module（`odbc.so` / `pdo_odbc.so`）3 个；SQLite3 与临时 GreatSQL 8.4.4-5 两套 DSN（直连 + 别名）烟测建表 / 增删改查 / 预处理 / 元数据 / 事务 / 错误；shared 树内 `libodbc.so.2` 解析、static 不动态链接 `libodbc`；7.4～8.6 `audit` 的 `component:odbc` / `component:pdo_odbc` 选项全部处置 | `tests/ci/history/20261226-1932-ext-odbc/` | 未跑上游 PHPT 的 MySQL 类子集、ZTS、`php-full-ext@8.6` 完整静态安装；驱动只作测试夹具，不带进产品；7.4～8.4 的 shared module `--ri odbc` 的 `ODBC library` 因上游 `build-defs.h` 为空（功能与链接正常） |
| 2026-12-28 | `xattr`（PIE 候选） | `xattr` 1.4 / 1.4.2 | 7.4～8.6 最小安装 shared + `--static`；16/16 通过；`tests/php-ext/xattr.php` 覆盖 `xattr_supported`、set/get/list/remove、`XATTR_USER` / `XATTR_ALL`、`XATTR_CREATE` / `XATTR_REPLACE`、二进制值与缺失属性无 warning；`audit` 8.5 / 8.6 的 `component:xattr` | `tests/ci/history/20261228-1500-ext-xattr/` | 未跑上游 PHPT（`003-set-get-link.phpt` 需 root 且预期依赖 SELinux 属性）、`php-full-ext@8.6` 完整安装和 ZTS 变体；仅 Linux；无外部依赖 |
| 2026-12-29 | `lzf`（PIE 候选） | `lzf` 1.7 / 1.7.1 | 7.4～8.6 最小安装 shared + `--static`；16/16 通过；`tests/php-ext/lzf.php` 覆盖 `lzf_compress` / `lzf_decompress` 往返、固定向量、二进制与空串、`lzf_optimized_for`、`lzf.compress` 流过滤器的 `ZV` 分块与损坏数据 warning；`audit` 8.5 / 8.6 的 `component:lzf` | `tests/ci/history/20261229-2200-ext-lzf/` | 未跑上游 PHPT（`005.phpt` 的 `lzf.decompress` 流过滤器上游未实现并标 XFAIL）、`php-full-ext@8.6` 完整安装和 ZTS 变体；`--enable-lzf-better-compression` / `--with-liblzf` 未启用 |
| 2026-12-29 | `timezonedb`（PIE 候选） | `timezonedb` 2026 / 2026.6 | 7.4～8.6 最小安装 shared + `--static`；16/16 通过；`tests/php-ext/timezonedb.php` 断言 `timezone_version_get()` 为 `2026.6`、`DateTimeZone` / `date` 行为；`audit` 8.5 / 8.6 的 `component:timezonedb` | `tests/ci/history/20261229-2250-ext-timezonedb/` | 上游无 PHPT；`php-full-ext@8.6` 完整安装和 ZTS 变体未跑；`php_date_set_tzdb()` 只在扩展版本高于 PHP 内置 tzdb 时替换 |
| 2026-12-30 | `apfd` + `json_post`（PIE 候选，联合） | `apfd` 1.0 / 1.0.3；`json_post` 1.1 / 1.1.0 | 7.4～8.6 最小安装 shared + `--static` 合并安装；16/16 通过；`tests/php-ext/apfd.php` 经 `cli-server` 覆盖 PUT/PATCH URL-encoded、multipart 上传、POST 原生解析与空请求体；`tests/php-ext/json_post.php` 覆盖 POST `application/json` / `text/json`、嵌套/空对象/根数组/标量、`flags=0`、`onerror.response`/`warning`/`exit`，以及两扩展同时加载的 PUT/PATCH JSON 联合解析；`audit` 8.5 / 8.6 的 `component:apfd` / `component:json_post` | `tests/ci/history/20261230-1540-ext-apfd-json-post/` | 上游 PHPT 未跑（apfd 需 `--PUT--`，json_post 需 `--POST_RAW--` CGI 环境）；`php-full-ext@8.6` 完整安装和 ZTS 变体未跑；json_post 32 位大整数 flags 场景未单独验证（本地 64 位） |

记录约定：

- “测试记录”填 `tests/ci/history/<时间>-<主题>/` 路径，日志路径写在该目录的 `analysis.md`。
- 一行只对应一个扩展或 §2 允许的小批；失败 / 阻塞行写明原因，后续通过时另追加一行，
  不覆盖旧行。
- 未测系列、失败系列和撤回的 compat / Bundle 默认线必须写清；只写实际通过的部分。

## 6. 每项接入约定

- 源码、版本线、sha256 写 `source.toml`；依赖约束写消费方 `package.toml` 和对应
  PHP 系列 / Platform Bundle，不能只改 Bundle 默认线。
- 每个外部扩展先确认上游 configure、C 依赖和 static/shared 支持；上游支持 static
  折叠时同时声明并验证 `static` / `shared`，不能默认只做 shared。
- 依赖版本线先比较候选版本与 PHP 系列、工具链、ABI / pkg-config 约束；需要按系列
  分线时写清依据，保留旧线和旧补丁，不删除现有 config。
- `prepare` 只做无法用 configure 解决的最小、幂等源码修正；必须同时验证干净解压和
  已有工作区；PHP 8.6 等 API 兼容补丁只在对应 `PHP_VERSION_ID` 条件生效。
- 组件内 PHP 依赖使用 `component("名字")`，dep 槽用裸名；必需 / 可选依赖按
  `needs` / `features` / `ignored` 处置，不把可选集成写成硬依赖。
- 外部扩展进入已实测通过系列 Bundle 的顶层线；经 8.6 实测通过后同步
  `php-full-ext@8.6` 默认组件。新增内置扩展默认不加入 `[default_components]`，
  除非另有明确确认。

## 7. 验证与记录

每个扩展 / 每个批次至少完成：

1. `phprt audit php@8.5` / `php@8.6`：上游选项全部处置为 `configure` / `features` /
   `ignored`，无未处理或过期项。
2. 最小安装验证：`--disable-default-component all --component '<组件>'`，覆盖所有
   声明支持 PHP 系列的 shared 与 `--static`；不能靠默认组件集掩盖依赖缺口。
3. PHP 功能测试：写 PHP 烟测并执行真实函数 / 类 / 本地请求等，不只检查 `php -m`；
   涉及线程模型或 ZTS 的组件补 `--thread-safety zts` 及独立 ZTS 变体验证。
4. 记录落盘：`tests/ci/history/<时间>-<主题>/{test.sh,note.md,analysis.md}`，写清
   通过 / 失败 / 未测系列、依赖版本线、命令、日志路径和失败原因；失败项撤回对应
   compat / 默认线，不留半套声明。
5. 回归检查：`python3 scripts/check-docs.py check`、`python3 scripts/check-bundles.py`、
   `git diff --check`，以及受影响的 `static_plan` / package / full-ext plan 测试。

## 8. 文档与归档

- 接入后同步 `docs/manual/PHP.md` 扩展矩阵与数量、`docs/design/PHP-8.6-EXTENSIONS.md`
  兼容说明；如有名称 / feature 语义变化同步 `docs/design/CONTRACT.md` /
  `docs/design/FEATURES.md` / `docs/design/SOLVER.md`。
- 新外部扩展的 Bundle 默认线和 8.6 full-ext 默认组件同步后再归档；保留现有历史
  验证记录，不删除旧结果。
- 本方案作为剩余扩展接入的统一入口；已完成项只在 §5 追加记录，不删历史。
