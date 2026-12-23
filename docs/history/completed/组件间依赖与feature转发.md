# 组件间依赖与 feature 转发

状态：已完成（2026-12-23，本次工作区提交）。仅作历史；现行行为见
[design/CONTRACT.md](../../design/CONTRACT.md) §2.1 / §5、[design/FEATURES.md](../../design/FEATURES.md)§2 / §6、
[design/SOLVER.md](../../design/SOLVER.md)§4.1 / §5 / §6 / §7、[manual/USER.md](../../manual/USER.md)§3.3 / §5.5 / §6.1、
[manual/RECIPES.md](../../manual/RECIPES.md)§4。代码与本文冲突时以代码实际行为为准。

本文从 [对照 static-php-cli 的构建体系改进](<../../plan/对照-static-php-cli-的构建体系改进.md>)
的 P0-1 拆出，只覆盖“PHP 组件依赖另一个 PHP 组件”及由此带出的 feature / 参数转发。
落地后改 `src/recipe.rs`、求解/绑定、构建顺序、`render`、`plan` 与构建签名，并同步
第 6 节列出的现行文档。

## 1. 背景与问题

当前组件的 `needs` 只指向 dep 槽（第三方 C 库），feature 的 `needs` 也一样。
recipe 无法声明“这个 PHP 扩展依赖另一个 PHP 扩展组件”，而 PHP 扩展之间存在三类
组件依赖：

- **模块加载硬依赖**：上游用 `ZEND_MOD_REQUIRED("name")` 声明，缺了对应模块时
  PHP 加载共享扩展会失败；静态编入时则会在构建或注册阶段缺模块 / 头文件 / 符号。
- **configure / 头文件依赖**：上游 `config.m4` 用 `PHP_ADD_EXTENSION_DEP()` 或
  直接查找另一个扩展的头文件、符号，通常与模块依赖同时出现。
- **可选 / 条件集成**：上游用 `ZEND_MOD_OPTIONAL()`，或探测到另一个扩展时才启用
  集成；这种不应强制带入依赖组件。

现有的 feature 转发（`dep_configure` 与 bundle 的组件 `deps`、CLI 的 `dep:NAME[feature]`）
只对 dep 槽有效。例如 `gd` 的 `jpeg` feature 通过 `needs = ["jpeg"]` 引入依赖库，
`gd=dep:jpeg[simd]` 把 `simd` 转发给 jpeg 库。本方案把这套能力扩展到组件之间。

默认 bundle 恰好默认选中了 `curl`、`session`、`pdo`、`libxml` 等组件，很多缺口
平时被掩盖；用户用 `--disable-default-component` 关掉这些默认组件，或选中
`xsl`、`soap` 这类非默认扩展时，问题才会暴露。

### 1.1 Swoole：C 库依赖与 PHP 组件依赖是两回事

以 `packages/components/php/swoole/swoole-6.2.star` 为例，现在的 `needs` 是：

```python
needs = ["libcurl", "openssl", "nghttp2"]
dep_configure = {"libcurl": ["--enable-swoole-curl"]}
configure = [
    "--enable-swoole",
    "--with-openssl-dir={dep:openssl}",
    "--with-nghttp2-dir={dep:nghttp2}",
]
```

- `libcurl` / `openssl` / `nghttp2` 是 dep 槽，分别提供 C 库 libcurl、
  libssl/libcrypto、libnghttp2；`--with-openssl-dir` 链接的是 **C OpenSSL 库**，
  不是 PHP 的 `openssl` 扩展；
- `--enable-swoole-curl` 会定义 `SW_USE_CURL`，Swoole 的 `swoole_deps[]` 因此包含
  `ZEND_MOD_REQUIRED("curl")`。这是对 **PHP `curl` 扩展组件** 的加载硬依赖，
  当前 recipe 没有声明；
- PHP `openssl` 扩展不是 Swoole 的加载硬依赖。Swoole 源码里只有
  `php_openssl_capture_peer_certs()` 调用 `openssl_x509_read()`，对应 stream context
  的 `capture_peer_cert` / `capture_peer_cert_chain` 功能，属于可选功能完整性，
  不应和 C OpenSSL 库混为一谈。

因此 P0-1 落地后 Swoole 6.2 应写成（6.0 同理；4.8 / 5.1 的 `needs` / configure
形式不同，但同样需要 PHP `curl` 组件）：

