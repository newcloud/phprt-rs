# PHP 扩展补充方案：逐项开发

状态：方案，未实现。`intl` 已实现（PHP 8.6 + ICU，static / shared 实测通过，见
[../manual/PHP.md](../manual/PHP.md)）；`opcache` 已作为 PHP 7.4 ~ 8.6 的默认组件接入
（7.4~8.4 shared，8.5 起上游强制 static）；其余扩展只做初步分析，不表示已排期。

这份文档回答两件事：

1. 为什么按“一次一个扩展”推进，而不是批量加；
2. 每个扩展需要哪些依赖、编译方式和验收，开发中发现的约束如何回写到文档。

## 1. 开发方式：一次只做一个

每项按同一个闭环走完，再开始下一项：

```text
确定扩展来源（内置 / PECL）
  -> 读 PHP 源码的 ext/<名字>/config.m4
  -> 读发行版 spec（必要时用 source/get_and_extract.sh 取源码包）
  -> 写 dep / component recipe
  -> plan / audit
  -> 一次性脚本实跑（install + remove / add，static 与 shared 都验证）
  -> 把新发现写回本文档
  -> 提交
  -> 下一项
```

原因：

- **失败可归因**：每个扩展的失败模式不同。ICU 是 C++、数据打包和源码子目录；libpq 是 `pg_config` / `libpq.pc`；OpenLDAP 是 `lber ldap` 的 pkg-config 和 SASL；PECL 扩展还要先确认 PHP 8.6 的 Zend API 兼容性。混在一起做，CI 报错时无法判断是哪个依赖或参数的问题。
- **约束能及时生效**：每项完成后把“踩到的坑”写成规则，下一项开工前先读。批量开发只能事后总结，约束不了已经写完的代码。
- **验收范围小**：一次只新增一个依赖闭包，`plan` 输出、构建顺序、安装树变化都容易核对。
- **不做无依据的预判**：没有实测过的版本线和 feature 不写进 catalog / recipe。PECL 扩展在 PHP 8.6 上是否可编，必须逐个编译确认。

每项的完成定义：

- `plan` / `audit` 能过；
- 一次性脚本覆盖“未选中时不存在”“选中后可用”“remove → add shared”和依赖版本变体；
  脚本和一句话记录放进 `tests/ci/history/<时间>-<主题>/`；
- 8.6 先过，再按需要测 8.5 / 8.1 / 8.0 / 7.4；跳过哪个版本要在 note 里写原因；
- static / shared 的差异符合预期；
- 依赖库版本进 catalog，版本线进 bundle；
- 本文档 §8 记录了本轮新发现；
- 提交信息只包含这一项及其文档；
- 正式 CI 只保留稳定后的最小回归集，不要求把一次性脚本原样搬进去。

## 2. 请求清单与现状

用户列出的扩展，先按 PHP 8.6 的真实来源分类。`ldap` 在 PHP 里是内置扩展，不是 PECL。

| 扩展 | 真实来源 | 外部依赖 | 当前状态 | 说明 |
| --- | --- | --- | --- | --- |
| `intl` | 内置 | ICU | 缺失 | 第一项；C++，ICU 数据打包 |
| `bcmath` | 内置 | 无 | 已静态编入 | 产品基础参数已有 `--enable-bcmath` |
| `exif` | 内置 | 无（mbstring 可选） | 已静态编入 | 产品基础参数已有 `--enable-exif` |
| `soap` | 内置 | libxml | 已接入 | 7.4～8.6 static/shared，`--enable-soap`，复用 libxml2 依赖 |
| `opcache` | 内置 | 无 | 已作为默认组件接入 | 7.4~8.4 上游强制 shared，需要 `zend_extension`；8.5 起强制 static、总是加载 |
| `gmp` | 内置 | GNU MP 6.3.0 | 已接入 | 7.4～8.6 static/shared，`--with-gmp={dep:gmp}` |
| `tidy` | 内置 | HTML Tidy（libtidy）5.8.0 | 已接入 | 7.4～8.6 static/shared，`--with-tidy={dep:tidy}` |
| `pgsql` | 内置 | libpq 18.7 | 已接入 | 7.4～8.6 static/shared，`--with-pgsql={dep:libpq}` |
| `pdo_pgsql` | 内置 | libpq + PDO | 已接入 | 7.4～8.6 static/shared，`--with-pdo-pgsql={dep:libpq}` |
| `readline` | 内置 | libedit 3.1（复用已有 editline 依赖）+ ncurses 6.5 | 已接入 | 7.4～8.6 static/shared，`--with-libedit` |
| `bz2` | 内置 | bzip2 1.0.8 | 已接入 | 7.4～8.6 static/shared，`--with-bz2={dep:bzip2}` |
| `ftp` | 内置 | 无（FTP-SSL 跟随 openssl 扩展） | 已接入 | 7.4～8.6 static/shared，`--enable-ftp` |
| `snmp` | 内置 | Net-SNMP 5.9.5.2 | 已接入 | 7.4～8.6 static/shared，`--with-snmp={dep:net-snmp}` |
| `xsl` | 内置 | libxslt 1.1.43，+ DOM / libxml | 已接入 | 7.4～8.6 static/shared，`--with-xsl`；需同时选 `dom` |
| `dom` | 内置 | libxml2 | 已接入 | 7.4～8.6 static/shared，`--enable-dom`；`xsl` 的前置 |
| `ldap` | 内置 | OpenLDAP，SASL 可选 | 已接入 | 7.4～8.6 static/shared，`--with-ldap={dep:openldap}`，未启用 SASL |
| `mongodb` | PIE / PECL | 源码包自带 libbson / libmongoc；树内 OpenSSL / zlib | 已接入 2.6.0 | 8.2～8.6 shared，关掉 SASL / Snappy / Zstd / 客户端字段加密 |
| `pcov` | PIE / PECL | 无 | 已接入 1.0.12 | 代码覆盖率驱动；7.4～8.5 shared，8.6 上游暂不兼容 |
| `memcache` | PECL | 无 | 缺失 | 旧 memcache 客户端，不是 memcached |
| `mailparse` | PIE / PECL | 无（mbstring 可选） | 已接入 3.2.2 | MIME 解析；7.4～8.6 shared |
| `ds` | PIE / PECL | 无 | 已接入 2.0.0 | 高效数据结构；8.2～8.5 shared，8.6 上游暂不兼容 |
| `grpc` | PECL | gRPC core / protobuf / abseil / c-ares / OpenSSL / zlib | 缺失 | 依赖最重，放最后 |
| `opentelemetry` | PIE / PECL | 无 | 已接入 1.5.0 | 8.0～8.6 shared，Zend Observer 自动插桩 |
| `parallel` | PECL | 无 | 已接入 1.2.16 | 8.0～8.6 shared，只支持 ZTS；用 `constraints` 禁止 NTS |
| `ast` | PIE / GitHub | 无 | 已接入 1.1.4 | 抽象语法树；7.4～8.6 共用 `1.1` 线，shared |

现状判断：

- `bcmath`、`exif` **不是缺失**，由产品基础 `configure` 参数静态打开。`opcache` 已经是
  8 个系列的默认组件：7.4~8.4 用 shared + `zend_extension` 加载，8.5 起上游强制静态、
  总是加载；两者的构建方式不同，不能用同一组 `configure` 参数。
- `bcmath` / `exif` 是否改成可管理的组件是独立决定，见 §9；默认不为了统一而改动已有行为。
- 其余内置扩展需要组件 recipe；PECL 扩展需要 catalog 版本线、`LINES` 产品范围和实际编译验证。

## 3. 现有添加模式（本仓库事实）

### 3.1 内置扩展

以 `mbstring` / `gettext` / `gd` 为样板：

```python
return component(
    product = "php",
    name = "gettext",
    modules = ["gettext"],
    modes = ["static", "shared"],
    tools = [tool("autoconf", min = "2.68")],
    configure = ["--with-gettext"],
    source_path = "ext/gettext",   # 产品 profile 的 bundled_path 已能推导时可省
    ini = "20-gettext.ini",
)
```

规则：

- 内置组件必须出现在产品的 `BUILTIN_EXTS` / `bundled` 里。
- 默认挂载方式由产品 profile 的 `defaults.bundled = "static"` 决定；组件需要别的
  默认值时用 recipe 的 `default_mode` 覆盖，并保证它在 `modes` 里。
