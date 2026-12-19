# recipes 快速入门

> 迁移说明：Nginx 与 PHP 8.2～8.6 已迁到 `packages/` + `bundles/` 的 Package 布局，事实来源和加载流程见 [../design/PACKAGE-MIGRATION.md](../design/PACKAGE-MIGRATION.md)；本文的 file map 主要适用于尚未迁移的 PHP 7.4～8.1、GreatSQL、FrankenPHP 和旧 `recipes/` 路径。

这篇是给**人**看的 recipes 入门：先知道文件在哪，再改最常见的东西。它不讲完整模型，
也不复制字段表和求解规则；需要判断改动是否越界时，看
[../design/README.md#recipes](../design/README.md#recipes)。

## 1. 文件地图

```text
recipes/
├── catalog.toml
├── toolchain.toml
├── images.toml
├── bundles/
│   ├── defaults.toml
│   ├── <产品>/defaults.toml
│   └── <产品>/<系列>.toml
├── products/<产品>/<系列>.star
├── components/<产品>/<名字>.star
└── dep/<名字>.star
```

| 文件 | 格式 | 放什么 | 谁用它 |
| --- | --- | --- | --- |
| `recipes/catalog.toml` | TOML | 版本线 → 补丁数组；每个补丁写 `version`、`url`、`sha256` | 所有产品、组件、依赖和工具只从这里取补丁号与下载地址 |
| `recipes/toolchain.toml` | TOML | `[linkers.*]` 声明具名 Linker、探测命令和平台；`[flow.*.linker]` 声明每种 Build Flow 怎么注入 | bundle `[toolchain]` / `--linker` 选中的 Linker 按这里接入构建 |
| `recipes/images.toml` | TOML | 构建镜像家族和 `[package_maps.*]` 命令 → 包名 | 宿主缺命令提示、容器自动装包 |
| `recipes/bundles/defaults.toml` | TOML | 跨产品共享的 `[deps]` / `[dep_sources]` / `[dep_features]` / `[target...]` | 所有产品可继承的依赖默认 |
| `recipes/bundles/<产品>/defaults.toml` | TOML | 该产品所有系列共享的默认值（含 `[dep_variants]`） | 系列没有覆盖时提供默认值 |
| `recipes/bundles/<产品>/<系列>.toml` | TOML | 这个系列的默认值：顶层组件版本线、`[deps]` 依赖线、`[dep_sources]` 依赖来源、`[dep_variants]` 依赖变体、域默认值、`[component_presets]`、`[default_components]` | 首次安装和没有显式选择时提供默认值 |
| `recipes/products/<产品>/<系列>.star` | Starlark | 产品怎么构建：`TARGET`、`bundled` / `bundled_disable`、`domain`、`TOOLCHAIN`、产品自己的 `LINES`、可选 `PLATFORM` | 构建产品本体，并声明产品支持哪些依赖线 / 平台 |
| `recipes/components/<产品>/<名字>.star` | Starlark | 组件怎么构建：`modes`、`needs`、`features`、`prepare`，以及 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` / `PLATFORM` | 选中该组件时参与方案和构建 |
| `recipes/dep/<名字>.star` | Starlark | 依赖库怎么构建：`build`（autoconf / cmake / script）、依赖、产物 | 被产品 / 组件通过 `needs` 或 feature 引入 |

几条容易混的规则：

- `bundles/*.toml` 是 **TOML**，只写默认值；`products/*.star` 是 **Starlark**，写构建逻辑。
- 默认版本线只写在 bundle：有独立版本线的组件写顶层，依赖线写 `[deps]`。bundled
  组件没有自己的版本线，不能写顶层；它的默认启用看 `[default_components]`。不要
  把默认线写进产品 recipe。
- Bundle 三层：全局 `bundles/defaults.toml` → 产品 `bundles/<产品>/defaults.toml` → 系列
  `bundles/<产品>/<系列>.toml`；优先级系列 > 产品 > 全局。nginx 三个系列已把公共配置
  放进 `bundles/nginx/defaults.toml`，系列文件只剩 `product` 和版本注释。
- 补丁号只写在 `catalog.toml`。recipe 和 bundle 都不写 `x.y.z` 这样的补丁号。
- 有独立版本线的组件用 `LINES`；bundled 组件用 `PRODUCT_LINES`（同名依赖）或
  `PRODUCT_DEP_LINES`（不同名依赖）。
- 依赖来源能力写在消费边的 `need("槽", sources = [...], configure = {来源: [...]})`；
  dep recipe 不声明来源。默认来源只写在 bundle `[dep_sources]`，非 managed 的槽
  不选线、不下载、不构建。
- 平台条件：Recipe 用 `PLATFORM` / `LINES.<线>.platform` / `requires.platform`，
  只允许 Target 键；Bundle 用 `[target...]`，允许再加 `distro` / `distro_version` /
  `distro_like`。
- 产品共享 profile 在 `recipes/products/<产品>/_profile.star`，只定义 `PROFILE`；
  系列 recipe 用 `profile = PROFILE`。构建期工具在 `recipes/tools/`，catalog 更新脚本
  在 `recipes/upstream/`。
- Linker 的名字、探测命令和注入方式写在 `toolchain.toml`，不写进 Rust。新增一个
  Linker 只加 `[linkers.<名字>]` 和对应的 `values`；新增一种 Flow 必须同时加
  `[flow.<flow>.linker]`，否则选中具名 Linker 时会报错。`system` 是保留值，不写进
  这个文件。

依赖关系可以简单理解成：

```text
catalog.toml       提供版本线和补丁（version / url / sha256）
      ↓
products / components / dep  recipe  描述怎么构建、允许哪些线
      ↓
bundles/*.toml     选择默认线、默认组件、默认域条目
      ↓
state.json         记录这次实际选了什么；CLI 可以临时覆盖
```

## 2. 改 PHP 8.5 的默认值

以 `recipes/bundles/php/8.5.toml` 为例：

```toml
# 只写默认版本线，不写补丁号；顶层是组件，[deps] 是依赖库。
product = "php"
swoole = "6.2"
xdebug = "3.5"

[deps]
openssl = "3.5"
libcurl = "8.23"
```

- **改依赖库的默认线**：改 `[deps]` 里对应的一行。例如把
  `openssl = "3.5"` 改成 `openssl = "4.0"`。
- **改组件的默认线**：改同文件顶层的组件键。例如 `swoole = "6.2"` 里的值就是
  PHP 8.5 选 swoole 时默认用的线。

改线之前先确认这条线真的可用：

1. `catalog.toml` 里有这条线；
2. 组件的 `LINES[线]` 包含当前产品系列；bundled 组件看 `PRODUCT_LINES` /
   `PRODUCT_DEP_LINES`；
3. 产品自己的 `LINES[系列]` 也允许这条依赖线。

按当前 recipes，PHP 8.5 的 swoole 声明了 `6.2` / `6.3`，默认线是 `6.2`；`6.0` 只支持到
PHP 8.4。直接写 `swoole = "6.0"` 会在解析时报「不支持产品 8.5」。要加新线，先按第 5 节把
catalog 和组件的 `LINES` 都补齐。

### 平台条件示例

```toml
# 只在 Fedora 上换 openssl 默认线；distro 键只允许在 Bundle 里用。
[target.'cfg(all(target_os = "linux", distro = "fedora"))'.deps]
openssl = "3.5"

# 只在 x86_64 上增加一个默认组件。
[target.'cfg(target_arch = "x86_64")'.default_components]
openssl = { mode = "static" }
```

```python
# Recipe 里限制整个文件或某条版本线；不能写 distro。
PLATFORM = 'cfg(target_os = "linux")'
LINES = {
    "6.2": {
        "platform": 'cfg(target_arch = "x86_64")',
        "product": ["8.5", "8.6"],
    },
}
```

自动选线会跳过当前平台不支持的线；CLI / State / Bundle 显式指定时会直接报错。

## 3. 命令行覆盖

不想改文件时，可以在命令里覆盖本次选择：

```bash
# 换依赖库的线；只影响 openssl 这个依赖槽
phprt install php@8.5 --dep openssl=4.0

# 换组件版本线
phprt install php@8.5 --component swoole=version:6.0
```

上面第二行演示的是 `version:` 的写法，不是承诺 `6.0` 一定被当前系列接受。线必须满足
第 2 节的三条检查；当前 PHP 8.5 的 swoole 只有 `6.2`，所以这条命令会按 CLI 的错误表
报 `swoole 6.0 不支持产品 8.5`。换成 8.2 或先补 6.0 对 8.5 的支持后才可用。

命令行覆盖怎么记账，要看具体参数：

| 写法 | 作用范围 |
| --- | --- |
| `--component 名字` | 只影响这次方案，不写进 `state.components` |
| `--component 名字=version:线` | 组件只影响这次方案；显式线会写进 `state.bindings`，后续不带参数时仍沿用 |
| `--dep 槽=线` | 显式线会写进 `state.bindings`，后续不带参数时仍沿用 |
| `add <产品>@<系列> 名字` | 写进 `state.components`，并立即构建；这是当前项目的持久方案 |

所以不要把 `--component` 当成项目配置：长期默认值改 bundle；当前项目要长期保留某个
组件，用 `add`。`version:` / `--dep` 留下的显式线会优先于 bundle，试完要回到默认时，
显式再指定 bundle 的线，或先把组件 `remove` 再加回，不要以为改 bundle 就会盖掉它。

## 4. 加扩展 / 改默认组件

### 加一个扩展

1. 组件 recipe 放在 `recipes/components/<产品>/<名字>.star`。
2. 如果是有独立源码的组件（external），在 `recipes/catalog.toml` 加版本线、地址和
   sha256；需要让 `catalog update` 跟进时，再加 `recipes/upstream/<名字>.star`。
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
组件，多个组件分多条命令。phprt 不展开组件之间的依赖：需要另一个组件（例如 DOM 需要
`libxml`）时，要把那个组件也写进方案。组件 recipe 里 `needs` 声明的依赖库会自动进入
闭包，不需要手工加进组件列表。

### 改成默认组件

默认启用集合在 `recipes/bundles/<产品>/<系列>.toml` 的 `[default_components]`。
组件被选中时的默认 feature / 依赖转授写在 `[component_presets]`；默认项用 `ref`
引用同名预设，不要再重复写 features / deps：

```toml
[component_presets]
myext = { features = ["foo"], deps = { libcurl = ["ssl"] } }

[default_components]
myext = { ref = "component_presets.myext" }
```

- `ref` 只能是 `component_presets.<同名组件>`。
- `[default_components]` 必须放在 TOML 文件最后；表头之后的裸键都属于它。
- 默认集合只在**首次安装**（还没有 state）时铺进方案。已有项目不会自动补新默认项，
  要用 `add` 加进去。
- `[component_presets]` 只决定组件被选中时用什么 feature，不会让组件默认安装。

### 依赖库的 feature 默认值

依赖库自己的 feature（如 libcurl 的 TLS / zlib / IDN）默认值写在
`recipes/bundles/defaults.toml` 的 `[dep_features]`：

```toml
[dep_features]
libzip = ["compression"]
libcurl = ["ssl", "nghttp2", "zlib", "libidn2"]
libtiff = ["webp", "zstd", "lzma", "jbig", "lerc"]
```

- key 是依赖库的包名；只有这个依赖进入产品依赖图时，默认才生效。
- 产品 / 系列的 bundle 也可以写 `[dep_features]`，按依赖槽覆盖或追加。
- 命令行用 `--component 'curl=dep:libcurl[brotli,ldap]'` 追加，`[-zlib]` 关闭默认项；
  选择会写进 state，后续命令继续生效。

libcurl 的默认集对应 Fedora common 段；`brotli` / `libpsl` / `libssh` / `ldap` /
`gssapi` 只在显式选择时打开，`zstd` 固定关闭。

libtiff 的默认集对应 Fedora 43 的 `libtiff.spec`；`libdeflate` 是 Deflate 的加速
后端，Fedora 不开，只在显式 `dep:libtiff[libdeflate]` 时启用。

### 依赖库的默认变体

产品 / 系列 bundle 的 `[dep_variants]` 按依赖槽指定默认构建成 `shared` 还是
`static`；只在依赖进入本次 managed 依赖闭包时生效，不写入 state：

```toml
[dep_variants]
libxcrypt = "static"
```

优先级为 CLI `--dep <槽>=variant:...` > state 显式 variant > `--static` 意向 >
bundle `[dep_variants]` > link unit 自动推导。`static` 可把自然的 shared 请求改成
static；`shared` 不会把 `--static` 意向降级。例如关掉 nginx 的 `xcrypt` feature 后
libxcrypt 不在闭包里，这条默认值自动忽略；测试 shared 构建用
`--dep 'libxcrypt=variant:shared'`。

## 5. 升补丁 / 加版本线

### 升补丁

只改 `recipes/catalog.toml`，把新补丁加进对应线的数组：

```toml
[openssl]
"3.5" = [
    { version = "3.5.9", url = "...", sha256 = "..." },
    { version = "3.5.10", url = "...", sha256 = "..." },
]
```

- 一条线是补丁数组，默认取版本最大的补丁，和数组顺序无关。
- 旧补丁保留，不要删；显式安装旧版本、`--lock`、`scheme --lock` 都按版本精确查找。
- 升当前系列用 `phprt update php@8.5`，不要靠重复 `install` 追新。

### 加版本线

一条新线至少要同时满足：

1. `recipes/catalog.toml` 有这条线，且每个补丁有真实地址（需要时带 sha256）；
2. 消费方能接受它：
   - 有独立版本线的组件：组件 recipe 的 `LINES` 加上这条线；
   - bundled 组件：`PRODUCT_LINES`（同名依赖）或 `PRODUCT_DEP_LINES`（不同名依赖）
     加上这条线；
   - 产品对依赖的约束：`recipes/products/<产品>/<系列>.star` 的 `LINES`；
3. 如果它要成为默认，再改 `recipes/bundles/<产品>/<系列>.toml`；
4. 跑 `audit` 和完整构建验收。

组件的 `LINES` 线集合必须和 catalog 里同名组件的线一致。不要为了“能配置”加一条没
验证过的线；每条线都要有地址、能构建、能跑目标功能。新增产品系列还要同时有
`recipes/products/<产品>/<系列>.star`、`recipes/bundles/<产品>/<系列>.toml` 和 catalog
里该产品的线。

## 6. 验证

改完 recipes 至少跑：

```bash
phprt audit php@8.5        # 上游开关必须全部处置，未处置退出 1
phprt plan php@8.5         # 只看选线、依赖顺序和构建参数，不写 state
phprt install php@8.5      # 真正构建；失败不写 state
phprt list php@8.5         # installed / pending / available
```

- `audit` 不通过不算改完；新增或修改组件 / 依赖 recipe 后必须跑。
- `plan` 能提前暴露约束冲突、catalog 缺线、版本线不支持当前产品。
- `install` 会下载、解压、编译；失败时看日志末尾和错误信息，不要靠改 state 绕过。
- `list` 只反映方案和安装状态；`--installed` / `--pending` 可以只看其中一类。

只验证下载时可以加 `--downloads`；缓存齐全时可以用 `--offline`。通用参数见
[USER.md](USER.md)。

## 7. 继续阅读

- recipes / bundle / catalog / state 的关系和硬约束：
  [../design/README.md#recipes](../design/README.md#recipes)
- 字段契约：[../design/CONTRACT.md](../design/CONTRACT.md)
- 新增或更新 recipe 的规则：[../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)
- 可复制的完整定制流程：[../agents/EXAMPLES.md](../agents/EXAMPLES.md)
