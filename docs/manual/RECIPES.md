# Package recipes 快速入门

这篇是给**人**看的 Package recipes 入门：先知道文件在哪，再改最常见的东西。它不讲完整
模型，也不复制字段表和求解规则；需要判断改动是否越界时，看
[../design/README.md#recipes](../design/README.md#recipes)。

## 1. 文件地图

```text
packages/
├── defs.star                    # Recipe 公共构造函数
├── toolchain.toml               # Linker 能力表
├── install-tools.toml           # phprt 安装阶段自己用的工具（patchelf）
├── images.toml                  # 镜像家族与包名映射
├── product/<产品>/              # 产品包（每个系列一个包，如 php-8.5）
│   ├── package.toml             # 身份、组件清单、依赖线约束
│   ├── source.toml              # 版本线、下载地址、sha256、upstream
│   ├── <产品>.star              # 产品 recipe
│   ├── _profile.star            # 产品共享 profile
│   ├── ext/*.star               # 内置组件 recipe
│   └── share/                   # 产品自己的使用配置/测试（NOTES.md、.example、脚本）
├── components/<产品>/<名字>/    # 外部组件包
│   ├── package.toml             # 身份、compat 矩阵（系列、依赖线、逐线 recipe）
│   ├── source.toml              # 版本线、下载地址、sha256、upstream
│   ├── <名字>.star              # 组件 recipe（默认 Star）
│   ├── <名字>-<线>.star         # 可选：某条版本线单独的 recipe
│   └── share/                   # 组件自己的使用配置/测试
├── dep/<名字>/                  # 依赖库包
│   ├── package.toml             # 身份、[provides]
│   ├── source.toml              # 版本线、下载地址、sha256、upstream
│   ├── <名字>.star              # 依赖 recipe
│   └── share/                   # 依赖库自己的使用配置/测试
└── tools/<名字>/                # 工具包
    ├── package.toml
    ├── source.toml              # 可从源码构建的工具才有
    ├── <名字>.star
    └── share/                   # 工具自己的补丁 / 变体 / 用法记录（按需）

bundles/
├── platform/fedora43.toml        # 默认 Platform Bundle（default = true）
├── platform/debian13.toml        # 可选非默认 Platform Bundle（--platform-bundle debian13）
└── product/<产品>/<产品>@<系列>.toml   # Product Bundle（default Tag）
    └── <产品>-<tag>@<系列>.toml        # Product Bundle（非默认 Tag）

old_recipes/                     # 旧布局本机归档，Git 忽略，不参与加载
```

| 文件 | 格式 | 放什么 | 谁用它 |
| --- | --- | --- | --- |
| `packages/**/package.toml` | TOML | 包身份、入口、角色、组件清单、依赖约束、`[provides]`、`[compat]` | Package 索引与声明加载 |
| `packages/**/source.toml` | TOML | 源码段版本线 → 补丁数组；每个补丁写 `version`、`url`、`sha256`；`[upstream]` 写默认查询规则，`[upstreams.<名字>]` + 线内 `upstream` 写按线规则 | 版本号、下载地址、`catalog update` |
| `packages/toolchain.toml` | TOML | `[linkers.*]` 声明具名 Linker、探测命令和平台；`[compilers.*]` 编译器族和 LTO 配方 | Bundle `[toolchain]` / `--linker` |
| `packages/buildflow.toml` | TOML | Build Flow 接入声明：`[flow.*.linker]` 注入方式、`[flow.meson.ccwrap]`、`[flow.*.jobserver]` 编译工具认哪种 jobserver 池；顶层 `[jobserver]` 选池的形式 | phprt 推导 |
| `packages/install-tools.toml` | TOML | `tools = [{ name, min, max, probe }]`：phprt 安装阶段自己用的工具（patchelf） | 工具解析（只挂在产品节点） |
| `packages/images.toml` | TOML | 构建镜像家族和 `[package_maps.*]` 命令 → 包名 | 宿主缺命令提示、容器自动装包 |
| `bundles/platform/fedora43.toml` | TOML | 默认 Platform Bundle（`default = true`）：跨产品共享的 `[deps]` / `[dep_sources]` / `[dep_options]` / `[target...]` / `[toolchain]` | 未指定 `--platform-bundle` 且 state 无记录时使用 |
| `bundles/platform/debian13.toml` | TOML | 非默认 Platform Bundle 示例（`name = "debian13"`，`default = false`） | `--platform-bundle debian13` 显式选择；选中后写入 state 供后续命令沿用 |
| `bundles/product/<产品>/<产品>@<系列>.toml`（默认 Tag）或 `<产品>-<tag>@<系列>.toml`（非默认 Tag） | TOML | `[product]`（固定 Header `product` / `series` / `package_name` / `tag` + 产品 `features`）、`[components]` 组件线、`[deps]`（可带 `pin`）、`[dep_sources]`、`[component_options]`、`[dep_options]`、domain 默认值、文件最后的 `[default_components]`（条目 `{}`） | 对应安装目标的默认值；没有 default Tag 时不会自动选其他 Tag |
| `packages/product/<产品>/<产品>.star` | Starlark | 产品怎么构建：`TARGET`、`bundled_disable`、`domain`、`toolchain` | 构建产品本体 |
| `packages/components/<产品>/<名字>/<名字>.star` | Starlark | 组件怎么构建：`modes`、`needs`、`features`、`prepare`；多版本线可在 `[compat.<线>].recipe` 指向同目录独立 Star（如 `swoole`） | 选中该组件时参与方案和构建 |
| `packages/dep/<名字>/<名字>.star` | Starlark | 依赖库怎么构建：`build`（autoconf / cmake / script）、依赖、产物、要部署到产品树的 `runtime_dirs`（如纯 Lua 模块的 `share/lua/5.1`） | 被产品 / 组件通过 `needs` 或 feature 引入 |

几条容易混的规则：

- `package.toml` 声明身份与允许的线，`source.toml` 存版本和地址，Recipe 写构建逻辑，
  Bundle 只写默认值。
- 默认版本线只写在 Bundle：有独立版本线的组件写 `[components]`，依赖线写 `[deps]`。
  bundled 组件没有自己的版本线，不能写 `[components]`；它的默认启用看
  `[default_components]`，默认 Options 看 `[component_options]`。
- 补丁号默认只写在 `source.toml`。Recipe 不写 `x.y.z` 这样的补丁号；Bundle 可以给
  当前 Bundle 的依赖 / 外部组件声明 `pin` 固定补丁版本，但引用的版本必须已经在
  `source.toml` 里。
- 依赖来源能力写在消费边的 `need("槽", sources = [...], configure = {来源: [...]})`；
  dep recipe 不声明来源。默认来源只写在 Bundle `[dep_sources]`，非 managed 的槽
  不选线、不下载、不构建。
- 平台条件：Recipe 用 `PLATFORM` / `compat.<线>.platform` / `requires.platform`，
  只允许 Target 键；Bundle 用 `[target...]`，允许再加 `distro` / `distro_version` /
  `distro_like`。Platform Bundle 的选择只取共享默认值，不改变 `[target...]` 对实际
  执行环境的匹配；优先级是 `--platform-bundle` > state 记录 > 唯一 `default = true`。
- 产品共享 profile 在 `packages/product/<产品>/_profile.star`，只定义 `PROFILE`。
- Linker 的名字、探测命令和注入方式写在 `packages/toolchain.toml`，不写进 Rust。
- 产品、组件、依赖库、工具可以按需在自己的 `share/` 里留下使用材料与知识（`NOTES.md`、
  `.example` 配置模板、测试脚本 / 工具变体与补丁说明），这是可选的，说明见
  [ADD-RECIPE.md](../design/ADD-RECIPE.md) §1.1。通常每个包只写自己的配置和知识，
  查找和回顾时更清楚。

依赖关系可以简单理解成：

```text
packages/**/source.toml       提供版本线和补丁（version / url / sha256）
      ↓
package.toml + *.star recipe  描述怎么构建、允许哪些线
      ↓
bundles/**/*.toml             选择默认线、默认组件、默认域条目
      ↓
state.json                    记录这次实际选了什么；CLI 可以临时覆盖
```

## 2. 改 PHP 8.5 的默认值

以 `bundles/product/php/php@8.5.toml` 为例：

```toml
# 只写默认版本线，不写补丁号；Header 在 [product]，组件线在 [components]。
[product]
product = "php"
series = "8.5"
package_name = "php"
tag = "default"

[components]
swoole = "6.2"
xdebug = "3.5"

[deps]
openssl = "3.5"
libcurl = "8.23"
```

- **改依赖库的默认线**：改 `[deps]` 里对应的一行。例如把
  `openssl = "3.5"` 改成 `openssl = "4.0"`。
- **改组件的默认线**：改 `[components]` 里对应的一行。例如 `swoole = "6.2"` 里的值就是
  PHP 8.5 选 swoole 时默认用的线。
- **改默认组件集合**：改 `[default_components]`（条目只写 `{}`；组件被选中时的默认
  `mode` / `features` / `deps` 写到 `[component_options.<组件>."<作用域>"]`）。
- **固定某个补丁版本**：把对应依赖改成表，`version` 仍是版本线，`pin` 是固定补丁：
  ```toml
  [deps]
  luajit = { version = "2.1", pin = "2.1-20261107" }
  ```
  也可以写成 `[deps.luajit] version = "2.1"; pin = "2.1-20261107"`；`[components]` 里
  有独立版本线的组件同样写 `swoole = { version = "6.2", pin = "6.2.5" }`。`pin` 必须属于 `version`
  这条线且在 catalog 里存在，否则报错。**`pin` 只是当前 Bundle 对选用补丁的锁定，
  不代表 catalog 不再更新**：`catalog update` 仍照常更新 `source.toml`，只是
  `install` / `update` / `add` / `remove` 使用 pin 的补丁，不会在使用时把它自动升到
  线内新补丁（自动补丁检查也跳过被 pin 的依赖）。它不影响其他 Bundle；显式 `--dep`
  补丁或 `--lock` 仍可覆盖为其他版本。

  demo 示例见 `bundles/product/nginx/nginx@1.30.toml`（默认不启用，保留为注释）：
  ```toml
  # luajit = { version = "2.1", pin = "2.1" }
  luajit = "2.1"
  ```
  取消注释后，该 Bundle 的 luajit 固定使用 `2.1` 补丁；其他 Bundle 不受影响。

### source.toml 多 upstream 示例

**旧写法**用顶层单个 `[upstream]`，适用于所有版本线共用同一条查询规则，也是现有
`source.toml` 的默认方式。**多 upstream** 用于同一组件的不同版本线需要不同规则，例如
18 线和 19 线分别只匹配自己的目录：

```toml
[versions."18"]
upstream = "pg18"
artifacts = [...]
[versions."19"]
upstream = "pg19"
artifacts = [...]

[upstreams.pg18]
url = "https://ftp.postgresql.org/pub/source/"
link = 'href="v(?P<link>18\.[0-9]+)/"'
version = '^(?P<version>18\.[0-9]+)$'
join = "https://ftp.postgresql.org/pub/source/v{link}/postgresql-{link}.tar.bz2"

[upstreams.pg19]
url = "https://ftp.postgresql.org/pub/source/"
link = 'href="v(?P<link>19\.[0-9]+)/"'
version = '^(?P<version>19\.[0-9]+)$'
join = "https://ftp.postgresql.org/pub/source/v{link}/postgresql-{link}.tar.bz2"
```

- 具名规则写在同文件的 `[upstreams.<名字>]`，字段和 `[upstream]` 相同；
- 版本线写 `upstream = "<名字>"` 引用；找不到名字直接报错；
- 线内没写 `upstream` 时继承同文件顶层 `[upstream]`，两者都没有时没有更新规则；
- 多条线可以共享同一个具名规则；写回 `catalog update` 时保留注释和 `[upstreams]`。

完整可复制示例在 `packages/dep/libpq/source.toml`（18 / 19 两条线分别使用 `pg18` /
`pg19`，文件里有注释）。

改线之前先确认这条线真的可用：

1. 对应 `packages/**/source.toml` 里有这条线；
2. 组件的 `package.toml` `[compat.<线>].series` 包含当前产品系列，且线路的依赖约束满足；
3. 产品包的 `package.toml` `[deps]`（单系列）或 `[deps."<系列>"]`（多系列）也允许这条依赖线。

按当前包数据，PHP 8.5 的 swoole 声明了 `6.2` / `6.3`，默认线是 `6.2`；`6.0` 只支持到
PHP 8.4。直接写 `swoole = "6.0"` 会在解析时报「不支持产品 8.5」。要加新线，先按第 5 节
补齐 source 和组件兼容矩阵。

### 平台条件示例

```toml
# 只在 Fedora 上换 openssl 默认线；distro 键只允许在 Bundle 里用。
[target.'cfg(all(target_os = "linux", distro = "fedora"))'.deps]
openssl = "3.5"

# 只在 x86_64 上把 openssl 的默认挂载方式改成 static（Options 不写在
# [default_components] 里）。
[target.'cfg(target_arch = "x86_64")'.component_options.openssl."8.5"]
mode = "static"
```

```python
# Recipe 里限制整个文件或某条版本线；不能写 distro。
PLATFORM = 'cfg(target_os = "linux")'
```

自动选线会跳过当前平台不支持的线；CLI / State / Bundle 显式指定时会直接报错。

## 3. 命令行覆盖

不想改文件时，可以在命令里覆盖本次选择：

```bash
# 换依赖库的线；只影响 openssl 这个依赖槽
phprt install php@8.5 --dep openssl=4.0

# 换组件版本线
phprt install php@8.2 --component swoole=version:6.0
```

上面第二行演示的是 `version:` 的写法。线必须满足第 2 节的检查；PHP 8.5 的 swoole 不
接受 `6.0`，会按 CLI 的错误表报 `swoole 6.0 不支持产品 8.5`。

命令行覆盖怎么记账，要看具体参数：

| 写法 | 作用范围 |
| --- | --- |
| `--component 名字` | `install` / `update` 成功后写入最终 `state.components`；`plan` 只预览不写 |
| `--component 名字=version:线` | 同上写入 `state.components`；显式线写进 `state.bindings`，后续不带参数时仍沿用 |
| `--dep 槽=线` | 显式线会写进 `state.bindings`，后续不带参数时仍沿用 |
| `--disable-default-component 名字[,名字...]` | `install` / `update` 从最终方案扣除；`all` 清空当前基线，再叠加 `--component` |
| `add <安装目标>@<系列> 名字` | 写进 `state.components`，并立即构建；这是当前项目的持久方案 |

Bundle 默认值仍是长期默认；当前项目要长期保留某个组件，可以用 `install --component`
（或 `add` 立即增量构建）；只预览用 `plan --component`。`version:` / `--dep` 留下的显式线
会优先于 Bundle，试完要回到默认时，显式再指定 Bundle 的线，或先把组件 `remove` 再加回。

## 4. 加扩展 / 改默认组件

### 加一个扩展

1. 组件包放在 `packages/components/<产品>/<名字>/`，包含 `package.toml`、Recipe，
   有独立源码时还有 `source.toml`。
2. 在 `package.toml` 的 `[compat.<线>]` 声明支持的 `series` 和依赖线；如果这条线的
   构建逻辑和默认 Star 不同，再加 `recipe = "<名字>-<线>.star"` 并在同目录新增该
   Star（完整示例见 `packages/components/php/swoole/`）。在 `source.toml` 加版本线、
   地址、sha256 和查询规则（`[upstream]`，或按线引用 `[upstreams.<名字>]`；多
   upstream 写法见 `packages/dep/libpq/source.toml`）。
3. 加进当前项目：

```bash
phprt add php@8.5 swoole
```

该系列还没装过时，`add` 只记方案，随后还要跑 `phprt install php@8.5`；已经装过时，
`add` 会立即增量构建。

内置扩展（bundled）必须写编译方式：

```bash
phprt add php@8.5 'gd=mode:shared'
```

PHP 的 `static` 会编进 PHP 本体，加删都要重编；`shared` 只多编一个扩展。一次只写一个
组件，多个组件分多条命令。组件 recipe 的 `needs` / `feature.needs` 声明的依赖库和
PHP 组件目标会自动进入闭包与构建顺序：裸名字是 dep 槽，PHP 组件依赖写成
`component("名字")`（如 DOM / XSL 声明 `component("libxml")`，XSL 另声明
`component("dom")`，`pdo_pgsql` 声明 `component("pdo")`）。依赖组件只进入本次方案，
不写回 state 的显式组件列表。

### 声明组件依赖与可选 feature

- 硬依赖写进基础 `needs`：`needs = ["libxslt", component("dom"), component("libxml")]`；
  依赖组件会先构建、先加载，static fold 时编进同一产品，shared 时保证 ini 加载顺序。
- 可选集成写成 feature，只有选中该 feature 时才带入组件和参数：

```python
features = {
    "session": feature(
        needs = [component("session")],
        configure = ["--enable-redis-session"],
    ),
    "igbinary": feature(
        needs = [component("igbinary")],
        configure = ["--enable-redis-igbinary"],
    ),
}
```

- 不要把可选 / 条件集成写成无条件 `needs`：例如 `ev` 可选 `sockets`、`exif` 可选
  `mbstring`、`soap` 可选 `session`、`xmlreader` 探测到 `dom` 才要求、`swoole` 可选
  `openssl`，都不要强制带入组件；按需做成 feature 或由用户显式选择。
- `mysqlnd` 不登记为独立组件：启用 `mysqli` / `pdo_mysql` 时由 PHP 隐式编入，
  不要写 `component("mysqlnd")`。
- 组件间固定 configure 参数用 `component_configure = {"目标组件": ["--enable-xxx"]}`，
  key 必须在 `needs` 或某个 feature 的 `needs` 里；用户 / bundle 用
  `--component '父组件=component:目标组件[feature]'` 或
  `[component_options.父组件."<作用域>"] component_deps = { 目标组件 = ["feature"] }`
  触发它并把 feature 转给目标组件。转发列表是 delta，目标组件自己的显式 `feature:`
  优先；目标组件未进入方案时 Bundle 默认转发告警丢弃，CLI / State 显式转发报错。
- `dep_configure` / `deps` 只管 dep 槽；组件依赖使用独立的 `component("名字")`、
  `component_configure`、`component_deps` 命名空间，不混用。
- 完整示例见 `packages/components/php/http/http.star`（`needs` 含
  `component("raphf")`，`prepare` 展平上游配置并发布头文件）和
  `packages/components/php/raphf/raphf.star`（PHP 8.6 兼容宏）。

### 改成默认组件

默认启用集合在 `bundles/product/<产品>/<产品>@<系列>.toml` 的 `[default_components]`。
组件被选中时的默认 `mode` / `feature` / 依赖转授写在
`[component_options.<组件>."<作用域>"]`：外部组件用组件版本线作作用域，bundled
组件用当前产品系列：

```toml
[component_options.myext."1.2"]
features = ["foo"]
deps = { libcurl = ["ssl"] }
# 把目标组件的 feature 转发给 PHP 组件依赖；需 recipe 声明 component_configure
component_deps = { raphf = ["foo"] }

[component_options.gd."8.6"]
mode = "shared"
features = ["jpeg", "webp", "freetype"]

# 必须是文件最后一个表；条目只写 {}
[default_components]
myext = {}
gd = {}
```

- 旧 `[component_presets]`、`[default_components]` 里的内联 Options / `ref` 已被移除，
  遇到会明确报错并提示迁移到 `[component_options]`。
- `[default_components]` 必须放在 TOML 文件最后；表头之后的裸键都属于它。
- 默认集合只在**首次安装**（还没有 state）时铺进方案。已有项目不会自动补新默认项，
  要用 `add` 加进去；State 只保存显式 Options，Bundle 默认不写入 State。
- `[component_options]` 只决定组件被选中时用什么 Options，不会让组件默认安装；
  `component_deps` 转发目标组件未进入方案时提示并丢弃（显式 CLI / State 转发报错）。

### 依赖库的 feature 默认值

依赖库自己的 feature（如 libcurl 的 TLS / zlib / IDN）默认值写在匹配最终依赖身份
（槽 + `包@包线`）的 `[dep_options.<槽>."<作用域>"]`：

```toml
# bundles/platform/fedora43.toml；同名包可简写为包线
[dep_options.libzip."libzip@1.12"]
features = ["bzip2", "lzma", "zstd"]

[dep_options.libcurl."libcurl@8.23"]
features = ["ssl", "nghttp2", "zlib", "libidn2"]

[dep_options.libtiff."libtiff@4.7"]
features = ["webp", "zstd", "lzma", "jbig", "lerc"]

# x86_64 上的条件覆盖；缺 nasm 时默认 feature 告警并丢弃
[target.'cfg(target_arch = "x86_64")'.dep_options.jpeg."libjpeg-turbo@3.1"]
features = ["simd"]
```

- key 是依赖槽，作用域是最终 `(package, package_line)`；逻辑线（如 `zlib 1.3`）只用于
  消费者约束，不用于 Options 匹配。
- 只有这个依赖以 managed 来源进入最终依赖图时才应用；换线、换 Provider 或来源为
  `bundled` / `system` 时块不生效也不报能力错误。
- 产品系列的 Bundle 也可以写 `[dep_options]`，同作用域按层合成：`features` 在下层结果上
  加减（`名字` / `-名字`），`"-*"` 先清空下层结果；`features = []` 报错。
- 未知 feature 名始终报错；已声明但 `requires` 不满足时 Bundle 默认告警丢弃，
  CLI / State 显式选择报错。
- 命令行用 `--component 'curl=dep:libcurl[brotli,ldap]'` 追加，`[-zlib]` 关闭默认项；
  选择会写进 state，后续命令继续生效。

libcurl 的默认集对应 Fedora common 段；`brotli` / `libpsl` / `libssh` / `ldap` /
`gssapi` 只在显式选择时打开，`zstd` 固定关闭。默认构建并安装库、头文件、pkg-config
和 `curl-config` 脚本，不构建 `curl` / `wcurl` 可执行文件；需要命令行程序时打开默认
关闭的 `bin` feature（例如 `--dep 'libcurl=feature:[bin]'`，或写进
`[dep_options]` 的 `features`）。7.88 线额外显式传 `--enable-ipv6`：旧 configure 的
IPv6 探测在 GCC 15 / gnu17 下会误判，且 pecl_http 的默认 `address_scope` 选项要求
libcurl 带 IPv6 支持；8.23 的探测正常，不强制。

libzip 的三个压缩后端各自是独立 feature（`bzip2` / `lzma` / `zstd`），可以单独开合。

libtiff 的默认集对应 Fedora 43 的 `libtiff.spec`；`libdeflate` 是 Deflate 的加速
后端，Fedora 不开，只在显式 `dep:libtiff[libdeflate]` 时启用。

libheif 的 `aom` feature 打开 AV1（AVIF）编解码，默认开，对应 Fedora 43 的
`libheif.spec`；关掉后只剩 HEVC（HEIC）解码，gd 和 libvips 都读写不了 AVIF。

libvips 的 14 个 feature 各对应一个外部库（meson 选项 `-D<名>=enabled`）：`jpeg`、
`png`、`webp`、`tiff`、`heif`、`imagequant`、`zlib`、`uhdr`、`magick`、`highway`
（SIMD）、`lcms`（ICC）、`exif`、`cgif`（GIF 写入）、`fftw`。默认全开，对应 Fedora 43
`vips.spec` 的 BuildRequires；Fedora 另开的 openexr / matio / cfitsio / nifti /
openslide / libraw / rsvg / poppler / pango / jxl / openjpeg / archive 没有接入。
上游有两条隐含条件：`uhdr` 只在 `jpeg` 也开时生效，`cgif` 只在 `imagequant` 也开时
生效（libvips 8.19 `meson.build` 第 296～306、330～339 行），单独开时上游不报错也不生效；
libvips recipe 用 `constraints` 声明，单独开时 phprt 在 plan 阶段报错。

libzip 是 static 且开了 zstd 时，zstd 也必须是 static（libzip 1.12.1 `CMakeLists.txt`
第 265～269 行固定链 `zstd::libzstd_static`）。`--static` 再加一个也用 zstd 的
`--runtime-lib`（zstd 只能 shared）时会报错，改法是关掉 libzip 的 zstd
（`--dep 'libzip=feature:[-zstd]'`）或让 libzip 用 shared。

### 依赖库的默认变体

`[dep_options.<槽>."<作用域>"] variant` 按最终依赖作用域指定默认构建成 `shared` 还是
`static`；只在依赖进入本次 managed 依赖闭包时生效，不写入 state：

```toml
[dep_options.libxcrypt."4.5"]
variant = "static"

[dep_options.zlib."zlib-ng-compat@2.3"]
variant = "static"
```

优先级为 CLI `--dep <槽>=variant:...` > State 显式 variant（作用域匹配）> `--static`
意向 > 匹配的 Bundle `dep_options.variant` > link unit 自动推导。`static` 可把自然的 shared 请求改成
static；`shared` 不会把 `--static` 意向降级。例如关掉 nginx 的 `xcrypt` feature 后
libxcrypt 不在闭包里，这条默认值自动忽略；测试 shared 构建用
`--dep 'libxcrypt=variant:shared'`。

## 5. 升补丁 / 加版本线

### 升补丁

改对应包的 `source.toml`，把新补丁加进该线 `artifacts` 数组（或运行
`phprt catalog update <组件>`）：

```toml
[versions."3.5"]
artifacts = [
  { version = "3.5.9", url = "https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz", sha256 = "603f5602e2eef00d77fbd429d34dcd5822bb301757a1bc9cdb24c670f1eb859a" },
  { version = "3.5.10", url = "https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz", sha256 = "809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03" },
]
```

- 一条线补丁数组默认取版本最大的补丁，和数组顺序无关。
- 旧补丁保留，不要删；显式安装旧版本、`--lock`、`scheme --lock` 都按版本精确查找。
- 升当前系列用 `phprt update php@8.5`，不要靠重复 `install` 追新。

### 加版本线

一条新线至少要同时满足：

1. 对应包的 `source.toml` 有这条线，且每个补丁有真实地址（需要时带 sha256）；
2. 消费方能接受它：
   - 外部组件：组件 `package.toml` 的 `[compat.<线>]` 加上支持系列和依赖约束；
   - bundled 组件和产品自身的依赖线：产品包 `package.toml` 的
     `[components.<组件>.deps]` / `[deps]`（单系列），或
     `[components.<组件>.deps."<系列>"]` / `[deps."<系列>"]`（多系列）；
3. 如果它要成为默认，再改对应 `bundles/product/<产品>/<产品>@<系列>.toml`；
4. 跑 `audit` 和完整构建验收。

不要为了“能配置”加一条没验证过的线；每条线都要有地址、能构建、能跑目标功能。
新增产品系列还要同时有 `packages/product/<产品>/package.toml`、系列 Recipe、对应
`bundles/product/<产品>/<产品>@<系列>.toml`（`[product]` 表写 `product` / `series` /
`package_name` / `tag = "default"`）和该产品系列 `source.toml` 的线。非默认形态 Bundle
使用 `{product}-{tag}@{series}.toml` 文件名并通过安装目标 `{product}-{tag}@{series}` 选择；
改完 Bundle 跑 `python3 scripts/check-bundles.py` 检查文件名、Header、目录、Package 引用和唯一性。

## 6. 验证

改完 recipes 至少跑：

```bash
phprt audit php@8.5        # 上游开关必须全部处置，未处置退出 1
phprt plan php@8.5         # 只看选线、依赖顺序和构建参数，不写 state
phprt install php@8.5      # 真正构建；失败不写 state
phprt show php@8.5         # installed / pending / available
```

- `audit` 不通过不算改完；新增或修改组件 / 依赖 recipe 后必须跑。
- `plan` 能提前暴露约束冲突、`source.toml` 缺线、版本线不支持当前产品。
- `install` 会下载、解压、编译；失败时看日志末尾和错误信息，不要靠改 state 绕过。
- `show` 只反映方案和安装状态；`--installed` / `--pending` 可以只看其中一类。

只改了依赖库 recipe 时，先单独装它，不用编整个产品：

```bash
phprt install --type=runtime-lib zstd@1.6 --no-refresh
phprt install --type=runtime-lib zstd@1.6 --lib-variant static --no-refresh
```

只装进 opt，装完做依赖隔离检查；参数和检查见 [USER.md](USER.md) §4.9。

只验证下载时可以加 `--downloads`；缓存齐全时可以用 `--offline`。通用参数见
[USER.md](USER.md)。

## 7. 继续阅读

- recipes / bundle / catalog / state 的关系和硬约束：
  [../design/README.md#recipes](../design/README.md#recipes)
- 字段契约：[../design/CONTRACT.md](../design/CONTRACT.md)
- 新增或更新 recipe 的规则：[../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)
- Package 布局与加载流程：[../design/PACKAGE-MIGRATION.md](../design/PACKAGE-MIGRATION.md)
- 可复制的完整定制流程：[../agents/EXAMPLES.md](../agents/EXAMPLES.md)