```python
needs = [
    "libcurl",            # C 库 dep 槽：--enable-swoole-curl 链接 libcurl
    "openssl",            # C 库 dep 槽：--with-openssl-dir={dep:openssl}
    "nghttp2",            # C 库 dep 槽：--with-nghttp2-dir={dep:nghttp2}
    component("curl"),    # PHP curl 扩展组件：SW_USE_CURL -> ZEND_MOD_REQUIRED("curl")
]
dep_configure = {"libcurl": ["--enable-swoole-curl"]}
configure = [
    "--enable-swoole",
    "--with-openssl-dir={dep:openssl}",
    "--with-nghttp2-dir={dep:nghttp2}",
]
```

Swoole 6.3 还暴露了多个会触发 PHP 扩展依赖的 feature：

```python
features = {
    "sockets": feature(
        needs = [component("sockets")],
        configure = ["--enable-sockets"],
        desc = "集成 PHP sockets 扩展的协程 hook",
    ),
    "mysqlnd": feature(
        configure = ["--enable-mysqlnd"],
        desc = "声明 mysqlnd 模块依赖（mysqlnd 由产品隐式编入，不是组件）",
    ),
    "sqlite": feature(
        needs = ["sqlite", component("pdo")],
        configure = ["--enable-swoole-sqlite"],
        desc = "协程 PDO SQLite",
    ),
    "pgsql": feature(
        needs = ["libpq", component("pdo")],
        configure = ["--enable-swoole-pgsql={dep:libpq}"],
        desc = "协程 PDO PostgreSQL",
    ),
    # nghttp2 / cares / brotli / zstd / iouring 只带 C 库 dep 槽；
    # ftp / ssh2 是与 PHP ftp / ssh2 扩展冲突，属于另一类约束。
}
```

`mysqlnd` 不是独立组件，不能写 `component("mysqlnd")`；Swoole 打开该 feature
只会在模块表里要求 `mysqlnd`，PHP 是否编入 mysqlnd 要由产品层保证，见 1.2。

### 1.2 同类问题清单（PHP 8.5 recipes 与上游源码核对）

以下按当前 PHP 8.5 / 8.5.14 源码和现有 recipe 版本核对；其他 PHP 系列接入时应
按同样的方法复核，不能只照抄 static-php-cli 的 `ext-*` 列表。

**硬依赖缺口：当前 recipe 未声明，相关组合会编译失败或加载失败**

| 组件 | 触发条件 | 应声明为组件依赖 | 说明与依据 |
| --- | --- | --- | --- |
| `swoole`（4.8～6.3） | 基础配置启用 `--enable-swoole-curl` | `curl` | C 库仍为 dep 槽 `libcurl` / `openssl` / `nghttp2`；`SW_USE_CURL` → `ZEND_MOD_REQUIRED("curl")` |
| `swoole` 6.3 `sockets` feature | `--enable-sockets` | `sockets` | `SW_SOCKETS` → `ZEND_MOD_REQUIRED("sockets")` |
| `swoole` 6.3 `mysqlnd` feature | `--enable-mysqlnd` | 无组件目标（`mysqlnd` 隐式） | `SW_USE_MYSQLND` → `ZEND_MOD_REQUIRED("mysqlnd")`；按现行契约 `mysqlnd` 不单独登记，产品需另行保证已随 MySQL 驱动隐式编入，不能写 `component("mysqlnd")` |
| `swoole` 6.3 `sqlite` feature | `--enable-swoole-sqlite` | `pdo` | C 库仍为 dep 槽 `sqlite`；`SW_USE_SQLITE` → `ZEND_MOD_REQUIRED("pdo")`，static 配置还要求 PDO 已启用 |
| `swoole` 6.3 `pgsql` feature | `--enable-swoole-pgsql` | `pdo` | C 库仍为 dep 槽 `libpq`；`SW_USE_PGSQL` → `ZEND_MOD_REQUIRED("pdo")`；Swoole 自带 pdo_pgsql 驱动副本 |
| `xml` / `dom` / `simplexml` / `xmlwriter` | 选中对应组件 | `libxml` | C 依赖 `libxml2` 仍为 dep 槽；上游 `ZEND_MOD_REQUIRED("libxml")`。`dom` 还依赖核心 `lexbor`，`simplexml` 还依赖核心 `spl`，核心组件无需写成组件目标 |
| `xsl` | 选中 `xsl` | `dom`、`libxml` | C 依赖 `libxslt` 仍为 dep 槽；上游 `ZEND_MOD_REQUIRED("libxml")` + `ZEND_MOD_REQUIRED("dom")`，不是只靠 `--with-xsl` |
| `xmlreader` | 选中 `xmlreader` | `libxml` | C 依赖 `libxml2` 仍为 dep 槽；上游 `ZEND_MOD_REQUIRED("libxml")`，`dom` 仅在 PHP 启用了 dom 时成为要求，见下方可选或条件集成表 |
| `soap` | 选中 `soap` | `libxml` | C 依赖 `libxml2` 仍为 dep 槽；上游 `ZEND_MOD_REQUIRED("libxml")`，`date` / `hash` 是核心；`session` 是可选集成 |
| `pdo_mysql` | 选中 `pdo_mysql` | `pdo` | 上游 `ZEND_MOD_REQUIRED("pdo")`；mysqlnd 模式另要求 `mysqlnd`，由 recipe 固定 `--with-pdo-mysql=mysqlnd` 随 PHP 隐式编入，不是组件目标 |
| `pdo_pgsql` | 选中 `pdo_pgsql` | `pdo` | C 依赖 `libpq` 仍为 dep 槽；上游模块依赖只有 `pdo` |
| `pdo_sqlite` | 选中 `pdo_sqlite` | `pdo` | C 依赖 `sqlite` 仍为 dep 槽；上游模块依赖只有 `pdo` |