- 上游 `config.m4` 支持 `$ext_shared` 时，`modes` 写 `["static", "shared"]`，并加
  `autoconf`（shared 走 phpize）。上游硬编码 static 的（如 `libxml`）只写 `static`。
- `opcache` 是版本分界的例子：7.4~8.4 启用时强制 shared（`ext_shared=yes`），
  只写 `["shared"]` 并用 `default_mode = "shared"`；8.5 起上游删除关闭参数、
  `PHP_NEW_EXTENSION(..., [no])` 强制 static，只写 `["static"]`，且没有 `.so` 和 ini。
- 未选中或 shared 时，产品需要对应的关闭参数，写在产品 recipe 的 `BUILTIN_DISABLE`；
  选中 static（fold）时该关闭参数会被跳过，改用组件 recipe 的 `configure`。8.5 起
  opcache 没有关闭参数，不能写进 `BUILTIN_DISABLE`。

### 3.2 PECL / 外部扩展

以 `redis` / `swoole` / `memcached` 为样板：

- 组件 `modes` 按上游能力声明（上游支持 static fold 时必须同时开发和验证 `static` /
  `shared`，不能默认只写 `shared`；只支持一种模式时记录原因），`version/url/sha256`
  来自 catalog。
- 依赖默认线必须比较候选版本及适用 PHP 系列/工具链/ABI 后再确定；跨系列不一致时
  分线或保留备选线，不能只把随手一条线当默认。
- `LINES` 同时声明产品范围和依赖线范围，例如：

```python
LINES = {
    "3.4": {
        "product": ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"],
        "libmemcached": ["1.1"],
        "zlib": ["1.3"],
    },
}
```

- bundle 顶层写该系列的默认扩展线，例如 `swoole = "6.2"`；没有写入 `LINES` 的
  系列不会选线，显式选择会停在选线阶段。
- PECL 扩展在 PHP 8.6 上是否可编，必须实测；不能因为“有新版”就写进 catalog。

### 3.3 依赖和版本线

两种依赖命名方式：

- **依赖名与组件名相同**（`gd` -> `libpng` 不是同名，`sqlite3` -> `sqlite` 也不同名；
  同名的情况如 `openssl`）：依赖线和产品范围的约束写在组件的 `LINES` 里。
- **依赖名与组件名不同**：用 `PRODUCT_DEP_LINES` 按产品系列列出允许的依赖线，
  例如 `ffi`：

```python
PRODUCT_DEP_LINES = {
    series: {"libffi": ["3.8"]}
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"]
}
```

- 依赖的默认线写在 bundle 的 `[deps]`，补丁只写在 catalog。
- 组件通过 `needs` 引入依赖；依赖 feature 用 `dep_configure` 转发或
  `features.<name>.needs` 条件引入。
- 不做依赖推导：漏写 `needs` / `deps` 时，PHP configure 会报错。

#### 3.3.1 依赖线按 PHP 系列判断，不默认共用

**默认规则：每个 PHP 系列用它自己的依赖线。** 不能因为“新版本也能编”就把
2026 年的最新线直接套到 PHP 7.4 上；也不能因为“ABI 没变”就跳过编译验证。

判断顺序：

1. **消费者源码**：PHP `ext/<名字>` 用到的 API 在候选版本里是否还在、签名是否变了。
   先读 `config.m4` / `config0.m4` 和实际调用的函数，再看目标版本是否删了旧 API。
2. **消费者构建检查**：`PKG_CHECK_MODULES` 的最低版本和模块名、`--with-*` 是否接受
   目录参数。这只给下界，不说明“越新越好”。
3. **依赖的兼容承诺**：`soname` / libtool version-info 是否变、major 是否声明 breaking、
   release notes 有没有 API 删除。ABI 稳定只说明同 soname 的旧二进制还能跑，
   不说明旧 PHP 扩展能用新头文件编译。
4. **该系列的主流栈**：PHP 分支发布/维护期内，Fedora / Debian / Remi / PHP 官方 CI
   实际装的是哪条线。EOL 系列优先复现当时的稳定组合，安全更新只在该 major 线内追
   最新补丁，不跨 major。
5. **实测**：目标 PHP 系列 + 候选依赖线编译，至少检查 `php -m` 和该扩展的一个真实
   功能。没有实测的系列不写进 `LINES` / `PRODUCT_DEP_LINES`。

结论分三类：

| 类型 | 判断 | 例子 |
| --- | --- | --- |
| 强耦合 / 有破坏性变更 | 按系列分线，每个系列单独实测 | OpenSSL 1.1.1 / 3.x / 4.x；libxml2 2.11 / 2.15；libcurl 7.88 / 8.23；ICU 按 PHP 系列 |
| ABI/API 稳定，消费者只用稳定子集 | 可以共用一条线，但仍要在每个系列编译一次 | zlib 1.3；libffi 3.8；oniguruma 6.9；sqlite 3.54 |
| 不确定 | 先按系列分，实测后再考虑合并 | libpq、OpenLDAP、ICU 老系列 |

这条规则同时写进 [ADD-RECIPE.md](../design/ADD-RECIPE.md) §2，作为后续新增扩展的固定检查。

仓库里的现有判断：

- `openssl`：PHP 7.4 / 8.0 只允许 1.1.1；8.1 起才允许 3.0 / 3.5，8.5 起才允许 4.0。
  原因是旧分支的 `ext/openssl` 源码编不过 3.x，不是 ABI 问题。
- `libxml2`：7.4 / 8.0 固定在 2.11；2.12 改了 `xmlStructuredErrorFunc` 的 const 签名
  并删了 `ATTRIBUTE_UNUSED`，EOL 分支没有拿到上游修复。
- `libcurl`：7.4 / 8.0 用 7.88，8.1 起用 8.23；和 OpenSSL 的系列选择联动。
- `zlib` / `libffi` / `oniguruma` / `sqlite`：所有系列共用一条线。`libffi` 的
  soname 是 `libffi.so.8`，PHP 只要求 `>= 3.0.11` 并使用稳定 API，所以 3.8 可以
  用在 7.4；这不代表所有依赖都能这样处理。

落盘方式：

- 分线：组件的 `LINES` / `PRODUCT_DEP_LINES` 只列经过验证的线，bundle 的 `[deps]`
  写该系列的默认线。
- 共用：在组件注释里写清“为什么可以共用”（soname、PHP 最低版本、实测覆盖的系列）。
- 新增 PHP 系列时，先按第 4 步查该系列的主流栈，再决定是复用现有线还是新增线；
  不允许“先共用，编不过再改”。

判断记录模板：

```text
依赖：
PHP 系列：
候选线：
消费者检查（config.m4 / pkg-config / 用到的 API）：
依赖兼容承诺（soname / major 策略 / breaking changes）：
该系列主流栈证据：
实测结果：
结论：共用 / 分线 / 暂不支持
```

### 3.4 多 feature、多依赖约束

参考 `gd` / `swoole` / `redis`：

- 扩展自己的开关放 `features`，每个 feature 声明 `needs`、`configure`、
  必要时用 `requires` 限定产品系列。
- 需要依赖库 feature 时，组件用 `dep_configure = {"jpeg": []}` 之类的转发，
  bundle 的 `component_presets` 决定选中时的默认组合。
- 看过但决定不开放的选项写 `ignored`，写清理由（缺依赖 / 少用 / 调试用途）。
- 条件能力用 `requires` 表达，不在 `target(ctx)` 里写 `if` 判断产品版本。

### 3.5 ini 语义

- 普通扩展：`ini = "20-<名字>.ini"`，默认写 `extension=<名字>.so`。
- Zend 扩展（`xdebug`、`opcache`）：必须用 `ini_lines = ["zend_extension=<名字>.so"]`，
  不能写 `extension=`。
- 依赖非系统运行库的 `.so` 由产品 profile 的 runtime/rpath 统一处理，不手工写
  `LD_LIBRARY_PATH`。

### 3.6 测试：一次性脚本与 history

#### 3.6.1 为什么不做固定测试脚本

固定脚本、固定 TSV、固定“必须通过的测试矩阵”会变成下一个 agent 的完成标准：
它会认为“写一个测试脚本并跑通”就是开发完成，不再继续找扩展真正的问题。

所以开发期的测试是**一次性**的：

