# PHP 核心组件收敛方案

状态：已完成（2026-12-22，本次提交）。仅作历史；现行行为见
[design/CONTRACT.md](../../design/CONTRACT.md)、
[design/RECIPES.md](../../design/RECIPES.md)、
[design/ADD-RECIPE.md](../../design/ADD-RECIPE.md) 与 [manual/PHP.md](../../manual/PHP.md)。

依据 Fedora 43 的 PHP 8.4.28 源码包（`php.spec`）和实际安装包分析，收紧 PHP Product
Package 的 `core_components`，把可独立配置的内置扩展改成普通 Recipe 组件，并清理从未
构建的保留名字。

## 1. 现状问题

当前 `core_components` 把四类东西混在一起：

1. **真正的 PHP 核心**：必须静态编入，无法单独关闭或共享构建；
2. **默认启用的常用扩展**：PHP 或 `php.star` 默认启用，也可单独开关/共享；
3. **可选但当前未构建的扩展**：需要额外库和 configure 参数，phprt 当前并未编译；
4. **Windows / 测试专用的保留名字**：Linux 下根本不会构建。

以 `php-8.4` 为例，30 个 `core_components` 中只有一部分真正符合“核心组件”的含义，
其余扩展在 Fedora 中是共享模块或单独子包。

### Fedora 43 PHP 8.4.28 分析结论

`php.spec` 明确按 always static 处理的模块：

```text
date, filter, hash, json, pcre, random, reflection, session, spl, standard
```

其中 `libxml`、`openssl`、`pcntl`、`readline`、`sockets`、`zlib` 在 Fedora 里也静态
编译（依赖 Phar、FPM 测试或 CLI），但 phprt 已有独立 Recipe 并允许 static/shared，
保持现有做法即可。

Fedora 的共享模块与子包分布：

- `php-common` 默认安装并加载：`calendar`、`ctype`、`exif`、`fileinfo`、`iconv`、
  `phar`、`tokenizer`（另有 `bz2`、`curl`、`ftp`、`gettext` 等已有 Recipe 的扩展）。
- 单独子包：`php-bcmath`、`php-dba`、`php-enchant`、`php-pdo`、`php-mysqlnd`、
  `php-odbc`、`php-pdo-dblib`、`php-pdo-firebird`、`php-process`（`posix`/`shmop`/
  `sysv*`）。
- 未在 Linux 打包/构建：`com_dotnet`（Windows）、`dl_test`、`zend_test`（测试扩展）。

实际安装的 `php-cli` 只有 `php-common` 提供的少量共享模块；当前机器没有安装
`php-pdo`、`php-mysqlnd`、`php-bcmath`、`php-dba`、`php-enchant`、`php-odbc` 等。

## 2. 目标

### 2.1 保留为真正的 `core_components`

只保留两类：

**始终静态/不可拆分：**

```text
date, filter, hash, json, pcre, random, reflection, session, spl, standard
```

这些扩展上游不支持共享构建，或属于 PHP 核心/被核心和 Phar/SOAP/zip 等强依赖。

**内部基础组件：**

- `pdo`：PDO 驱动的基础接口；
- `mysqlnd`：`mysqli` / `pdo_mysql` 需要时隐式启用，不作为普通可选扩展；
- `8.5+` 的 `lexbor` / `uri` 等系列新增扩展先按上游 configure 默认核对：确实由 PHP
  本体固定构建的保留 core；可单独开关的按下面的常规模块处理。

这些条目只用于 bundled 集合和依赖/冲突检查，不生成独立 Recipe，不能单独选择。

### 2.2 转为普通 Recipe 组件并保持默认编译

把上游可 static/shared、且当前默认编译的扩展转成 `[component_recipes]`：

```text
bcmath, calendar, ctype, exif, fileinfo, iconv, phar, posix, tokenizer
```

每个扩展新增 `ext/<名字>.star`，支持 `static` / `shared`，并进入每个 PHP 系列的
`php@<系列>.toml` 与 `php-full-ext@<系列>.toml` 的 `[default_components]`，从而保持
默认 PHP 构建结果不变。

同时在 `php.star` 的 `bundled_disable` 增加对应关闭参数：

```text
bcmath     --disable-bcmath
calendar   --disable-calendar
ctype      --disable-ctype
exif       --disable-exif
fileinfo   --disable-fileinfo
iconv      --without-iconv
phar       --disable-phar
posix      --disable-posix
tokenizer  --disable-tokenizer
```

并移除 `php.star` 中硬编码的 `--enable-phar`、`--enable-fileinfo`、`--enable-bcmath`、
`--enable-calendar`、`--enable-exif`；由默认选中的 Recipe 组件提供这些 configure 参数。