`mysqli` 的模块依赖表另有 `mysqlnd`、`spl`；`spl` 是核心，`mysqlnd` 由 recipe 固定
的 `--with-mysqli=mysqlnd` 随 PHP 隐式编入，都不是可声明的组件目标。

`mysqlnd` 是这类核对中的共同例外：按现行契约它不单独登记为组件，启用 `mysqli` /
`pdo_mysql` 时由 PHP 隐式编入。因此 `mysqli`、`pdo_mysql` 不写
`component("mysqlnd")`；`pdo_mysql` 需要补的是 `pdo` 组件依赖，`mysqli` 无需新增
组件依赖。Swoole 6.3 的 `mysqlnd` feature 会在模块表要求 `mysqlnd`，不能靠本方案的
`component()` 自动带入，需要产品层另行保证 PHP 已编入 mysqlnd，否则该 feature 仍会
产出缺少模块的扩展；这属于产品级隐式模块前置，不在 P0-1 的组件依赖范围内。

**可选或条件集成：不应作为无条件硬依赖**

| 组件 | 能力 | 处理建议 |
| --- | --- | --- |
| `redis` | `--enable-redis-session` session 存储 | 做成 feature `session`（`needs = [component("session")]`、`configure = ["--enable-redis-session"]`）；当前 recipe 把参数固定写在 `configure` 里，等于强制产生 session 模块依赖，应迁入 feature，不写基础 `needs`；是否默认启用由 bundle 决定 |
| `memcached` | `--enable-memcached-session` session 存储 | 同上，对应 `--enable-memcached-session`；不写基础 `needs` |
| `redis` | `--enable-redis-igbinary` / `--enable-redis-msgpack` 序列化 | 用 feature 声明 `needs = [component("igbinary")]` / `[component("msgpack")]` 并带 configure；当前写在 `ignored` |
| `memcached` | igbinary / msgpack 序列化 | 同上，对应 `--enable-memcached-igbinary` / `--enable-memcached-msgpack`，当前写在 `ignored` |
| `igbinary`、`msgpack` | session 集成：`igbinary` 在 `HAVE_PHP_SESSION && !COMPILE_DL_SESSION` 时模块表要求 `session`；`msgpack` 检测到 session 时注册序列化器；检测到 APCu 头时注册 APCu 序列化器 | 没有 session / apcu 仍能加载，不写死为硬依赖；若同时选中 session，需要保证加载顺序（见 3.4） |
| `ev` | `ZEND_MOD_OPTIONAL("sockets")`，`PHP_ADD_EXTENSION_DEP(ev, sockets, true)` | 可选集成；static-php-cli 把 `ext-sockets` 当硬依赖，phprt 不应直接照搬 |
| `exif` | `ZEND_MOD_OPTIONAL("mbstring")`，`PHP_ADD_EXTENSION_DEP(exif, mbstring, true)` | 可选多字节解码，不强制 `mbstring` |
| `xmlreader` | `HAVE_DOM` 时 `ZEND_MOD_REQUIRED("dom")`；未启用 dom 时不要求 | 条件依赖：`dom` 已选中时构建顺序 / ini 顺序要保证；未选中时不能强制带出 dom |
| `simplexml` | `simplexml_import_dom()` 使用 DOM 对象，但模块依赖表不要求 dom | 可选功能集成，不强制组件依赖 |
| `soap` | `ZEND_MOD_OPTIONAL("session")` | 可选 session 持久化；不强制 `session` |
| `phar` | `ZEND_MOD_OPTIONAL("zlib")` / `bz2` / `openssl` | 可选压缩 / 签名能力，不强制对应组件 |
| `ftp` | FTP-SSL 跟随 PHP openssl 扩展隐式启用 | 可选能力，不强制 `openssl` 组件 |
| `swoole` | `capture_peer_cert` 路径调用 `openssl_x509_read()` | 可选 PHP `openssl` 功能完整性，不强制；C OpenSSL 仍由 dep 槽满足 |
| `brotli` / `zstd` 等 | 可选 APCu 序列化器 | 与 igbinary / msgpack 类似，不强制 `apcu` |