- 每次针对当前扩展写一份临时脚本，跑完把脚本和一句话记录留在 `history` 里；
- 不要求固定格式、固定步骤、固定脚本名；
- 复用旧脚本只是为了少写代码，不是必须遵守的流程；
- agent 自己决定这次测哪些 PHP 版本、模式、feature、依赖版本，以及哪些先不测。

固定脚本只应该减少重复劳动，不应该定义“做完”的标准。

#### 3.6.2 history 目录

```text
tests/ci/
  README.md                 # 这一节的原则
  history/
    20261129-1238-ffi/
      note.md               # 一句话描述 + 未测项 + 可能问题
      test.sh               # 这次实际跑的脚本，可以复制、可以很脏
```

每次测试新建一个带时间戳的目录，里面放：

- `note.md`：自由格式，不要求字段齐全。至少写清楚：日期、扩展、测了哪个 PHP
  版本、用了什么方式（install / remove / add / 模式 / `--dep`）、结果、没测什么、
  可能有什么问题。
- `test.sh`：这次真正执行的脚本。允许硬编码版本、允许只跑一个组合、允许有调试输出。

示例：

```text
2026-11-29 12:38 添加 ffi 扩展测试脚本 ffitest.sh

测试 8.5：install 加 ffi；remove 后 add；static / shared；--dep libffi=3.4。
结果：8.5 通过。
没测：8.3（recipe 还没有 ffi 的线）；libffi 3.2 线。
可能问题：8.3 的 PHP API 可能不兼容；3.2 线没验证过。
```

规则：

- 不写 TSV，不维护固定表头；需要表格时就在 `note.md` 里写一小段文字表格。
- `history` 是实验记录，不是审计凭证，也不是合并门槛。
- 失败也记录，写清日志在哪；成功的记录可以只写一句话。
- 脚本和记录可以提交，方便下次参考；但不会被自动执行。

#### 3.6.3 每次测什么（建议，不是模板）

按扩展和当前问题选，不必每次全跑：

| 维度 | 建议 |
| --- | --- |
| PHP 版本 | 先 8.6；再按需要测 8.5 / 8.1 / 8.0 / 7.4；8.2 / 8.3 / 8.4 只在怀疑系列边界时补 |
| 模式 | 内置扩展测 static + shared；只支持 static 的记 n/a；PECL 只测 shared |
| feature | 该系列允许的 feature 全开；依赖 feature 用 `dep:依赖[...]` 一起开 |
| 生命周期 | `install` 加扩展 → `remove` → `add` 切模式；至少覆盖一次 |
| 依赖版本 | 默认线 + 一条替代线或旧补丁；`--dep NAME=LINE` 或 `--dep NAME=<精确版本>` |
| 运行时 | 不依赖外部服务的真实调用；需要数据库/LDAP 服务的测试单独标记 |

跳过某一项时，在 `note.md` 里写一句为什么（例如“8.3 recipe 还没加”“3.2 线不在
`PRODUCT_DEP_LINES` 里”），不要默默跳过。

#### 3.6.4 复用，而不是约束

- 现有 `tests/local-ci.sh` 继续作为 mbstring / pcntl / gettext 的稳定回归，不改成
  一次性脚本。
- 新扩展的临时脚本可以从 `tests/local-ci.sh` 或上一次的 `history/.../test.sh`
  复制，再按当前需要改。
- 只有同一段逻辑重复三次以上，才考虑抽成函数（例如 `run_phprt`、临时根、
  `expect_module`、`php -n` 检查）。需要时可以加一个可选的 `tests/ci/lib.sh`，
  只放这些机械函数；它不包含测试矩阵、不规定顺序、不 source 也能跑。
- 不建“所有扩展都必须调用”的公共测试入口；那会重新变成固定流程。

#### 3.6.5 与正式 CI 的边界

| 正式 CI | history 里的一次性脚本 |
| --- | --- |
| 固定场景、隔离环境、每次提交跑 | 临时组合、共用缓存、按问题改 |
| 失败阻断合并 | 失败先记录，继续或停下由人决定 |
| 覆盖声明的支持范围 | 只覆盖这次关心的边界 |
| 稳定、少改 | 随时改，脚本本身就是记录的一部分 |

落地方式：

- 开发期脚本放 `tests/ci/history/<时间>-<主题>/`，不进 `cargo test`，不进 GitHub
  Actions；
- 一个扩展稳定后，再把 8.6 的最小场景收敛到 `tests/local-ci.sh` 或新的固定脚本，
  作为回归；
- 全矩阵不固化。固定下来的是“怎么防止回归”，不是“开发时必须跑完哪些组合”。

#### 3.6.6 运行时检查参考

按需选，不要求全做；需要外部服务的测试单独标记。

| 扩展 | 不依赖外部服务的检查 |
| --- | --- |
| `intl` | `INTL_ICU_VERSION`、`IntlDateFormatter`、`Collator`、`Normalizer` |
| `gmp` | `gmp_version()`、`gmp_add` / `gmp_pow` |
| `soap` | `SoapClient` / `SoapServer` 类存在 |
| `pgsql` | `pg_connect` 函数存在；`php -i` 里的 libpq 版本 |
| `pdo_pgsql` | `PDO::getAvailableDrivers()` 含 `pgsql` |
| `ldap` | `ldap_connect` / `ldap_search` 函数存在 |
| `mongodb` | `MongoDB\Driver\Manager` 类存在 |
| `pcov` | `pcov\start` / `pcov\stop` 函数存在 |
| `memcache` | `Memcache` 类存在；`getVersion` 只在有服务时调用 |
| `mailparse` | `mailparse_msg_create` / `mailparse_msg_parse` |
| `grpc` | `Grpc\Channel` 类存在 |
| `ast` | `ast\parse_code` 解析一小段 PHP |

连接、查询、LDAP bind 这类需要真实服务的测试，默认不跑；有环境时再单独加。

## 4. 调研方法：Fedora spec + PHP config.m4

### 4.1 取发行版源码包

```bash
cd /home/z/testphp/source/rpm
../get_and_extract.sh icu php
```

脚本会下载 `<包名>.src.rpm`，解压到同名目录（如 `icu-77.1-1.fc43.src/`），里面有
`*.spec` 和上游源码包。

### 4.2 读什么

| 位置 | 用途 |
| --- | --- |
| `BuildRequires` | 依赖库、构建工具、pkg-config 模块名 |
| `%configure` / `%build` | 发行版实际使用的 configure 参数、环境变量、子目录 |
| `%install` | 安装目标、额外文件、权限 |
| `%check` | 上游测试是否可跑、是否需要额外数据 |
| `Patch*` | 发行版补丁；判断是上游缺陷还是发行版特有 |
| 子包拆分 | 头文件、运行库、开发包分别装什么 |

### 4.3 判断是否照搬

- PHP 自己的 `ext/<名字>/config.m4` 是选项和依赖检查的第一来源；Fedora spec 只作
  旁证。
- 发行版为打包做的路径/权限/文档处理不照搬；只搬影响产物正确性的参数。
- 发行版补丁先看是否已进上游版本；已进的不重复打。
- 发行版为了同时构建静态/动态、拆分包而加的开关，不自动变成 phprt 的 feature。

## 5. 第一项：intl

### 5.1 PHP 侧事实

按 `php-8.6.0` 源码核对：

- `ext/intl/config.m4` 用 `PHP_ARG_ENABLE([intl], ...)`，选项是 `--enable-intl`。
- 依赖检查是 `PHP_SETUP_ICU`，在 `build/php.m4`：

```m4
PKG_CHECK_MODULES([ICU], [icu-uc >= 57.1 icu-i18n])
```

- `icu-uc >= 74` 时 intl 用 C++17，否则 C++11；PHP 8.6 配 ICU 79 会走 C++17。
- `PHP_NEW_EXTENSION([intl], ..., [$ext_shared], ..., [cxx])`，支持 static 和
  shared；`PHP_REQUIRE_CXX()` 会加 `-lstdc++`，静态编入时由 PHP 链接。
- 只额外依赖 `date` 扩展（`PHP_ADD_EXTENSION_DEP(intl, date)`），date 已在基础
  构建里。

产品现在把 `intl` 放进 `BUILTIN_DISABLE`（`--disable-intl`）；选中 static 时
跳过这个关闭参数，改用组件 recipe 的 `--enable-intl`。

### 5.2 ICU 版本与来源

8.6 默认选择 ICU 79.1（2026-10-22 发布，当前稳定版）：