### 2.3 从组件清单移除未构建的名字

以下名字在 Linux 下没有构建，不应继续放在 `core_components`：

- Windows / 测试扩展：`com_dotnet`、`dl_test`、`zend_test`；
- 需要额外库且 phprt 未建模：`dba`、`enchant`、`odbc`、`pdo_dblib`、`pdo_firebird`、
  `pdo_odbc`；
- 旧系列中同样未启用的可选扩展，逐系列核对后移除：如 7.4～8.3 的 `imap`、`oci8`、
  `pdo_oci`、`pspell`，以及 7.4 的 `xmlrpc`（按该版本源码 configure 默认确认；若确实
  默认构建则按第 2.2 节处理）。

以后如果需要支持 `dba`、`enchant`、`odbc`、`pdo_*` 等，按普通可选组件接入：补
`ext/<名字>.star`、依赖库和默认关闭配置，不重新放回 `core_components`。

## 3. 实现影响

### 3.1 Recipes

- 为 `bcmath`、`calendar`、`ctype`、`exif`、`fileinfo`、`iconv`、`phar`、`posix`、
  `tokenizer` 在 `packages/product/php-7.4` ～ `php-8.6` 各自新增 `ext/*.star`。
- Recipe 使用 `component(modes=["static", "shared"], configure=[...], ini=..., modules=[...])`；
  无外部依赖的扩展不写 `needs`。
- `fileinfo`、`iconv` 等源码内自带实现；`phar` 依赖 core 的 hash/session 等，但不引入
  新 dep。
- 按仓库规则对每个新 Recipe 跑 `phprt audit` 并补齐 `configure` / `ignored`。

### 3.2 Product Package

- 在 `packages/product/php-*/package.toml`：
  - `core_components` 只留下第 2.1 节的集合；
  - `[component_recipes]` 增加第 2.2 节的 9 个映射（`ext/<name>.star`）；
  - 删除第 2.3 节中确认未构建的名字。
- 同步更新 `src/package.rs` 的索引契约测试（组件总数、`recipe.is_some()`、按系列差异）。

### 3.3 Bundle

- 每个 `bundles/product/php/php@<系列>.toml` 和 `php-full-ext@<系列>.toml` 的
  `[default_components]` 加入 9 个转换后的组件，保持默认安装集合和默认构建产物不变。
- 组件被禁用时通过 `php.star` 的 `bundled_disable` 关闭，对应参数不能和选中时的
  `--enable-*` / `--with-*` 同时出现。

### 3.4 文档

落地后同步：

- `AGENTS.md`：PHP 组件分类与新增核心/内置组件规则；
- `docs/design/CONTRACT.md`、`docs/design/RECIPES.md`、`docs/design/ADD-RECIPE.md`：
  `core_components` 的严格含义、Recipe 组件与默认组件集合；
- `docs/design/PACKAGE-MIGRATION.md`、`docs/design/PHP-8.6-EXTENSIONS.md`：组件数量与清单；
- `docs/manual/PHP.md`、`docs/manual/RECIPES.md`：示例与扩展清单；
- `docs/agents/EXAMPLES.md`、`docs/agents/README.md`（如涉及）。

## 4. 迁移与验证

1. 记录迁移基线：各系列默认 `php -m` 模块集合、默认 plan 和组件清单。
2. 新增 9 个扩展的 Recipe，逐系列跑 `audit`。
3. 修改 `php.star` 的 configure / `bundled_disable`，迁移 package.toml 与 Bundle。
4. 清理未构建的 core 名字并更新测试。
5. 验证默认构建模块集合与迁移前一致；迁移后 `core_components` 只包含第 2.1 节集合；
   转换后的组件可单独选择、禁用或设为 shared（以 Recipe 支持为准）。
6. 结果：7.4 / 8.0 / 8.1 为 57 个组件（49 Recipe + 8 core），8.2～8.4 为 58 个（49 + 9），
   8.5 / 8.6 为 60 个（49 + 11）；新增扩展的 Recipe 已通过 `phprt audit php@8.6`。

后续补充：`session` / `pdo` 也转为默认启用的 Recipe 组件，`mysqlnd` 从组件清单移除，
由 `mysqli` / `pdo_mysql` 隐式构建；最终 `core_components` 只保留固定核心扩展以及
`lexbor` / `uri`。

验收命令：

```bash
cargo fmt --all
cargo test --workspace
cargo test --workspace -- --include-ignored
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release
python3 scripts/check-bundles.py
python3 scripts/check-docs.py check
```

并抽查至少一个系列的 `plan` / `--component` / `--disable-default-component` 行为。