**不要误加为 PHP 组件依赖的条目**

static-php-cli 的 `ext-*` 依赖列表混有 C 库、打包布局和平台条件，phprt 已有 dep 槽
覆盖的不能重复变成组件依赖：

| 条目 | 实际情况 |
| --- | --- |
| `ssh2` 的 `ext-openssl` / `ext-zlib` | 是 libssh2 的 C 库依赖；phprt 的 `libssh2` dep recipe 已有 `needs = ["openssl", "zlib"]`，PHP `ssh2` 扩展没有这些模块硬依赖 |
| `spx` 的 `ext-zlib` | spx 直接链接 C zlib；recipe 已有 dep 槽 `needs = ["zlib"]`，不需要 PHP `zlib` 组件 |
| `xhprof` 的 `ext-ctype` | 源码用核心 PCRE 头文件和函数，不需要 `ctype` 组件 |
| `redis` 的 `zstd` / `lz4` 开关 | 需要的是 C 库 `libzstd` / `liblz4`，不是 PHP `zstd` / `lz4` 扩展组件；用普通 dep 槽 feature 即可 |
| `memcached` 的 `--with-zstd` | 同样只需要 C 库 `libzstd`；`--with-system-fastlz` 也是 C 库选择 |
| `pdo_sqlite` 的 `ext-sqlite3`、`pdo_pgsql` 的 `ext-pgsql`（static-php-cli 列表） | 上游 PHP 8.5 的模块依赖分别只有 `pdo`、`pdo`；C 库 sqlite / libpq 已由 dep 槽覆盖，不强制选 PHP `sqlite3` / `pgsql` 组件 |
| `dom` / `simplexml` / `xmlwriter` 的 `ext-xml`（static-php-cli builtin 列表） | PHP 8.5 上游模块依赖只有 `libxml`（以及 dom 的 `lexbor`、simplexml 的 `spl`）；首版按上游硬依赖修，不照搬多出的 `xml` 组件 |
| `openssl` / `gd` / `curl` 的 `ext-zlib`（static-php-cli 列表） | 多是 C zlib / 平台相关依赖，已由 dep 槽或平台处理；不是 PHP `zlib` 组件硬依赖 |

**尚未接入、后续接入时要检查的 PECL 候选**

static-php-cli 里还列有以下 `ext-*` 依赖，目前 phprt 没有对应组件 recipe，接入时
应按源码确认哪些是 PHP 组件硬依赖：

- `http` → `raphf`（硬依赖，已在 C2 计划中）；
- `event` → `openssl`；
- `uv` → `sockets`；
- `memcache` → `session`、`zlib`（需区分 session / zlib 的实际模块依赖与 C 库依赖）；
- `xlswriter` → `zlib`、`zip`；
- `yac` → `igbinary`；
- `mysqlnd_ed25519`、`mysqlnd_parsec` → `mysqlnd`（`mysqlnd` 不是独立组件，接入时由产品层保证隐式编入）；
- `pdo_sqlsrv` → `pdo`、`sqlsrv`。

这些只作为接入检查点，不在本次落地验收范围内。

## 2. 目标与非目标

目标：

- 组件 recipe 可以声明对另一个组件依赖，且依赖使用独立命名空间，不与 dep 槽混用；
- feature 可以声明组件依赖：只有选中该 feature 时依赖组件才进入方案；
- 组件可以把 feature 或 configure 参数转发给依赖组件，行为与现有 `dep_configure`
  对 dep 槽的转发一致；
- 组件依赖参与选择、求解、构建顺序、链接闭包、构建签名和 `phprt plan` 展示；
- 落地第 1.2 节列出的已有组件硬依赖，并支持已有组件的可选 feature：
  `swoole`、`redis`、`memcached`、XML 扩展栈、PDO 驱动，以及 C2 的 `http → raphf`。

非目标：