```text
https://github.com/unicode-org/icu/releases/download/release-79.1/icu4c-79.1-sources.tgz
sha256 = 06fa63ecb521048f8082f12ad988f6b678d90cbd88aafce24cbc94902b191d99
```

说明：

- Fedora 43 的 `icu` 是 77.1；宿主也装的是 77.1。phprt 不依赖宿主 ICU，避免
  “本机能编、换机器版本不同”的问题。
- ICU 79.1 满足 PHP 要求的 `icu-uc >= 57.1`。
- 不用 ICU 的 binary release（`Fedora_Linux...tgz`），源码构建才能进 phprt 的
  依赖树和 rpath。
- 同时保留 78.3 作为替代线（`release-78.3` / `icu4c-78.3-sources.tgz`），
  用来实测 `--dep icu=78.3` 真的换线；78.3 和 79.1 都满足 `icu-uc >= 74`，
  intl 都走 C++17。
- 77.1 不作为 catalog 线：它的 tag 是 `release-77-1`、资产名是
  `icu4c-77_1-src.tgz`，版本号里带连字符或下划线，`recipes/upstream/icu.star`
  的版本正则没法规范化成 `77.1`；等有老系列需求时再单独处理。

### 5.3 ICU 构建事实

源码包结构：

```text
icu/
  source/
    configure
    ...
```

**顶层没有 `configure`**，构建目录在 `source/`。解压器会把压缩包唯一的顶层目录
（`icu/`）提上来，所以 `unpack` 就是源码根，`source/` 在它下面；第一版在
recipe 里用 `cd source`，不扩核心的 `source_path` 字段。

Fedora `icu.spec` 的关键做法：

```text
pushd source
autoconf
CFLAGS='%optflags -fno-strict-aliasing'
CXXFLAGS='%optflags -fno-strict-aliasing'
OPTIONS='--with-data-packaging=library --disable-samples'
%configure $OPTIONS
make
make install -C source
```

要点：

- `--with-data-packaging=library`：数据打进 `libicudata.so`，不需要额外数据目录，
  也不会因为找不到 `icudt*.dat` 在运行时失败。
- 不要加 `--disable-renaming`。Fedora 注释明确说会带来符号混乱；ICU 默认的版本化
  符号由 pkg-config 和头文件处理。
- ICU 默认 `shared=yes`、`static=no`，不需要额外写 `--disable-static`。
- `--disable-samples --disable-tests` 可以少编示例和测试；Fedora 不关测试是因为它
  要跑 `make check`，phprt 不需要。
- `autoconf` 只有 Fedora 打了 `configure.ac` 补丁才需要；ICU 官方 release 包自带
  `configure`，phprt 不需要 autoconf。
- 工具：`gcc` / `g++` / `make` / `sh`。Fedora 的 `doxygen`、`python3` 只用于文档和
  测试；关闭 samples/tests 后不进入构建。

产物（安装前缀下）：

```text
lib/libicuuc.so
lib/libicui18n.so
lib/libicudata.so
lib/libicuio.so
lib/libicutu.so
```

PHP 只需要 `icu-uc` 和 `icu-i18n`；`icuio` / `icutu` 是 ICU 自身构建产物，保留不影响。
实际安装的 `.so` 文件名和符号链接见 `recipes/dep/icu.star` 的 `artifacts`。

### 5.4 dep recipe 形态

已落地为 `recipes/dep/icu.star`。因为 dep 不支持源码子目录，第一版用 shell 进入
`source/`：

```python
def target(ctx):
    self = ctx["self"]
    return dep(
        name = "icu",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        configure = [
            "sh", "-c",
            "cd source && exec ./configure " +
            "--prefix={prefix} " +
            "--with-data-packaging=library " +
            "--disable-samples " +
            "--disable-tests",
        ],
        make = [
            "cd source && make",
            "cd source && make install",
        ],
        artifacts = [
            "lib/libicuuc.so",
            "lib/libicui18n.so",
            "lib/libicudata.so",
        ],
        desc = "ICU 库，供 PHP intl 扩展链接；数据打进 libicudata.so",
    )
```

已确认：

- `{prefix}` 在 `sh -c` 字符串里能正确展开；
- `cd source && make` 能吃到 phprt 注入的 `MAKEFLAGS=-jN`；
- 构建签名包含 `configure` / `make` 的完整命令。

如果后续还有依赖需要子目录构建，再考虑给 `dep` 增加统一的 `source_path` 字段；
当前只有 ICU 一个案例，先不扩核心。

### 5.5 component recipe 形态

已落地为 `recipes/components/php/intl.star`：

```python
# icu 和扩展不同名，用 PRODUCT_DEP_LINES 按 PHP 系列列出允许的 ICU 线。
PRODUCT_DEP_LINES = {
    "7.4": {"icu": ["73.2"]},
    "8.0": {"icu": ["73.2"]},
    "8.1": {"icu": ["77.1"]},
    "8.2": {"icu": ["77.1"]},
    "8.3": {"icu": ["77.1"]},
    "8.4": {"icu": ["77.1"]},
    "8.5": {"icu": ["77.1"]},
    "8.6": {"icu": ["78.3", "79.1"]},
}


def target(ctx):
    builtin = ctx["is_bundled"]
    self = ctx["self"]

    return component(
        product = "php",
        name = "intl",
        modules = ["intl"],
        modes = ["static", "shared"],
        needs = ["icu"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-intl"],
        version = ctx["product_version"] if builtin else self["version"],
        url = "" if builtin else self["url"],
        sha256 = "" if builtin else self["sha256"],
        source_path = "ext/intl",
        ini = "20-intl.ini",
        desc = "PHP intl 扩展，依赖 ICU；支持静态编入和 shared",
    )
```

产品、bundle、catalog 的改动：

- `recipes/catalog.toml` 增加 `[icu]` 的 `"73.2"` / `"77.1"` / `"78.3"` / `"79.1"`；
- `recipes/upstream/icu.star` 新增（git info/refs 列 tag + release 资产模板，
  只能覆盖点号形式；73.2 / 77.1 手工维护）；
- `recipes/dep/icu.star` 新增；
- `recipes/components/php/intl.star` 新增；
- `recipes/products/php/8.6.star` 的 `BUILTIN_DISABLE` 增加
  `"intl": "--disable-intl"`；7.4 ~ 8.5 不加，见下；
- `recipes/bundles/php/7.4.toml` ~ `8.6.toml` 的 `[deps]` 增加 `icu` 默认线；
- **不**把 `intl` 放进 `[default_components]`，保持“显式添加”的行为。

各系列的 ICU 线和依据：

| PHP | ICU | 依据 |
| --- | --- | --- |
| 7.4 / 8.0 | 73.2 | intl 的 `config.m4` 强制 `-std=c++11`；ICU 74 起头文件要求 C++17，这两条线编不过 74+。73.2 是最后一条 C++11 线。 |
| 8.1 ~ 8.5 | 77.1 | intl 在 ICU >= 74 时自动切到 `-std=gnu++17`（PHP 8.1.22 起）；77.1 是当前主流稳定线。 |
| 8.6 | 78.3 / 79.1 | 79.1 当前稳定；78.3 作为替代线，用来验证 `--dep` 选线。 |

更老的线（63.1 / 67.1 一类）不迁就：虽然能配老发行版的 PHP 7.4 / 8.0，
但已经在主流栈里退场，不作为支持线；如果某系列连上表这条都编不过，
就放弃 `intl` 对该系列的支持，并把原因写在这里。

7.4 ~ 8.5 的产品 recipe 不加 `--disable-intl`：PHP 默认不编 intl，
不加也能保证“未选中时不存在”，而加进 `BUILTIN_DISABLE` 会改产品签名，
让已有安装树在第一次 `add` 时无谓重编 PHP。8.6 是在建树前就加好的，
保留现状。

验证状态：

- 8.5 / 8.6：`phprt add intl=mode:shared` + `ext/intl/tests` 实跑（`.phprt`）；
- 7.4 / 8.0 / 8.1：复用早先编好的树（`/home/z/phprt-mv-ci`，不再 install）
  做 shared + `ext/intl/tests`；7.4 / 8.0 各有 10 / 9 个用例因 CLDR 42 的
  日期格式变化失败，构建和运行时正常；
- 8.2 / 8.3 / 8.4：用 `install php@<系列> 'intl=mode:shared' --dep icu=77.1`
  在 `.phprt` 建最小树（PHP + ICU + intl），shared + `ext/intl/tests` 实跑。