- 不把纯可选 / 条件集成一律变成硬依赖（见 1.2 的“可选或条件集成”表）；
- 不复制 static-php-cli 中混有 C 库 / 打包布局的 `ext-*` 条目；
- 不把 `mysqlnd` 登记为独立组件：按现行契约它随 `mysqli` / `pdo_mysql` 隐式编入；Swoole `mysqlnd` feature 的产品级前置另行处理；
- 不处理组件冲突（如 Swoole `ftp` / `ssh2` feature 与 PHP `ftp` / `ssh2` 组件的冲突）；
- 不改变 dep 槽、`dep_configure`、bundle `[component_options]` 现有写法的语义；
- 不新增构建模式，不改变 shared / static 变体、opt 存储、`build_id` 计算框架本身。

## 3. 设计草案

### 3.1 声明组件依赖

`needs` 和 `feature.needs` 增加组件目标写法，与 dep 槽的裸字符串分开。写法草案：

```python
needs = [
    "libcurl",            # dep 槽，保持现有写法
    component("curl"),    # 组件目标，独立命名空间
    component("raphf"),
]
```

- 组件目标校验目标存在、属于当前产品，并按 `package.toml` 的 `compat` 检查当前
  产品系列是否可用；不满足时在求解阶段报错，不拖到构建阶段；
- 组件名与 dep 槽同名时不自动猜测，裸名二义报错并提示写全名；
- 组件依赖必须无环，发现环时报错并列出环路径；
- 固定核心组件（如 `date`、`hash`、`json`、`lexbor`、`pcre`、`random`、
  `reflection`、`spl`、`standard`、`uri`）始终存在，不需要写成组件目标；
- 目标组件不存在或不在 `component_recipes` 中（例如 `mysqlnd` 这类仅由 PHP 隐式编入的模块）时按“目标不存在”报错，不把隐式模块当作组件目标。

### 3.2 feature 带组件依赖

feature 的 `needs` 接受组件目标；依赖只在 feature 选中时进入方案：

```python
features = {
    "session": feature(
        needs = [component("session")],
        configure = ["--enable-redis-session"],
        desc = "把 PHP session 保存到 Redis",
    ),
    "igbinary": feature(
        needs = [component("igbinary")],
        configure = ["--enable-redis-igbinary"],
        desc = "使用 igbinary 序列化",
    ),
    "msgpack": feature(
        needs = [component("msgpack")],
        configure = ["--enable-redis-msgpack"],
        desc = "使用 msgpack 序列化",
    ),
}
```

说明：

- `redis` / `memcached` 的 `session` / `igbinary` / `msgpack` 都是可选 feature，
  不写进组件基础 `needs`；只有选中对应 feature 时才把组件依赖并入方案并追加
  configure；
- 当前 recipe 的 `--enable-redis-session` / `--enable-memcached-session` 写在固定
  `configure` 里，会把 `session` 变成无条件模块依赖；这些参数应迁入 `session`
  feature。是否默认启用由 bundle `[component_options]` 决定；若要保留当前默认结果，
  可在 bundle 默认启用 `session`，用户仍可用 `feature:[-session]` 关闭并去掉依赖，但
  recipe 不能把参数写死在基础 `configure` 或基础 `needs` 里；
- `redis` 的 `--enable-redis-zstd` / `--enable-redis-lz4` 只需要 `needs = ["libzstd"]`
  / `["liblz4"]` 这类 dep 槽 feature，**不需要** PHP `zstd` / `lz4` 组件；
- `memcached` 同理：`session` / `igbinary` / `msgpack` 都放可选 feature，
  `--with-zstd` 若接入只声明 C 库 dep 槽；
- 基础 `needs` 可以组合 dep 槽和组件目标，例如 Swoole 6.2 的 `needs` 同时有
  `"libcurl"`、`"openssl"`、`"nghttp2"` 和 `component("curl")`；
- 条件 / 可选集成暂不强行用 `needs` 表达；需要时再按 feature 显式开启，或后续
  单独设计可选依赖。

### 3.3 feature / 参数转发

组件依赖沿用 `dep_configure` 的模式：recipe 声明可接收转发的组件依赖键，bundle 的
组件选项或 CLI 可以把 feature 表达式转发给该组件，语法在落地时按现有 `dep:` 写法
定稿并写进 `design/CONTRACT.md`。行为示例（写法示意）：

```bash
# 选中 http，同时把某个 feature 转发给 raphf 组件
phprt install php@8.5 --component 'http=component:raphf[<feature>]'
```

recipe 也可以为组件依赖声明固定参数，等价于 `dep_configure` 里给 dep 槽的固定参数。

### 3.4 求解、构建与签名

- **选择与求解**：选中父组件时组件依赖自动进入方案；feature 依赖只在 feature 选中时
  进入。依赖未选中时不得出现在 `plan` 输出和构建命令里。
- **plan 展示**：`phprt plan` 显示组件依赖边和构建顺序，能区分 dep 槽依赖与组件依赖。
- **构建顺序**：standalone / shared 模式先构建依赖组件，再构建父组件；共享扩展的
  ini 加载顺序保证依赖扩展在前。static fold 模式下依赖组件的源码一并折叠进产品，
  父组件编译时依赖组件的头文件和模块可用。
- **链接闭包**：依赖组件纳入父组件的链接 / 加载闭包，不遗漏运行时需要的模块。
- **构建签名**：依赖组件的版本、模式、feature 与 `build_id` 进入父组件的构建签名；
  依赖变化时父组件 / 产品重新构建。
- **失败时机**：组件不存在、系列不兼容、依赖成环、转发目标不存在都在解析或求解阶段
  报错。

## 4. 风险与处理

| 风险 | 处理 |
| --- | --- |
| 组件依赖与 dep 槽同名 | 组件目标使用独立命名空间，裸名二义时报错并提示写全名 |
| 组件依赖成环 | 解析 / 求解阶段检测并报错，列出环路径 |
| static fold 与 shared 的顺序差异被忽略 | 两种模式分别验收：fold 检查头文件 / 模块和 configure 参数，shared 检查构建顺序和 ini 加载顺序 |
| 依赖组件的兼容系列缺失 | 求解阶段按 `compat` 报错，不静默跳过依赖 |
| 转发语法与现有 `dep_configure` 分叉 | 复用同一套 feature 表达式与合并规则，写进 `CONTRACT.md` 并加用例 |
| 直接照抄 static-php-cli 的 `ext-*` 列表 | 每条依赖按上游 `ZEND_MOD_REQUIRED` / `ZEND_MOD_OPTIONAL` / `PHP_ADD_EXTENSION_DEP` / configure 核实；C 库继续走 dep 槽 |
| `mysqlnd` 不是现有组件 | 按现行契约不单独登记；不把它写成 `component("mysqlnd")`；`mysqli` / `pdo_mysql` 靠固定 configure 隐式编入，Swoole `mysqlnd` feature 由产品层另行保证 |
| 可选 / 条件集成被误写成硬依赖 | 保留在可选清单或用显式 feature 开启；`redis` / `memcached` 的 `session` 要从固定 configure 迁入 feature；`xmlreader → dom` 这类条件依赖单独验证顺序，不强制带出 |

## 5. 测试与验收

### 5.1 测试入口与限制

仓库的 `.github/workflows/ci.yml` 只在推送 `v*` tag 时打包发布，不运行测试。多版本测试
使用 `tests/ci/` 下的手工脚本，不是 GitHub Actions：

- `tests/ci/php-ext-matrix.sh` 默认系列为 PHP 7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6，
  按 recipe / `compat` 自动推导每个组件支持的系列，逐系列跑 `plan`、安装一次并编译所选
  组件，最后做模块和功能烟测。默认不传 `--static`；`STATIC=1` 传 `--static` 测非变体
  `php@<系列>` 的静态折叠路径；`MODE=shared` / `MODE=static` 给组件 spec 加
  `mode:...`，与产品级 `--static` 不是一回事；支持 `--plan-only`、`--series`、`--matrix`
  和 `SMOKE_PHP`。它不覆盖 `php-full-ext@8.6`，也不能关闭默认组件。
- `tests/ci/php-reset-install.sh` 默认对 7.4～8.6 全部系列执行 `--reset` 安装，并对全部
  测试系列执行 `--static`，检查入口、版本、默认模块、`php -n -m` 静态模块、state 和
  `ldd`。它只安装默认组件集合，不能替代可选扩展测试。
- `tests/ci/history/<时间>-<主题>/` 记录每次一次性测试的 `test.sh` 与 `note.md`；
  GitHub Actions 和 `cargo test` 都不运行这些记录。
- 默认 bundle 已包含 `curl`、`session`、`pdo`、`libxml`，直接跑矩阵会掩盖本方案要修的
  缺失组件依赖。矩阵脚本只检查 `get_loaded_extensions` 和固定烟测，不检查静态折叠的
  `php -n -m`、`ldd`、共享扩展 ini 加载顺序，也不覆盖 Swoole 6.3 这类非默认版本线。

### 5.2 测试分层与矩阵