### 5.6 static / shared 行为

- 默认 `static`：`add php@8.6 'intl=mode:static'` 后产品 configure 追加
  `--enable-intl`，`intl` 编进 `bin/php`；`php -n -m` 也能看到 `intl`。
- `shared`：`add php@8.6 'intl=mode:shared'` 时，产品 configure 使用
  `--disable-intl`，扩展走 phpize 生成 `intl.so` 和 `etc/conf.d/20-intl.ini`；
  `php -m` 有、`php -n -m` 没有。
- `BUILTIN_DISABLE` 的 `--disable-intl` 只在 shared 或未选中时生效；static fold
  时会被跳过，避免和组件的 `--enable-intl` 冲突。

### 5.7 多版本测试（intl）

脚本：`tests/ci/history/20261129-1830-intl/test.sh`；记录：同目录 `note.md`。
只在仓库自己的 `.phprt` 下跑，不 install、不新建安装根：

1. 8 个系列各跑 plan（秒级）：默认、`intl=mode:shared`、`intl=mode:static`、
   非法 ICU 线；配置 / 选线 / flag 错误在编译前暴露。
2. 已有 PHP 树的系列：`add intl=mode:shared --dep icu=<线>`，
   跑扩展源码里的 `ext/intl/tests`（8.x 的 `--EXTENSIONS--` 由 run-tests 处理），
   再 `remove`；shared 不重编 PHP。
3. 没有树的系列：只过 plan，记入待测；不 install、不编译。

每一步写 `target/ci-intl-matrix/<系列>.<步骤>` 标记，中途失败重跑会跳过已完成
的部分。static 的 add/remove 不在这里跑：记到同目录 `static-todo.md`，等一次
开发多个 static 扩展时合并成一次 PHP 构建再测。

2026-11-29 的实际覆盖：7.4 ~ 8.6 全部做了 shared + `ext/intl/tests` + remove；
8.5 / 8.6 用已有树，8.2 ~ 8.4 建最小树，7.4 / 8.0 / 8.1 复用早先编好的树。
8.6 的 static / shared（78.3 / 79.1）另有一次完整验收，见同目录记录。

### 5.8 风险与待实测

| 风险 | 处理 |
| --- | --- |
| ICU 79.1 在 PHP 8.6 上编译失败 | 先单独编 ICU，再编 intl；失败时查 `PHP_SETUP_ICU` 和 ICU 头文件 |
| 宿主 ICU 77.1 被误用 | 构建环境把依赖前缀放在 `PKG_CONFIG_PATH` 最前；`INTL_ICU_VERSION` 必须等于选中的线 |
| 数据打包方式不对 | 固定 `--with-data-packaging=library`；运行时检查 `IntlDateFormatter` 不报数据缺失 |
| 静态 intl 链接失败 | `PHP_REQUIRE_CXX` 应加 `-lstdc++`；检查 `php -n -m` 和 `ldd bin/php` |
| `.so` 符号链接名不稳定 | 以实际安装结果调整 artifact；必要时用 `lib/libicuuc.so.79` |
| 构建时间长 | ICU + PHP 两次构建；一次性脚本用两个临时根，失败保留日志 |
| shared 的 ini 写错 | intl 是普通扩展，用 `extension=intl.so`，不要用 `zend_extension` |

### 5.9 验收命令

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

cargo run -- plan php@8.6 --component 'intl=mode:static' --dep icu=79.1
cargo run -- audit php@8.6
tests/ci/history/20261129-1830-intl/test.sh   # 这次的一次性脚本，不是固定入口
```

## 6. 后续扩展初步分析

只列依赖和特殊点，版本线、feature 和 CI 在轮到该项时再定。

| 扩展 | 依赖 / 特殊点 | 预估风险 |
| --- | --- | --- |
| `gmp` | 新增 `gmp` dep；`--with-gmp`，pkg-config `gmp >= 4.2` | 低；GMP 用 autotools，产物 `libgmp.so` |
| `soap` | 依赖已有 `libxml`；`--enable-soap` | 低；内置、支持 shared |
| `pgsql` | 新增 `libpq` dep；`--with-pgsql`，pkg-config `libpq >= 10.0` | 中；要决定 libpq 是单独构建还是从 PostgreSQL 源码取子目录 |
| `pdo_pgsql` | 同 `libpq`，另需 PDO 已启用 | 中；和 pgsql 共用依赖，适合连续做 |
| `ldap` | 新增 OpenLDAP dep；`--with-ldap`，pkg-config `lber ldap` | 高；OpenLDAP 构建参数多，SASL 是独立 feature |
| `bcmath` | 无依赖；已静态编入 | 低；是否改成组件事项见 §9 |
| `exif` | 无依赖；已静态编入 | 低；同上 |
| `opcache` | 无依赖；7.4~8.4 强制 shared、8.5 起强制 static | 已接入；无外部依赖，但 8.5 起不能关闭 |
| `mongodb` | 先确认 PECL 包是否自带 libmongoc/libbson | 中高；依赖来源和 PHP 8.6 兼容性 |
| `pcov` | 无外部依赖 | 低；先确认 PHP 8.6 可编 |
| `memcache` | 无外部依赖 | 中；老扩展，PHP 8.6 兼容性待实测 |
| `mailparse` | 无外部依赖 | 低；先确认 PHP 8.6 可编 |
| `ast` | 无外部依赖 | 低；先确认 PHP 8.6 可编 |
| `grpc` | gRPC core / protobuf / abseil / c-ares / OpenSSL / zlib，构建重 | 高；放最后 |

上表的依赖版本不预设共用。按 §3.3.1 判断：OpenSSL / libxml2 / ICU 这类按 PHP 系列
分线；只有像 `libffi` 这种 soname 和消费者 API 都稳定、且实测过的，才共用一条线。
“候选版本能编”不是共用依据。

建议顺序：

```text
intl
  -> gmp
  -> soap
  -> pgsql + pdo_pgsql
  -> ldap
  -> pcov / ast / mailparse / memcache
  -> mongodb
  -> grpc
```

PIE `Supported` 列表的批量筛选和批量开发流程单独见
[PHP-EXTENSIONS-PIE.md](PHP-EXTENSIONS-PIE.md)。

## 7. 每项完成后的回写规则

每完成一个扩展，在 §8 追加一条记录，字段固定：

```text
扩展：
现象：
根因：
新约束：
落点（文档 / recipe / 代码 / 测试）：
```

只有能复用的约束才升级为规则：

- 影响所有扩展的写法 -> 更新 `docs/ADD-RECIPE.md` 或 `docs/CONTRACT.md`；
- 只影响某个依赖的构建细节 -> 留在本文档 §8；
- 能用测试守住的 -> 加到对应的 `tests/local-ci-*.sh` 或 Rust 单测。

## 8. 已收经验

初始观察（intl 实跑前的判断，现有结论见 8.1）：

- `ldap` 是 PHP 内置扩展，不是 PECL；用户清单里的分类需要纠正。
- `bcmath`、`exif` 已经存在，不需要“新增才能用”。`opcache` 已改成 8 个系列的默认
  组件：7.4~8.4 由 phprt 用 shared 构建并通过 `zend_extension` 加载，8.5 起上游强制
  静态编入、总是加载。
- `opcache` 的 `config.m4` 在 7.4~8.4 写死 `ext_shared=yes`，只能 shared；8.5 起
  删除 `--enable-opcache/--disable-opcache`，`PHP_NEW_EXTENSION(..., [no], ...)`
  强制 static，不再生成 `opcache.so`。
- ICU release 包的构建目录在 `icu/source`，当前 `dep` 没有源码子目录字段；第一版
  在 recipe 里 `cd`，不扩核心。
- ICU 构建不需要 `--disable-renaming`；数据打包用 `--with-data-packaging=library`。
- PECL 扩展在 PHP 8.6 上可能因 `XtOffsetOf` / `zval_dtor` 等 API 变化编不过；
  每个都要实测，不能只看 PECL 版本号。
- 依赖版本不是越新越好：7.4 / 8.0 的 OpenSSL / libxml2 / libcurl 已经按系列分线，
  只有 zlib / libffi / oniguruma / sqlite 这类才共用。新增扩展先用 §3.3.1 判断，
  不能因为候选版本能编就套到所有系列。
- 开发期测试不追求全矩阵：先 8.6，再 8.5 / 8.1 / 8.0 / 7.4；8.2 / 8.3 / 8.4 只在
  出现系列边界问题时补测。一次性脚本可以合并扩展、共用构建缓存。
- 固定测试脚本会变成下一个 agent 的“完成标准”：它会以脚本通过为结束，而不是继续
  找扩展的问题。开发期测试放 `tests/ci/history/<时间>-<主题>/`，脚本和一句话记录
  只作参考，不是必须遵循的模板。
- 测试脚本是实验工具，不是正式 CI：允许跳过、允许硬编码、允许只跑一个组合；稳定后
  再把 8.6 的最小场景收敛成 `tests/local-ci.sh` 或固定回归。

### 8.1 intl 实跑记录

```text
扩展：intl（PHP 内置，依赖 ICU）
现象：
  - ICU 源码包顶层目录 icu/ 会被解压器提上来，构建目录实际是 source/，
    不是 icu/source；
  - ICU 77.1 的 release tag / 资产名用连字符和下划线，upstream 版本正则
    无法规范化成 77.1；
  - starlark 不支持相邻字符串自动拼接，多行 configure 命令要用 + 连接；
  - 静态 intl 让 php-fpm 直接链到 ICU，但 php-fpm 原来没有安装树内的 rpath，
    RUNPATH 里的绝对依赖目录只覆盖直接依赖，ICU 的传递依赖 libicudata 找不到。