1. **单元与契约测试**
   - 跑受影响的 Rust 单测和集成测试，覆盖组件目标解析、同名二义、缺组件 / 跨系列
     `compat` 报错、依赖成环、feature 未选中不进入方案、选中后带入依赖和 configure、
     参数转发合并、构建签名随依赖版本 / feature 变化。
   - 按 `tests/static_plan.rs` 现有模式增加修改过的 recipe 的全系列 `plan` 回归。

2. **多版本 `plan` 矩阵（按组件 compat 推导系列）**
   - XML 栈：`xml`、`dom`、`simplexml`、`xmlreader`、`xmlwriter`、`xsl`、`soap` 覆盖
     7.4～8.6；关闭默认 `libxml` 后，选中它们应自动带入 `libxml`；`xsl` 带入 `dom` +
     `libxml`；`xmlreader` 不选 `dom` 时不强制带出 `dom`，选中 `dom` 时依赖顺序在
     `xmlreader` 前。
   - PDO 驱动：`pdo_mysql`、`pdo_pgsql`、`pdo_sqlite` 覆盖 7.4～8.6；关闭默认 `pdo`
     后自动带入 `pdo`；不误加 `pgsql` / `sqlite3` / `mysqlnd` 组件依赖。
   - `redis` / `memcached` 覆盖 7.4～8.5：关闭默认 `session`，验证 session feature
     关闭时 plan 不含 `session` 且没有 session configure 参数，开启时带入 `session`
     和参数；`igbinary` / `msgpack` feature 同样验证开 / 关；bundle 默认启用 session
     feature 时，验证 `feature:[-session]` 能去掉依赖和参数；8.6 不支持这些组件，作为
     拒绝选择的边界用例。
   - `swoole` 覆盖 5 条版本线：4.8（7.4～8.2）、5.1（8.0～8.3）、6.0（8.1～8.4）、
     6.2（8.4～8.5）、6.3（8.2～8.5）；关闭默认 `curl` 后每条线自动带入
     `component("curl")`。6.3 单独显式选择 `version:6.3`，验证 `sockets` → `sockets`、
     `sqlite` / `pgsql` → `pdo`；`mysqlnd` 不写 `component("mysqlnd")`，单独验证产品已
     隐式编入 `mysqlnd` 的前置；8.6 选择 swoole 作为拒绝选择的边界用例。
   - C2 的 `http` 依赖 `raphf` 按 `http` 的 compat 补 plan 和转发用例。

3. **实际构建矩阵**
   - **shared**：外部组件默认 shared；内置 XML / PDO 组件用 `MODE=shared` 覆盖
     7.4～8.6 中声明支持 shared 的系列，`dom` 在 8.5 / 8.6 只声明 static，不要求
     shared；验证 `.so`、`etc/conf.d/*.ini`、依赖在父组件前的加载顺序，以及
     `php -m` 无加载错误。烟测补 `PDO::getAvailableDrivers()`、`SoapClient`、
     `XSLTProcessor` 等，不能只查 `extension_loaded`。
   - **static fold**：`STATIC=1 tests/ci/php-ext-matrix.sh` 覆盖 7.4～8.6 支持的全部
     修改组件；验证 `php -n -m` 能看到依赖组件和父组件、`php -n` 下功能烟测通过、
     `ldd` 未把树内依赖库动态链接回来。
   - **关闭默认组件的最小组合**：在
     `tests/ci/history/<时间>-component-deps/test.sh` 里直接调用 `phprt`，分别关闭
     `curl`、`session`、`libxml`、`pdo` 后选择对应扩展并实际构建；feature 开 / 关用
     独立根目录分别验证；Swoole 6.3 显式选择版本并构建 feature 组合。
   - **默认产品回归**：跑 `tests/ci/php-reset-install.sh` 的 7.4～8.6 默认 `--reset` +
     全系列 `--static`，确认求解 / 构建顺序 / 签名改动没有破坏默认产品、state 和静态
     模块检查。

4. **测试记录**
   - 每次修改扩展后的验证按 [tests/ci/README.md](../../../tests/ci/README.md) 在
     `tests/ci/history/<时间>-<主题>/` 落盘 `test.sh` 和 `note.md`。
   - 记录实际覆盖的 PHP 系列、组件版本线、shared / static 模式、feature 开 / 关组合、
     失败日志路径、明确未测项（例如没有真实 Redis / Memcached 服务、不测
     `php-full-ext@8.6` 的 `--static`、8.6 尚无 compat 的扩展）。

### 5.3 验收

- `phprt plan` 显示组件依赖边和顺序；
- 选中 feature 时依赖组件进入方案，未选中时不进入；
- static fold 时依赖组件的模块和头文件可用；shared 时构建顺序与 ini 加载顺序正确；
- 依赖组件版本 / feature 变化时构建签名变化；
- 硬依赖用例通过：
  - `swoole` 不带 `curl` 组件时求解阶段报错或自动带入 `curl`；`--disable-default-component curl` 不再产出缺 `curl` 的 Swoole；
  - `xsl` 自动带入 `dom`、`libxml`；`soap`、`xmlreader`、`xml`、`dom`、`simplexml`、`xmlwriter` 按清单带入 `libxml`；
  - `pdo_mysql` / `pdo_pgsql` / `pdo_sqlite` 按清单带入 `pdo`；`pdo_pgsql`、`pdo_sqlite` 不误加 `pgsql` / `sqlite3` 组件；`mysqli`、`pdo_mysql` 不写 `component("mysqlnd")`；
  - Swoole 6.3 `sockets` / `sqlite` / `pgsql` feature 分别带入 `sockets` / `pdo`；`mysqlnd` feature 不由组件依赖带入，单独核对产品层保证 PHP 已编入 mysqlnd 的前置；
- 可选 feature 用例通过：
  - `redis` / `memcached` 未选中 `session` feature 时不带入 `session`、不追加 session configure；选中时带入 `session` 并追加 configure；bundle 若默认启用则可用 `feature:[-session]` 关闭并去掉依赖；
  - `redis` / `memcached` 的 `igbinary`、`msgpack` 选中时带入对应组件并追加 configure，未选中时不进入方案；
- 反向核对用例：`ssh2`、`spx`、`xhprof`、`redis zstd` / `lz4` 不产生多余的 PHP 组件依赖；
- C2 的 `http` 依赖 `raphf` 按新机制落地并通过实际构建。
- 以上硬依赖和 feature 用例均通过实际构建（static + shared 至少各覆盖代表性组件）。

## 6. 落地后同步的文档

- [design/CONTRACT.md](../../design/CONTRACT.md)：组件依赖写法、组件目标命名空间、feature
  转发字段与错误约束；
- [design/FEATURES.md](../../design/FEATURES.md)：组件依赖与 feature 联动示例；
- [design/SOLVER.md](../../design/SOLVER.md)：组件依赖边、顺序和签名；
- [manual/USER.md](../../manual/USER.md)：组件转发的 CLI 写法（如新增或调整参数）；
- [manual/RECIPES.md](../../manual/RECIPES.md)：组件依赖的常见改法；
- 全部落地后把本文移入 `docs/history/completed/` 并更新 [docs/README.md](../../README.md)。


## 7. 落地记录

- 组件目标解析与校验：`build.rs` / `plan.rs` / `recipe.rs` / `state.rs` 已落地；
  `needs` / `feature.needs` 的 `component("名字")` 独立于 dep 槽，组件依赖闭包进入
  方案与拓扑序，state 仍只保存显式组件。
- 组件间 feature 转发：recipe 用 `component_configure`（键必须在 `needs` 或 feature 的
  `component_needs` 里），CLI 用 `component:组件[feature,...]`，bundle 用
  `[component_options.<组件>."<作用域>"] component_deps = { 组件 = ["feature"] }`；
  目标组件自己的显式 `feature:` 优先；bundle 默认转发目标不在方案时告警丢弃，CLI /
  State 显式转发报错。
- 第 1.2 节已有组件落地：Swoole 4.8～6.3 基础 `component("curl")` 和 6.3
  `sockets` / `sqlite` / `pgsql` feature 组件依赖；XML 栈（`xml` / `dom` / `simplexml` /
  `xmlreader` / `xmlwriter` / `soap` / `xsl`）的 `libxml` / `dom` 依赖；PDO 驱动
  `pdo_mysql` / `pdo_pgsql` / `pdo_sqlite` 的 `pdo` 依赖；`redis` / `memcached` 的
  `session` / `igbinary` / `msgpack` 迁成可选 feature，bundle 默认保留 session；
  `mysqlnd` 未登记为组件目标；`ev` / `exif` / `soap` 等可选集成都未写成硬依赖。
- 验证：Rust 单测（组件目标解析、缺组件 / 跨卡片 / 成环、feature 门控、转发合并、
  状态保存、签名、graph / plan 输出）与 `tests/static_plan.rs` 多系列 XML / PDO /
  redis / memcached / Swoole plan 用例通过；本次工作区未跑完整实机构建矩阵，
  C2 的 `http → raphf` 属于 static-php-cli 扩展接入的后续批次（现已完成；剩余项见
  `docs/plan/static-php-cli-剩余扩展接入方案.md`），当时仓库尚未加入这两个组件包，
  机制与用例已用临时 recipe 覆盖。