根因：
  - 解压器统一把唯一顶层目录提上来，dep 的 cwd 就是源码根；
  - ICU 在 78 前后换过 tag/资产命名规则；
  - recipe 用的是 starlark，不是 Python。
新约束：
  - 需要子目录构建的 dep，在 recipe 里 cd 子目录时要按“提上来之后的”路径写；
  - catalog 只收 upstream 契约能规范化的 ICU 线（当前是 78.3 / 79.1）；
  - 多行命令用字符串 + 拼接；
  - PHP 的 fpm 产物也要按安装树的 lib/phprt 设 rpath（profile 的 `sbin/*`），
    不能依赖 configure 写死的绝对依赖目录，否则传递依赖在 verify / 搬树后失效。
落点：
  - recipes/dep/icu.star、recipes/components/php/intl.star、
    recipes/upstream/icu.star、recipes/catalog.toml、bundles/php/8.6.toml、
    products/php/8.6.star、products/php/_profile.star（sbin/* rpath）；
  - docs/manual/USER.md、docs/design/PRODUCT.md 同步 rpath 表；
  - 测试：tests/ci/history/20261129-1830-intl/。
```

### 8.2 ast 接入记录

```text
扩展：ast（nikic/php-ast 1.1.4，PIE 包 nikic/php-ast）
现象：
  - PIE 元数据只有 php >=7.2 和扩展名，没有 configure 选项；源码 config.m4 实际
    只有 --enable-ast；
  - Packagist dist 是 GitHub zipball 且 shasum 为空，不能直接当作 catalog；
  - GitHub tag 归档会 302 到 codeload，catalog 写稳定 tag 地址。
根因：
  - PIE/Composer 元数据只用于发现和筛选版本，下载地址、校验和和构建参数仍要按
    phprt 规则从上游确认；
  - ast 1.1.4 的上游 release note 明确增加 PHP 8.6 支持。
新约束：
  - 外部扩展的 upstream 可用 GitHub git refs；tag 正则排除带 ^{} 的 peeled ref；
  - 扩展源码无外部依赖时仍要写 tools = autoconf（phpize 需要）。
落点：
  - packages/components/php/ast/（package.toml、source.toml、ast.star）；
  - bundles/product/php/php@*.toml 与 php-zts-embed@8.6.toml；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md；
  - 测试：tests/ci/history/20261219-2058-common-extensions/。
```

### 8.3 mailparse / pcov / ds 批量接入记录

```text
扩展：mailparse 3.2.2、pcov 1.0.12、ds 2.0.0（PIE 包 pecl/mailparse、pecl/pcov、php-ds/ext-ds）
现象：
  - mailparse 3.2.2 编译通过，7.4～8.6 共用 3.2 线；
  - pcov 1.0.12 在 PHP 8.6 上因 INI_STR 返回 zend_string* 后与 char* 不兼容失败，
    7.4～8.5 可用；
  - ds 2.0.0 在 PHP 8.6 上因 XtOffsetOf 被删除失败，8.2～8.5 可用；
  - PECL 下载大小写敏感：LZF 大包实际地址是 /get/LZF-1.7.1.tgz；
  - 上游源码与 PIE 元数据均不声明真实依赖，仍需按源码 config.m4 处置选项；
  - 统一用一个测试脚本遍历各系列可用的扩展组合，避免逐个手工验证。
新约束：
  - 不在 LINES / compat 中声明实测失败的 PHP 系列；等待上游支持后再补；
  - 批量接入时先按 PIE 元数据筛版本，再按源码和编译器报错收敛系列范围。
落点：
  - packages/components/php/{mailparse,pcov,ds}/；
  - bundles/product/php/php@*.toml；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md；
  - 测试：tests/ci/history/20261219-2058-common-extensions/。
```

### 8.4 AMQP 2.3 / MongoDB / OpenTelemetry 接入记录

```text
扩展：amqp 2.3.0、mongodb 2.6.0、opentelemetry 1.5.0
现象：
  - amqp 2.3.0 支持 PHP 8.6，升级默认线到 2.3；
  - mongodb 2.6.0 源码包自带 libbson / libmongoc；默认探宿主 SSL / SASL /
    Snappy / Zstd 会受宿主库影响，recipe 显式指定树内 OpenSSL / zlib，关闭其余；
  - opentelemetry 1.5.0 的 PECL 包根目录就是扩展源码，config.m4 里 --with-opentelemetry
    是注释模板，实际开关是 --enable-opentelemetry，audit 需要把前者记 ignored；
  - MongoDB 的 crypto-system-profile 选项在 included m4 里，audit 不识别，不能在
    ignored 里写它。
新约束：
  - 源码包自带库的扩展按 bundled 路径构建，只把真正需要的树内依赖写进 needs；
  - audit 的选项来源按实际 config.m4 解析结果处置，不按 PIE 元数据猜。
落点：
  - packages/components/php/{amqp,mongodb,opentelemetry}/；
  - bundles/product/php/php@*.toml 与 php-zts-embed@8.6.toml；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md；
  - 测试：tests/ci/history/20261219-2130-priority-exts/。
```

### 8.5 parallel / 组件线程模型约束接入记录

```text
扩展：parallel 1.2.16（PECL）
现象：
  - config.m4 要求 PHP >= 8.0 且 PHP_THREAD_SAFETY != no；NTS 下 configure 才会失败，
    不应等到编译阶段；
  - nginx 的 lua-nginx-module 已有组件约束 constraints = [conflicts(...)]，用于
    禁止父产品的链接选择；线程模型限制复用同一机制最一致。
根因：
  - 组件能力限制需要能在求解/计划阶段阻断，而不是靠构建失败；
  - 旧 docs/plan/THREAD-SAFETY.md 的 thread_safety_support 字段方案未落地，改为
    constraints 的第二种 fact。
新约束：
  - ConstraintFact 增加 thread_safety，与 dep/variant 互斥；值必须在产品
    domain.thread_safety.support 里；registry 组装期校验；
  - 线程模型约束在 plan::resolve 的最终依赖图形成后、构建前校验，命中报
    error[<id>]；只校验不改写，remove 时组件已从选择中移除，仍可清理；
  - plan 的 constraints 段和 JSON 增加 thread_safety 字段与 only 剩余取值。
落点：
  - src/recipe.rs、src/variant.rs、src/plan.rs、src/render.rs、packages/defs.star；
  - packages/components/php/parallel/；
  - bundles/product/php/php@8.0~8.6.toml 与 php-zts-embed@8.6.toml；
  - docs/manual/PHP.md、docs/manual/USER.md、docs/design/CONTRACT.md、
    docs/design/DOMAIN.md、docs/design/PHP-8.6-EXTENSIONS.md、docs/plan/THREAD-SAFETY.md；
  - 测试：tests/ci/history/20261219-2145-parallel-zts/。
```

### 8.6 内置扩展 gmp / tidy / pgsql / pdo_pgsql / readline 接入记录

```text
扩展：gmp（GNU MP 6.3.0）、tidy（tidy-html5 5.8.0）、pgsql / pdo_pgsql（libpq 18.7）、
      readline（libedit 3.1-20240808 + ncurses 6.5）
现象：
  - gmp configure 的 K&R 兼容测试在 GCC 15 默认 gnu23 下报 too many arguments，
    需要 CFLAGS=-O2 -std=gnu17；
  - tidy 的 CMakeLists 要求 < 3.5，CMake 4 默认拒绝，需要
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5；上游 BUILD_SHARED_LIB 控制共享库；
  - PostgreSQL 18.7 只编 libpq 时，静态 libpq.a 引用 libpgcommon / libpgport
    符号，旧 PHP 7.4~8.3 只认 pg_config；PHP 源码还需要 postgres_ext.h、
    pg_config.h 和 libpq/libpq-fs.h；
  - pdo_pgsql 8.4+ 源码包里的 pgsql_sql_parser.c 与 .re 同秒时间戳，在 phpize
    副本里 .re 略新会触发空的 $(RE2C) 命令；
  - readline 扩展可以复用已有 libedit（--with-libedit），无需再引 GNU readline。
根因：
  - 构建工具链和上游脚本的年代差异；libpq 的 Makefile 只承诺编库，安装头文件
    和 pg_config 需要驱动自己的命令补齐；只做 libpq 子目录构建时也要处理它
    对 pgcommon / pgport 的静态引用。
新约束：
  - 依赖库的旧式 C 兼容性测试统一在 recipe 里退回 gnu17（与 ncurses 一致）；
  - 旧版仅认 pg_config 的扩展，dep 前缀必须提供可执行的 pg_config；静态库若
    引用内部归档，安装时合并成自包含 .a；
  - PHP 扩展源码目录时间戳可能被复制器扰动；需要生成器但 phpize 不设置变量时，
    用组件 prepare 刷新已生成文件；
  - 五个内置扩展默认关闭，不写 BUILTIN_DISABLE，保持产品默认签名；bundle 只
    加 [deps] 默认线，不写进 [default_components]，用 --component / add 选择。
落点：
  - packages/dep/{gmp,tidy,libpq}/；
  - packages/product/php-{7.4,8.0,8.1,8.2,8.3,8.4,8.5,8.6}/ext/{gmp,tidy,pgsql,pdo_pgsql,readline}.star
    与各 package.toml；
  - bundles/product/php/php@7.4~8.6.toml 与 php-zts-embed@8.6.toml 的 [deps]；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md；
  - 测试：tests/ci/history/20261219-2210-php-builtins/。
```

### 8.7 内置扩展 bz2 / ldap / ftp / soap / snmp / xsl 接入记录

```text
扩展：bz2（bzip2 1.0.8）、ldap（OpenLDAP 2.6.16，无 SASL）、ftp（无外部依赖）、
      soap（libxml2 2.11/2.15）、snmp（Net-SNMP 5.9.5.2）、xsl（libxslt 1.1.43，
      并新增前置 dom 组件）
现象：
  - libxslt 1.1.45 的 configure.ac 要求 libxml2 >= 2.15.1；PHP 7.4/8.0 的
    libxml2 固定在 2.11，不能用 1.1.45；1.1.43 同时编过 libxml2 2.11 和 2.15；
  - net-snmp 在源码树内构建时默认生成 Perl 模块并执行 perlinstall；安装到宿主
    /usr/local 的 Perl 目录失败；必须显式 --without-perl-modules；
  - net-snmp 的 installheaders 对缺失的 snmpIPBaseDomain.h 会打印 cannot stat，
    但 make 继续完成；不是致命错误；
  - net-snmp 的顶层 install 在 MAKEFLAGS=-j 下会并行执行 installsubdirs /
    installlibs，且 install 阶段会 relink agent；并行时 libnetsnmpmibs 抢在
    libnetsnmpagent.so 生成前链接，报 cannot find ./.libs/libnetsnmpagent.so。
    recipe 的安装命令改为 make -j1 install；
  - net-snmp-config 直接返回带 OpenSSL 路径的 --netsnmp-libs / --external-libs，
    PHP 8.4+ 的 pkg-config 分支在显式传目录时不会走，统一用 --with-snmp=DIR；
  - ftp 的 SSL 选项名在 8.4 从 --with-openssl-dir 改成 --with-ftp-ssl；
  - xsl 在 7.4～8.3 的 configure 检查 DOM 必须启用，8.4+ 仍依赖 dom 扩展；
  - 7.4～8.3 的 ext/xsl/php_xsl.h 用相对路径 "../dom/xml_common.h" 引用 DOM 头；
    standalone 组件只复制 ext/xsl，xsl 组件的 prepare 把已安装的 DOM 头复制到
    构建目录的兄弟目录 ../dom；
  - PHP 8.5+ 的 dom 源码引用 ext/lexbor/lexbor 头文件，phpize 独立编译
    找不到，dom 组件在 8.5/8.6 只声明 static，7.4～8.4 支持 static/shared；
  - openldap 实际安装 liblber.so / liblber.a，PHP ldap 同时链接 lber 与 ldap，
    依赖 artifacts 需要包含 liblber 才能在树内运行时可用；
  - PHP ldap 的 config.m4 不读 libldap.pc 的 Libs.private，静态折叠（openldap
    用静态库、且产品未启用 openssl 扩展时）链接检查缺少 -lssl -lcrypto 失败；
    PHP_ADD_LIBRARY 会把 -lldap -llber 前置到 LIBS，因此 ldap 组件 env 预置
    LIBS=-lssl -lcrypto，让顺序变为 -lldap -llber ... -lssl -lcrypto。
根因：
  - 旧 PHP 系列绑定的 libxml2 线限制上游依赖上限；net-snmp 的 in-tree 构建和
    安装脚本默认行为与跨版本选项名变化；xsl 的 PHP 扩展依赖关系没有在 phprt
    的 needs 里表达（needs 只表达外部库），需要 dom 组件。
新约束：
  - libxslt 1.1 线固定 1.1.43，不追 1.1.45，直到 PHP 7.4/8.0 的 libxml2 线退役；
  - 源码树内构建 net-snmp 必须 --without-perl-modules --without-python-modules；
  - PHP 依赖另一个内置扩展（xsl -> dom）时，文档和测试方案必须同时选择两个组件；
  - libtool 依赖安装多个 .so/.a 时，artifacts 要列全运行时/静态链接需要的库。
落点：
  - packages/dep/{libxslt,net-snmp}/；
  - packages/dep/openldap/openldap.star（artifacts 增加 liblber）；
  - packages/product/php-7.4~8.6/ext/{bz2,ldap,ftp,soap,snmp,xsl,dom}.star
    与各 package.toml；
  - bundles/product/php/php@7.4~8.6.toml、php-zts-embed@8.6.toml 的 [deps]；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md；
  - 测试：tests/ci/history/20261219-2300-new-builtins/。
```

### 8.8 内置 XML 四件套与 PIE zstd / brotli 接入记录

```text
扩展：simplexml / xml / xmlreader / xmlwriter（PHP 内置，复用 libxml2）、
      zstd 0.19.1（PECL，依赖 libzstd 1.6.0）、brotli 0.21.1（PECL，依赖 libbrotli 1.2.1）
现象：
  - 内置 XML 四件套原先只在 package.toml/BUILTIN_DISABLE 有名字，没有 ext recipe，
    默认被 --disable-* 关闭；补上 recipe 后 static fold 和 shared（phpize）都能用，
    需要已有 libxml 组件和 libxml2 依赖线（7.4/8.0 用 2.11，其余 2.15）；
  - xml 的 config.m4 还有 --with-expat，统一走 libxml2，记 ignored；
  - zstd / brotli 源码包自带同名库拷贝；配方显式 --with-libzstd /
    --with-libbrotli 走树内 pkg-config 依赖，不编译自带拷贝；
  - 扩展名 zstd / brotli 与原有 dep 包同名，Package id / catalog 源码段和 bundle
    顶层/[deps] 会冲突；按 libprotobuf 先例把依赖包改名为 libzstd / libbrotli，
    同步更新 libcurl / libzip / libtiff / GreatSQL / nginx / FrankenPHP / 平台 bundle；
  - zstd 的 --enable-apcu / --enable-coverage 与 brotli 的 --enable-apcu 记 ignored；
  - zstd/brotli 只声明 shared，不使用 zend_extension（普通 extension=*.so）。
根因：
  - 内置扩展默认关闭事实在 BUILTIN_DISABLE，必须同时有 recipe 才能按组件打开；
  - 仓库的包、catalog 源码段和 bundle 顶层/[deps] 共享同一套名字，扩展和依赖
    同名会互相覆盖（libprotobuf 已有同一先例）。
新约束：
  - 新增外部扩展前先检查是否与已有 dep 槽同名；同名依赖用 lib<名> 包名，
    组件保留扩展名，bundle 顶层写扩展线、[deps] 写 lib<名> 线；
  - PIE 源码包自带库时优先显式使用树内 dep（pkg-config）并固定版本线；
  - 内置扩展新 recipe 保持默认不加入 [default_components]，bundle 只加 [deps] 线。
落点：
  - packages/product/php-7.4~8.6/ext/{simplexml,xml,xmlreader,xmlwriter}.star 与 package.toml；
  - packages/components/php/{zstd,brotli}/；
  - packages/dep/libzstd/、packages/dep/libbrotli/（由 dep/zstd、dep/brotli 改名）及
    libcurl / libzip / libtiff / GreatSQL / nginx / FrankenPHP 的依赖引用；
  - bundles/product/php/php@7.4~8.6.toml、php-full-ext@8.6.toml、php-zts-embed@8.6.toml、
    nginx / frankenphp / greatsql bundle 与 platform bundle；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md、docs/plan/PHP-EXTENSIONS-PIE.md；
  - 测试：tests/ci/history/20261220-1241-pie-batch1/。
```

### 8.9 static-php-cli 参考 C1 外部扩展接入记录

```text
扩展：inotify 3.0.1、dio 0.2.2/0.3.0、ev 1.1.5/1.3.1、excimer 1.2.8、
      deepclone 0.8.14、spx 0.4.22、xhprof 2.3.10
现象：
  - 7 个扩展均为无新增依赖的外部扩展，shared 构建；static-php-cli 的静态构建补丁
    （dio 头文件、excimer 去掉 -lphp、spx 静态 config 等）在实际 shared 路径不需要；
  - inotify 源码使用 Linux inotify 接口，recipe 必须限制 PLATFORM = linux；
  - dio 0.2.2 支持 PHP 7.x（php7/ 布局），0.3.0 要求 PHP >= 8.0（src/ 布局）；
    ev 1.1.5 支持 PHP 7.x，1.3.1 要求 PHP >= 8.0；两者按 7.4 与 8.0+ 分线；
  - deepclone 0.8.14 的 package.xml / composer.json 要求 PHP >= 8.2，不能写入
    7.4～8.1 的 compat 或 bundle；
  - spx 0.4.22 上游明确支持 PHP 5.4～8.5（< 8.6），8.6 选择必须拒绝，也不写入
    php-full-ext@8.6；依赖既有 zlib 依赖槽，configure 用 --with-zlib-dir={dep:zlib}；
  - xhprof PECL 压缩包的 config.m4 和源码在 extension/ 子目录，standalone phpize
    找不到根目录 config.m4；recipe 用幂等 prepare 把 extension/ 内容复制到根目录；
  - audit 解析 spx 上游选项时 --enable-spx-dev 因宏名大写 SPX-DEV 被跳过，不写入
    ignored；--with-spx-assets-dir 记 ignored；ev 的 --enable-ev-debug 记 ignored。
根因：
  - 旧版扩展与新版扩展的 PHP 版本边界不同，不能把单一线直接套到全部系列；
  - PECL/GitHub 源码布局差异需要最小幂等 prepare，而不是修改上游源码或搬运
    static-php-cli 的静态构建补丁。
新约束：
  - 外部扩展 compat 与 bundle 顶层线只写实测通过的系列；不兼容系列选择时报未知组件；
  - PECL 包源码在子目录时优先用幂等 prepare 复制到根目录；能用 configure 选项解决的
    不写 prepare；
  - 复用已有依赖槽（如 spx -> zlib）时在 recipe needs/configure 中显式声明路径，
    不新增重复依赖包；
  - 8.6 实测通过的外部扩展同步写入 php-full-ext@8.6 与 php-zts-embed@8.6 顶层线，
    spx 这类上游拒绝 8.6 的扩展不进入。
落点：
  - packages/components/php/{inotify,dio,ev,excimer,deepclone,spx,xhprof}/；
  - bundles/product/php/php@7.4~8.6.toml、php-full-ext@8.6.toml、php-zts-embed@8.6.toml；
  - tests/ci/php-ext-matrix.sh、tests/static_plan.rs、tests/php_{74,85,86}_package.rs；
  - docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md、docs/plan/PHP-EXTENSIONS-STATIC-PHP-CLI.md；
  - 测试：tests/ci/history/20261220-1333-ext-c1/。
```

### 8.10 G0 基线收口与外部扩展 static fold 记录

```text
批次：声明与默认线收口、opentelemetry 8.0 复核、29 个外部扩展 static/shared 双模式、
      依赖默认线复核
现象：
  - php@7.4 的 8 条外部扩展 compat 已含 7.4 但 bundle 顶层没写默认线，plan 靠单线
    回退；G0 补齐并加全系列一致性回归；
  - 外部扩展原先只声明 shared；phpize standalone 的产物清理、configure 检测工具
    （php-config / php_version.h）和头文件路径在 in-tree fold 下行为不同；
  - 4.8 / 5.1 的 swoole 默认 --enable-brotli=yes，找到 libbrotli 时 swoole.so 的
    DT_NEEDED 出现 libbrotlienc/dec，但 recipe 不声明 libbrotli（由 PHP 进程加载），
    运行时审计会报未声明闭包告警；6.x 的 auto 分支已关，不受影响；
  - spx prepare 把 PHP_ARG_ENABLE(SPX-DEV) 改成小写后，audit 能正确解析
    --enable-spx-dev，需要补 ignored 处置。
根因：
  - fold 外部组件缺产品侧 prepare / 源码复制 / buildconf 路径；
  - 审计白名单必须按组件版本线声明，不能写死在 ELF 检查里把所有版本一刀切跳过；
  - 上游 auto/yes 的默认探测会让产物出现未声明的可选库。
新约束：
  - 外部扩展支持 static fold 时 recipe 同时声明 static/shared 并由矩阵两条路径验证；
  - 组件可用 runtime_ignore（SONAME -> 理由）跳过“宿主进程加载、未声明闭包”的审计
    告警，只影响告警，复制 / ldd / RPATH 检查不变，且只在确有此行为的版本线写；
  - static fold 补丁必须幂等，prepare 后让 audit 重新核对选项处置。
落点：
  - packages/defs.star、src/{recipe,build,tools,marker}.rs、packages/product/php-*/；
  - packages/components/php/*/*.star、packages/dep/librdkafka/；
  - bundles/product/php/php@7.4.toml、tests/static_plan.rs、tests/ci/php-ext-matrix.sh；
  - docs/design/{CONTRACT,ADD-RECIPE,PRODUCT}.md、docs/manual/PHP.md；
  - 测试：tests/ci/history/20261220-1648-ext-g0/。
```

## 9. 待确认

1. 已定：`intl` 声明 PHP 7.4 ~ 8.6 全系列，每系列按 §5.5 的表选 ICU 线；
   8.6 默认 79.1，78.3 作为替代线。已有树的系列跑 shared 实测，
   没有树的系列只过 plan 并记入待测表。
2. 已定：`intl` 默认 `static`，和内置扩展一致；shared 用
   `intl=mode:shared` 显式选择。
3. 已定：`opcache` 改成可管理的默认组件，8 个系列都默认加入。
   - 7.4~8.4 默认 `shared`，用 `zend_extension=opcache.so` 加载；
     `--disable-default-component opcache` 能真正关闭。
   - 8.5/8.6 上游没有关闭参数、强制 static；组件只做默认登记，不能移除扩展。
   - `bcmath` / `exif` 仍由产品基础 `configure` 静态打开，不改组件。
4. 已定：`ldap` 第一版不包含 `--with-ldap-sasl`（需要额外构建 Cyrus SASL），
   recipe 里把该选项记 ignored；openldap 依赖按 `--without-cyrus-sasl` 构建。
5. 已定：intl 第一版在 recipe 里 `cd source`，不给 `dep` 增加 `source_path`；
   等出现第二个子目录构建的依赖再统一。
6. 后续顺序是否按 §6 的建议执行？
