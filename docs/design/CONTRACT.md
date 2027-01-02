# recipe 契约

Recipe 是 `packages/**/*.star`。三层目标：产品（product）、组件（component）、
依赖库（dep）。`packages/defs.star` 提供 `dep` / `component` / `product` /
`product_profile` / `mode` / `runtime` / `feature` 构造函数；校验全部在 Rust 侧。

目录固定为：

```text
packages/
├── product/<产品>/<产品>.star          # 含 ext/*.star 内置组件
├── components/<产品>/<名字>/<名字>.star
├── dep/<名字>/<名字>.star
├── tools/<名字>/<名字>.star
└── defs.star

bundles/
├── platform/fedora43.toml
└── product/<产品>/<产品>@<系列>.toml
```

- 每个包目录用 `package.toml` 声明身份、入口和角色；`source.toml` 声明版本线、下载
  地址、sha256 和查询规则（`[upstream]`，或版本线引用的 `[upstreams.<名字>]`）。
- 产品 Recipe 的 `TARGET` 必须是 `product(...)` dict，不能是函数；补丁、下载地址由
  `source.toml` 注入。
- 组件 Recipe 的 `TARGET` 可以是 dict 或 `target(ctx)` 函数。
- 旧 `recipes/` 布局已归档到本机 `old_recipes/`，不参与加载。

一个组件 / 依赖 recipe 可以写成两种形式：

```python
# 静态 dict
TARGET = dep(...)

# 依赖注入：Rust 先解析版本线，再带着 ctx 调用
def target(ctx):
    ...
    return component(...)

TARGET = target
```

`ctx` 由 Rust 注入：

```python
{
    "product": "php",
    "product_series": "8.5",
    "product_version": "8.5.12",
    "bindings": {"openssl": "3.5", "swoole": "6.2"},
    "deps": {
        "openssl": {"line": "3.5", "version": "3.5.9", "url": "...", "sha256": "..."},
        "libcurl": {"line": "8.23", "version": "8.23.0", "url": "...", "sha256": "..."},
    },
    "self": {"line": "6.2", "version": "6.2.5", "url": "...", "sha256": "..."},
    "is_bundled": False,
    "host": {"id": "fedora", "family": "rpm"},
}
```

- `bindings` 的 key 是依赖槽，值是**包线**（provider 填槽时也是包线，如 `2.3`）；
  `deps.<槽>` 的 `line` 同样是包线。
- `self` 是当前 recipe 同名包的 `source.toml` 记录；bundled 组件没有记录，为 `None`。
- `is_bundled` 由产品包 `package.toml` 的 `[component_recipes]` 与 `core_components` 推导；dep / product 恒为
  `False`。
- `host` 是**构建宿主**的发行版事实：`id` 取 `/etc/os-release` 的 `ID`（小写，
  如 `fedora` / `debian`），`family` 只分 `rpm` / `deb`，认不出时为空。
  它只用来选跟系统路径有关的构建参数（`packages/dep/openssl/openssl.star` 按 family 选
  `--openssldir`）；兼容性判断走 `requires` / `LINES`，不写在 `target(ctx)` 里。
  展开后的参数进构建签名，换发行版会重编对应节点。
- 版本号、下载地址、sha256 都从 ctx 取，recipe 不写死。
- bundled 组件用 `ctx["product_version"]` 作为自己的版本，url/sha256 留空；
  external 组件用 `self` 的版本和下载地址。

## 1. 版本关系

产品与依赖库版本的对应关系属于**产品 recipe 和组件 recipe**，不属于 dep。

### 组件自己的版本线：`LINES`

有独立版本线的组件（如 swoole、lua-nginx-module）声明：

```python
LINES = {
    "6.2": {
        "product": ["8.4", "8.5", "8.6"],           # 这条线支持哪些产品系列
        "openssl": ["1.1.1", "3.0", "3.5", "4.0"],  # 依赖允许的线（可选）
    },
}
```

- `product` 必填且非空。
- 除了 `product`，其他 key 都当作依赖约束：依赖名 → 允许的版本线。
- 如果声明了 `LINES`，线集合必须和 `catalog` 里同名组件的线完全一致。

### 产品自己的版本线：`LINES`

产品 recipe 也可以用 `LINES` 约束依赖线，不需要 `product` 键：

```python
# products/nginx/1.29.star
LINES = {
    "1.29": {
        "openssl": ["3.0", "3.5", "4.0"],
        "pcre2": ["10.49"],
    },
}
```

### bundled 组件的依赖线：`PRODUCT_LINES`

`component:openssl` 没有自己的版本线（版本跟 PHP 走），用 `PRODUCT_LINES` 声明
“这个 PHP 的 openssl 组件允许哪些 OpenSSL 库线”：

```python
PRODUCT_LINES = {
    "7.4": ["1.1.1"],
    "8.5": ["1.1.1", "3.0", "3.5", "4.0"],
}
```

- key 必须是该产品的 catalog 系列。
- value 里的线必须存在于 catalog 的同名组件（`component:openssl` → `openssl`）。
- 只在选中该组件时参与约束：未选中时不构建它的 preset spec，也不要求依赖已绑定。

### 没有同名依赖的 bundled 组件：`PRODUCT_DEP_LINES`

gd 这类内置组件依赖多个不同名字的库，不能写 `PRODUCT_LINES`。用
`PRODUCT_DEP_LINES` 按产品系列列出每个依赖允许的线：

```python
# components/php/gd.star
PRODUCT_DEP_LINES = {
    "8.5": {
        "zlib": ["1.3"],
        "libpng": ["1.6"],
        "jpeg": ["3.1"],
        "webp": ["1.6"],
        "aom": ["3.12"],
        "avif": ["1.3"],
        "freetype": ["2.13"],
    },
}
```

- 内层 key 是依赖槽：同名 `dep/*.star`，或 provider 声明能填的槽（如 `jpeg`）。
  允许的线取同名包的 catalog 线与 provider 的 `PROVIDES` 逻辑线的并集。
- 只在选中该组件时参与约束，和 `PRODUCT_LINES` 一样进入依赖线交集；未选中时
  `deps` 里的依赖不要求已经绑定。

### dep 不写产品关系

`dep` recipe 禁止声明 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES`。OpenSSL、
libcurl、nghttp2 与 PHP 没有直接关系；哪个 PHP 能用哪条 OpenSSL 线，由消费它的组件
或产品决定。

`target(ctx)` 只负责构建参数，不判断能不能配。

### 平台声明：`PLATFORM` / `LINES.platform` / `requires.platform`

Recipe 可以声明上游软件或 Feature 的原生目标限制：

```python
# 整个 recipe
PLATFORM = 'cfg(target_os = "linux")'

LINES = {
    "1.0": {
        "platform": 'cfg(target_arch = "x86_64")',
        "product": ["8.5", "8.6"],
        "openssl": ["3.5", "4.0"],
    },
}

feature(
    configure = ["--enable-simd"],
    requires = {
        "product": ["8.5", "8.6"],
        "platform": 'cfg(target_arch = "x86_64")',
    },
)
```

- 只允许 `target_arch`、`target_os`、`target_family`、`target_pointer_width`、
  `target_endian`、`unix`、`windows`；发行版条件只用于 Bundle。
- 产品 Recipe 的 `PLATFORM` 在产品 metadata 加载后立即检查。
- 组件 / 依赖 Recipe 的 `PLATFORM` 只在节点进入最终依赖图后检查；预加载不报错。
- 工具 Recipe 的 `PLATFORM` 在工具实际被解析使用时检查。
- 自动选线先排除当前平台不支持的 `LINES.<线>`；CLI / State / Bundle 显式指定不支持
  的线直接报错，不静默换线。
- `Feature.requires.platform` 参与 Feature 可用性检查；dep 的 feature 只允许
  `requires.commands` 和 `requires.platform`。

## 2. source（版本数据）

`packages/**/source.toml` 存“源码段 + 线 → 这条线的全部补丁（version / url / sha256）”
和查询规则（单个 `[upstream]` 默认规则，或 `[upstreams.<名字>]` + 线内
`upstream = "<名字>"`）：

```toml
[versions."8.4"]
artifacts = [
  { version = "8.4.13", url = "https://www.php.net/distributions/php-8.4.13.tar.gz" },
  { version = "8.4.14", url = "https://www.php.net/distributions/php-8.4.14.tar.gz" },
]

[upstream]
url = "https://www.php.net/releases/index.php?json&version={line}"
link = "\"filename\":\"(?P<link>php-[0-9.]+\\.tar\\.gz)\""
version = "php-(?P<version>[0-9]+(?:\\.[0-9]+)*)\\.tar\\.gz"
join = "https://www.php.net/distributions/{link}"
```

- 源码段名由 `package.toml` 的 `catalog` 或按类型默认生成：Product 默认逻辑产品名，
  Component 默认 `{product}-{name}`，Dep / Tool 默认 `name`；同名产品的多个 Package
  按版本线合并成只读 `Catalog`。
- 每条线是一个非空数组，数组里每个元素必须有 `version` 和 `url`；
  版本号在同一条线里不能重复。
- 默认选择取数组中**最大版本**（数字段逐段比较），和数组顺序无关。
- `--lock`、显式补丁（`install php@8.4.13`、`--dep openssl=3.5.8`）按版本精确查找。
- 新的补丁直接加进数组，旧补丁保留不删。
- 查询规则默认写在顶层 `[upstream]`。需要按版本线使用不同规则时，在
  `[upstreams.<名字>]` 定义具名规则（字段仍是 `url` / `link` / `version` / `join`），
  版本线写 `upstream = "<名字>"` 引用；找不到名字直接报错，不静默回退。线内没写时
  继承同文件顶层 `[upstream]`；两者都没有时该线没有更新规则。多条线可共享同一个
  具名规则。完整示例见 `packages/dep/libpq/source.toml`（18 / 19 线分别用 `pg18` /
  `pg19`，正则限定 18.x / 19.x）。
- 同逻辑名多个 `source.toml` 按版本线合并，每条线使用自己所在文件的规则，不再要求
  各文件的 `[upstream]` 一致。
- `url` 写上游最终地址；跳转链路用注释记录，判定规则见 [ADD-RECIPE.md](ADD-RECIPE.md)。
- 不写产品兼容性、不写构建参数。
- 补丁更新只改 `source.toml`。

provider 包用另一份源码填某个依赖槽（如 `zlib-ng-compat` 填 `zlib`）。源码段是
`zlib-ng`，包名是构建变体，两者的对应由 `package.toml` 的 `catalog = "zlib-ng"` 声明，
见 §4.1。

## 3. bundle

默认配置分 Platform Bundle 和 Product Bundle，优先级 **Product > Platform**：

| 层 | 文件 | 选择方式 | 作用 |
|---|---|---|---|
| Platform | `bundles/platform/*.toml`（如 `fedora43.toml`、`debian13.toml`） | `PlatformBundleIndex` 按 `--platform-bundle <name>`、`state.platform_bundle`、唯一 `default = true` 选择 | 跨产品共享的依赖默认与工具链偏好 |
| Product | `bundles/product/<产品>/<产品>@<系列>.toml`（default Tag）或 `<产品>-<tag>@<系列>.toml`（非 default Tag） | `ProductBundleIndex` 按安装目标的 `target_name + series` 选择 | 该产品形态的默认值和覆盖项 |

- Product Bundle 固定 Header 为 `product` / `series` / `package_name` / `tag`；
  `product` 是逻辑产品，`package_name` 引用 Product Package 的自然定义名（不是手写 id），
  按 `(package_name, series)` 定位并由逻辑 `product` 校验；`tag` 是产品形态标识。
- Product Bundle 禁止旧字段 `name` / `default` / `package`；`tag` 不允许为空，只允许
  小写 ASCII 字母、数字和单个连字符（不能首尾或连续连字符），`default` 是保留 Tag。
- 文件名必须与 Header 一致：`tag == "default"` 用 `{product}@{series}.toml`，非 default
  用 `{product}-{tag}@{series}.toml`；文件所在目录名等于 `product`。仓库检查由
  `scripts/check-bundles.py` 负责；运行时 `ProductBundleIndex` 从 Header 读取身份，
  不从文件名推断，只校验目录。
- `ProductBundleIndex` 扫描 `bundles/product/**/*.toml` 的全部文件的 Header，不做内容
  解析；校验 Header、标识符、目录、按 `(package_name, series)` 查 Product Package
  引用（存在、类型 product、逻辑产品一致、支持该 series），以及
  `product+series+tag` 和 `target_name+series` 唯一性，提供 `filter(product, series)`、
  `entries_by_target(target_name)`、`resolve(target_name, series)`。没有 default Bundle
  的系列不会阻断命令；选中的非 default Bundle 进入 `BundleLayers` 后做完整系列校验。
- 安装目标由统一函数生成：`generate_target(product, tag)` 在 default 时为 `product`，
  否则为 `{product}-{tag}`；完整安装目标是 `target_name@series`。用户写显式补丁版本时，
  先按 `target_name` 枚举候选 Bundle，再用候选 `(package_name, series)` 对应 Product Package
  的逻辑产品 / catalog 判断补丁归属，必须唯一命中；不按逻辑 Product 猜测。`default` 只是
  目标生成规则，不再自动选择默认 Bundle。
- Platform Bundle 使用 `name` / `default` 字段；`PlatformBundleIndex` 扫描
  `bundles/platform/*.toml`，只读取 Header 并校验 `name` 唯一、名字是合法标识符。
  选择优先级为 CLI `--platform-bundle <name>` > `state.platform_bundle` > 唯一
  `default = true`；没有 `default = true`、多个 `default = true`、找不到指定名字或
  `name` 重复都明确报错。Platform Bundle 不引入 Tag、不参与安装目标身份和 state 路径。
- Platform Bundle 只选择共享默认值（依赖线、`[dep_options]`、toolchain、Strip 策略），不改变
  `[target...]` 的平台条件；平台条件仍由当前执行环境的 `PlatformContext` 判断。
  安装 / 首次写入方案时把选中的名字写进 `state.platform_bundle`，后续命令沿用；
  已安装实例切换需要 `install --reinstall --platform-bundle <name>` 或
  `install --reset --platform-bundle <name>`，`plan` / `graph` 可只预览。
  `scheme` / `scheme --lock` 的命令末尾导出 `--platform-bundle <name>`，`show` 输出
  `platform-bundle` 行，`available` 无过滤时列出全部 Platform Bundle。
- `BundleLayers::load_package` / `load_package_selected` 只加载选中的 Platform Bundle
  条目和 Product Bundle 条目；未选中的 Platform Bundle 不解析内容。
- PHP 的 Product Bundle 可在 `[sapi]` 表额外写 `entry`，覆盖选中 sapi 条目的入口名模板
  （例如 `php-zts-embed@8.6.toml` 写 `entry = "myphp-zts-{series}"`，入口仍是条目自带的
  `entry_template`）；只有选中条目本身声明了 `entry` 时覆盖才生效，其他段不允许写 `entry`。
- Platform Bundle 只允许顶层 `[toolchain]`、`[build_environment]`、`[deps]`、
  `[dep_sources]`、`[dep_options]` 和 `[target...]` 下的 `deps` / `dep_options`；出现
  `product`、组件线、产品 Feature、`[component_options]`、`[default_components]`、domain
  或旧表名都直接报错。`[product_build]` 只允许出现在 Product / Series 层。
- Product Bundle 固定布局：Header（`product` / `series` / `package_name` / `tag`）和产品
  `features` 写在 `[product]` 表；外部组件默认线写在 `[components]` 表；组件 Options 写
  `[component_options.<组件>."<作用域>"]`；依赖 / Provider Options 写
  `[dep_options.<槽>."<包@包线>"]`（同名包可简写为 `"<包线>"`）；`[default_components]`
  只保留默认安装集合且必须是文件最后一个表，条目写成 `name = {}`。旧
  `[dep_features]` / `[dep_variants]` / `[component_presets]`、顶层裸 Header /
  component 线 / `features`、以及 `[default_components]` 内联 Options 都被拒绝并给出
  迁移提示。
- Options 作用域：外部组件是组件版本线，bundled 组件是当前产品系列；依赖 / Provider
  按最终 `(slot, package, package_line)` 匹配，逻辑线只参与约束。`[target...]` 命中时
  覆盖 `deps` / `dep_options` / `component_options` / `default_components` / domain；
  未命中块不生效也不告警，但结构 / 作用域错误仍在校验与 `audit` 离选校验中报错。
- `[toolchain]` 有 `compiler` / `compiler_fallback` 和子表 `lto`。`compiler` /
  `compiler_fallback` 表达偏好和有序回退，属于 Preference；`--toolchain` 是 Requirement。
  Bundle 不配置 Linker：Linker 跟随选中的编译器族（`packages/toolchain.toml` 的
  `[compilers.<族>] linker`），用户用 `--linker` 强制指定；写 `linker` /
  `linker_fallback` 报错。空字符串报错。编译器能力表和注入方式在
  `packages/toolchain.toml`，不在 bundle 里。`[toolchain.lto]`
  只允许 `enabled` 布尔值，只作为 Build Environment LTO 的 Platform 默认值；Product LTO
  默认值只由 Product / Series Bundle 的 `[product_build.lto]` 决定。
### Strip 策略

Strip 由 Rust Core 统一处理，Recipe 不声明 Strip 字段。两个范围相互独立：

- **Build Environment Strip**：Platform Bundle 的 `[build_environment.strip]`，作用于
  由 phprt 构建和管理的 Dep、Tool 前缀。
- **Product Strip**：Product / Series Bundle 的 `[product_build.strip]`，作用于
  Product、Builtin / External Extension 安装树以及复制进来的运行时库和静态库。
- Product 不写 `[product_build.strip]` 时使用 Platform 的有效配置作为默认；写了的字段
  按字段覆盖 Platform 默认值。Product 覆盖不反向修改 Build Environment Strip。
- 两个配置入口字段相同：`enabled`（默认 `false`）和 `gnu` 分组下的
  `executable_args`（默认 `--strip-unneeded`）、`shared_library_args`（默认
  `--strip-unneeded`）、`static_library_args`（默认 `--strip-debug`）。
- 参数分 `gnu`（GNU Binutils `strip`）和 `llvm`（`llvm-strip`）两组，字段相同；用哪组由
  本次编译器族的 binutils 组决定（`--toolchain clang` 用 `llvm`，其余用 `gnu`），工具节点
  始终用 `gnu`。未知分组、未知字段、空表、非字符串和空参数都在 Bundle 解析阶段报错。参数按空白拆分，只接受 `--strip-debug` / `--strip-unneeded`
  / `--strip-all`。
- CLI `--strip`/`--no-strip` 只覆盖 Product Strip 的 `enabled`，
  `--strip-build-environment`/`--no-strip-build-environment` 只覆盖 Build Environment
  Strip 的 `enabled`；`scheme` 导出两组显式开关。
- state 顶层 `strip` 保存安装实例的两个有效策略（始终包含 `tool` 和 `gnu` 参数，`llvm`
  参数与默认值不同时写入）；
  旧 state 缺失时已安装实例按关闭处理，尚未安装的 state 按当前 Bundle 默认值解析。
- Build Environment Strip 进入 `tool_signature()` 和 dep `build.json`；Product Strip
  进入产品 marker 的 `inputs_digest_with_linker()`。Strip 失败不写完成标记 / build.json。
- 文件按内容分类：ELF `ET_EXEC` 和 PIE 用 `executable_args`，普通 `ET_DYN` 用
  `shared_library_args`，非 thin ar 归档用 `static_library_args`；符号链接、目录、
  `ET_REL`、thin archive 和其他文件跳过。硬链接按路径逐个处理，不按 inode 去重。

### LTO 策略

LTO 和 Strip 一样按作用域拆开，两个开关相互独立，具体参数按编译器族写在
`packages/toolchain.toml` 的 `[compilers.<族>.lto]`：

- **Build Environment LTO**：Platform Bundle 的 `[toolchain.lto].enabled`，作用于由
  phprt 构建的 Dep（工具节点不注入 LTO）。Product Bundle 的 `[product_build.lto]`
  不修改它；Platform 开关也不会自动打开 Product LTO。
- **Product LTO**：只由 Product / Series Bundle 的 `[product_build.lto].enabled` 决定
  默认值，作用于 Product、组件和扩展；不写该表时默认关闭，不读取 Platform Bundle
  的 `[toolchain.lto]`。需要默认开启的产品（如 nginx、GreatSQL）在自己的 Product
  Bundle 写 `[product_build.lto] enabled = true`；PHP 的 Product Bundle 不配置该表，
  默认关闭，显式 `--lto` 才开启。
- 两个入口都只允许 `enabled` 布尔值，未知字段、空表或非布尔值在解析阶段报错。
- 两个作用域各自按优先级解析：
  - Product LTO：CLI > `state.lto.product.enabled` > Product Bundle > 关闭；
  - Build Environment LTO：CLI > `state.lto.build_environment.enabled` > Platform Bundle > 关闭。
  CLI 在 `install` / `update` / `plan` 接收，`add` / `remove` 沿用 state：
  - `--lto` / `--no-lto` 只覆盖 Product LTO；
  - `--lto-build-environment` / `--no-lto-build-environment` 只覆盖 Build Environment LTO。
  `--reinstall` 保留两组 state 策略，`--reset` 重新采用 Bundle 默认。旧 state 缺失
  `lto` 的已安装实例两个作用域都按关闭处理；v15 的单一 `lto.enabled` 迁移为两个作用域
  都取旧值。`scheme` / `scheme --lock` 导出两组显式开关。
- 当前只有 `[compilers.gcc.lto]`：`compile`、`link`、`archive_tool`、`ranlib_tool`（可选）、
  `allowed_linkers`、`excluded_arches`（可选）；`compile` 非空，字段缺失、空值或未知字段
  报错。首期配方为 `compile = ["-flto=auto", "-ffat-lto-objects"]`、`link = []`、
  `archive_tool = "gcc-ar"`、`ranlib_tool = "gcc-ranlib"`、
  `allowed_linkers = ["system", "bfd", "mold"]`、`excluded_arches = ["riscv64"]`。平台默认
  在排除架构上自动关闭，`plan` 文本输出 `reason`（JSON 字段 `note`）；显式开启该作用域在该架构上报错。GCC 启用时
  探测 `liblto_plugin.so` 并以文件名 + 内容摘要进入身份，找不到则报错。
- 启用时按当前默认编译器族查找配方；当前编译器不是 GCC、没有该族配方或 Linker 不在
  `allowed_linkers` 时，解析阶段报错并提示关对应作用域。
- recipe 顶层 `lto` 只允许 Product / Dep Recipe，取值为字符串 `"on"` / `"off"` /
  `"self"`，省略等价于 `"on"`；组件、工具、布尔值和其他字符串报错。`toolchain(...)`
  只声明编译器档位，不再接受 `lto` 字段。
  - Product `"off"` 声明产品不支持 LTO：Product LTO 有效开启时解析期报错并提示
    `--no-lto`，不阻止 Build Environment LTO 为依赖启用。
  - Dep `"off"` 只关闭该节点（如 libaio 的 `.symver` 内联汇编与 GCC LTO 不兼容）：
    不注入 LTO，其他依赖仍按 Build Environment LTO；不报错、不关闭全局开关。
  - `"self"` 声明 recipe 管理上游 LTO 开关：recipe 通过 `ctx["lto"]` 读取当前作用域
    策略（Product Recipe 为 Product LTO，Dep Recipe 为 Build Environment LTO），
    组件和工具没有 `ctx["lto"]`。phprt 不向该节点注入 LTO 的 CFLAGS / CXXFLAGS /
    LDFLAGS 或 `AR` / `RANLIB`，但仍按开启记录有效 LTO，并校验编译器族 / Linker / 插件。
    Strip 与注入方式相同（见下条）。GreatSQL 用 `lto = "self"` 按 `ctx["lto"]` 传
    `-DWITH_LTO=ON/OFF`。
- LTO 开启时静态库按成员格式 Strip，不区分编译器族、`lto` 方式或位置：Strip 前只读
  ar 成员头和内容开头 4 字节；成员都是 ELF（普通对象、GCC / Clang 的 fat 或 slim
  对象）时 `--strip-debug`，保留 `.gnu.lto_*` / `.llvm.lto`；有 LLVM bitcode 成员
  （文件头 `BC\xC0\xDE`，如 GreatSQL 在 Clang 下只加 `-flto`）时整个归档跳过，不打印到终端，
  在该节点构建日志（`build/logs/<节点>.log`）末尾追加
  `strip: <路径> 有 N 个 LLVM bitcode 成员，不是 ELF，跳过（保留 LTO 内容）`。
  LTO 关闭时出现 bitcode 成员报错。其他 Strip 失败照样报错。可执行文件和共享库照常按
  配置 Strip。
- PHP 7.4–8.6 的产品 recipe 声明 `lto = "on"`，PHP 的 Product Bundle 不配置
  `[product_build.lto]`，Product LTO 默认关闭，显式 `--lto` 才启用。
  PHP 8.6 由 php-src 的 `Zend.m4` 在检测到 configure 可见的 `-flto` 时自动向
  `LDFLAGS` 追加当前架构的 `-ffixed-*`；PHP 7.4–8.5 在 `_profile.star` 的
  `php_lto_profile(ctx)` 中只在 `ctx["compiler"] == "gcc"` 时按 `ctx["lto"]` 和
  `ctx["platform"]["triple"]` 用
  `extend_profile(..., env = {"LDFLAGS": ...})` 追加同类参数（x86_64 为
  `-ffixed-r14 -ffixed-r15` 等），不支持的架构在 recipe 求值期报错。PHP 7.4–8.5
  的 `php_lto_prepare(ctx)` 还会在 LTO 开启时修补源码 `build/ltmain.sh`，给旧版
  libtool 1.5 的共享链接透传列表加入 `-flto*` / `-ffixed-*` / `-fno-lto`（供
  shared opcache、共享扩展和 phpize 生成的 libtool 使用）。两种方式都保持 Zend
  HYBRID VM 的 GCC 全局寄存器开启并让其参与 LTO。Clang 下 Zend 不用全局寄存器（configure 检测为 no），x86_64 的 clang
  也不认 `-ffixed-r14`，所以只注入 Clang 的 thin LTO 配方，不加 `-ffixed-*`。Clang 开 LTO
  时 PHP profile 还设置 `ax_cv_have_func_attribute_ifunc=no`：Clang 19 / 21 的 LTO 在
  链接“同一单元里被取地址的 ifunc”（mbstring UTF-16 过滤器）时段错误，关掉 ifunc 后
  PHP 在 MINIT 里按 CPU 选函数指针。
- `ctx["lto"]` 进入声明缓存键；LTO 策略变化会重新求值声明。元数据阶段在策略解析前按
  false 求值，之后的目标解析使用带两个作用域实际策略的声明缓存。
- `ctx["compiler"]` 是本次目标节点的编译器族名（`gcc` / `clang`），所有角色都有；
  未显式选择编译器时为 `gcc`。它按请求的首选族求值；Bundle 回退最终选中别的族时，
  phprt 按实际族重新求值一次声明，不用一个族的声明构建另一个族。它进入声明缓存键。
  只用于构建参数（如 PHP 的 `-ffixed-*`），兼容性仍用 `compiler_conflicts` /
  `toolchain(...)` 档位声明。
- 启用的 Product 配方注入产品、组件、扩展的 `CFLAGS` / `CXXFLAGS` 与 `LDFLAGS`；
  启用的 Build Environment 配方注入 Dep 的同类环境；`lto = "self"` 的节点不注入。
  其余节点按配方设置 `AR=<archive_tool>`，`ranlib_tool` 非空时设置
  `RANLIB=<ranlib_tool>`；工具节点不注入。LTO 开启的作用域里，产品树 / 依赖前缀里的 `.a` 静态库固定用 `--strip-debug`（GNU `strip` 或 `llvm-strip`，按编译器族），忽略配置的 `static_library_args`：只去调试信息，保留 fat 对象里的 LTO 段（`.gnu.lto_*` / `.llvm.lto`），这些库之后被链接时仍能参与跨库 LTO；`--strip-unneeded` / `--strip-all` 会删掉 LTO 链接需要的符号，LTO 时不用；
  可执行文件和共享库仍按各自有效 Strip 策略处理。
- Product LTO 身份（开关、配方参数、模式、编译器版本、插件内容摘要）进入产品 marker
  的 `inputs_digest_with_linker()` 和产品缓存键；Build Environment LTO 身份进入依赖
  `build.json`、依赖 `build_id` 和构建缓存。依赖 `build.json` 写结构化 `"lto"` 对象：
  关闭为 `{"enabled": false}`；开启写 `enabled`、`mode`（`"on"` 或 `"self"`）、
  `family`、`compiler`、`compile`、`link`、`archive_tool`、`allowed_linkers`，
  `ranlib_tool` / `plugin` 非空时写入。`self` 节点仍记录平台配方能力字段，但实际构建
  不注入这些参数。`plan` / `plan --json` 输出 `lto` 对象，含 `product` 与
  `build_environment` 两个子段，每个子段字段同本节的启用/来源/配方信息。

### 编译器 wrapper 策略

phprt 把依赖的 `-I` / `-L` / rpath、LTO 参数和 `-fuse-ld=` 交给编译器有两条路径：
**wrapper**（phprt 以 `cc` / `gcc` / `c++` / `g++` / `clang` / `clang++` 的名字运行，在每次编译器
调用上加参数）和**环境变量**（`CPPFLAGS` / `LDFLAGS` / `CFLAGS`，CMake 另加
`-DCMAKE_*_LINKER_FLAGS`）。两条路径都保留；每个节点单独推导。

- **默认**：和 LTO 一样分两个作用域，只允许 `enabled` 布尔值，不写都是开。
  - Platform Bundle `[toolchain.ccwrap].enabled`：依赖库。
  - Product / Series Bundle `[product_build.ccwrap].enabled`：产品和组件；不读 Platform 的值。
- **recipe 约束**：product / dep / component recipe 顶层 `ccwrap = "required"`（只能走 wrapper）或
  `"forbidden"`（只能走环境变量），不写两种都行；其他取值报错，tool recipe 写了报错。
- **推导**：约束优先，默认让步；默认被约束推翻时输出一行 `注意: <节点>：...`，不影响退出码。

  | recipe | 默认开 | 默认关 |
  | --- | --- | --- |
  | 不写 | wrapper | 环境变量 |
  | `required` | wrapper | wrapper，提示 |
  | `forbidden` | 环境变量，提示 | 环境变量 |

- 工具节点、预编译包始终走环境变量。
- meson 构建的节点：meson 安装时会删掉它看不到的 rpath（wrapper 加的），所以
  `packages/buildflow.toml` 写了 `[flow.meson.ccwrap] tool_feature = "keep_rpath"` 才能走 wrapper：
  推导同上表，走 wrapper 时用带 tool feature `keep_rpath` 的 meson（自建，补丁
  `packages/tools/meson/patches/keep-rpath-1.13.patch` 让 meson install 不改写 rpath），走环境变量时用
  不带补丁的 meson（宿主优先）。同一次构建里两种 meson 按节点各用各的，目录并存。没有这段配置时
  meson 节点只走环境变量，声明 `required` 报错。`[flow.<其他>.ccwrap]` 报错：autoconf / cmake / script
  能走 wrapper 是事实，不配置。
- 产品节点合并产品 recipe 和 fold 组件的声明（同一次编译）：`required` 和 `forbidden` 同时出现报错，
  错误里写出冲突的两个节点。standalone 组件自己推导。
- 不进签名、不进 state、`scheme` 不导出：签名用原样的节点环境算，执行前才把参数挪给 wrapper。
- `plan` 每个节点输出 `ccwrap     wrapper` / `env`（JSON 字段 `ccwrap`）；fold 组件不单列。

### 依赖变体

依赖的共享 / 静态形态不再由全局开关决定，而是按 link unit 推导：

- 主 unit（产品 + fold 组件）由 `--static` / `state.default_static` 决定，只有
  static 和 shared 两种。
- 本次 CLI 显式 `mode:shared` 或 recipe 只声明 shared 的组件是独立 link unit，
  恒为 shared；bundle / state 记住的默认 `mode:shared` 会被 `--static` 改成 static。
- 每个 dep 的实际变体是所有 unit 依赖闭包请求的并集；变体沿依赖边传播。
- bundle 的 `[dep_options.<槽>."<作用域>"] variant` 是默认值：`static` 把自然的 shared
  请求改成 static，`shared` 只作为默认值、不把 `--static` 意向降级；CLI/state 的显式
  `variant:` 优先。作用域必须匹配最终 Provider / 包线。
- 组件可以声明 `constraints`（`conflicts()`），禁止父产品主 unit 以某个链接方式
  构建点名的 dep（例如 nginx 的 dynamic 模块要从主程序解析 pcre2 符号），或禁止
  父产品使用某个线程模型（例如 `parallel` 禁止 NTS PHP）。这是声明，不是默认行为：
  本次选择命中时在求解阶段直接报错，不会自动换成别的变体或线程模型；默认的 shared
  请求天然满足只禁止 static 的规则。编进产品本体的 mode（如 nginx `static`）不声明
  这条。`remove` 时组件已从选择中移除，不触发自身约束。
- 一个变体对应一个真实前缀 `opt/<包名>-<版本>-<8 位 build_id>` 和一份 `build.json`；
  `build.json` 的 `variant` 参与 `build_id`。不再有 `static+shared`、`separate_builds`
  或静态链接视图。
- dep 只声明一种变体时按声明构建（显式能力）；两种都不声明表示不区分变体：
  只构建一次，`build.json` 的 `variant` 为空，不做库形态清理、不加 `-fPIC`。
- `build.json` 还记录 Build Environment Strip：未启用写 `"strip": {"enabled": false}`；
  启用时写 `enabled`、`tool: "gnu"` 和三个参数。该字段参与 `build.json` 的 sha256 /
  `build_id`，策略变化不复用旧 opt 条目。
- `build.json` 还记录 Build Environment LTO：关闭写 `"lto": {"enabled": false}`；开启写
  `enabled: true`、`mode`（`"on"` 或 `"self"`）、`family`、`compiler`、`compile`、`link`、
  `archive_tool`、`allowed_linkers`，非空时带 `ranlib_tool` / `plugin`。该字段同样参与
  `build.json` 的 sha256 / `build_id`。
- 不区分变体的 dep（纯数据包，如 Lua 库）没有 `.a` / `.so`；它展开 `{dep:X}` 时
  按主 unit 的变体取依赖前缀。
- static 变体在 `CFLAGS` / `CXXFLAGS` 里追加 `-fPIC`，保证 `.a` 能链进共享库；
  shared 变体不加。自写 Makefile 不读这两个变量时（如 LuaJIT 只读
  `TARGET_CFLAGS`），recipe 必须自己把 `-fPIC` 传给构建；否则 static `.a` 链进
  `.so` 会报 `relocation ... can not be used when making a shared object`。

- `[dep_sources]` 是依赖槽 -> 默认来源（`managed` / `bundled` / `system`）；三层沿
  Global -> Product -> Series 覆盖。只有消费边用 `need()` 声明了来源的槽才参与来源
  选择；没有声明的槽保持 managed-only，裸 `needs` 字符串不接受 `source:`。
- 来源解析链：**CLI > state > bundle**。消费边只允许一个来源且三层都没有默认时
  直接用；允许多个来源但没有默认时直接报错，不猜。产品 recipe 的 `need()` 在
  选线前可见；组件 recipe 的 `needs` 要等 `target(ctx)` 求值后才可见，所以组件边
  唯一来源不是 managed 时必须把默认写进 bundle，避免为了推断去加载 dep recipe。
- 非 `managed` 的槽等价于没有这个依赖：不选线、不加载 dep recipe、不下载 / 解压 /
  构建，也不生成节点。`[deps]` 里的线只对 managed 有意义；来源不是 managed 时忽略。
  state 只记录显式的来源意图，没有线 / 版本。
- 一个槽只有一个来源。所有激活的消费边取交集；没有 `sources` 的边按 managed-only
  参与交集，冲突直接报错，不自动改写。
- 只有 managed 消费 `LINES` / `PRODUCT_DEP_LINES` 的线约束；非 managed 跳过选线。
- variant 解析链：**CLI 显式 `--dep variant:` > state 显式 variant（作用域匹配）>
  `--static` / `default_static` 静态意向 > 匹配的 bundle `dep_options.variant` > link unit
  自动推导**。bundle 的 `static` 可以把自然 shared 请求改成 static；bundle 的 `shared`
  不把 static 意向降级。显式 variant 覆盖该 dep 的所有消费者；bundle 默认值不写入 state。
- `[dep_options]` 的槽名必须是真实依赖槽；Provider 块必须对应包线确实声明提供该槽；
  变体名不在 Recipe 能力里或块引用不存在的 feature 时，在求解 / 离选校验中报错并指出
  来源，不静默 fallback。

消费边的写法：

```python
needs = [
    "libaio",                       # 裸字符串 = managed-only 简写
    need(
        "icu",
        sources = ["bundled", "managed", "system"],
        configure = {
            "bundled": ["-DWITH_ICU=bundled"],
            "managed": ["-DWITH_ICU={dep:icu}"],
            "system":  ["-DWITH_ICU=system"],
        },
    ),
]
```

`need()` 必须写 `sources`；`configure` 要覆盖每个来源，参数追加到消费方自己的
configure 之后。非 managed 的参数不能包含 `{dep:名字}`（没有前缀可展开）。
dep recipe **不声明来源**；能力属于使用它的产品 / 组件。
## 2.1 Options 与特性开关

Bundle 只声明默认值与能力约束，Recipe 只声明能力和 `requires`，Rust Core 负责合并、求解
与严格校验。三层的 Options 块：

- `[component_options.<组件>."<作用域>"]`：`mode`、`features`、`deps`
  （`deps = { 槽 = ["feature"] }` 按槽覆盖，`[]` 清除）、`component_deps`
  （`component_deps = { 组件 = ["feature"] }` 把 feature 转给 PHP 组件依赖；空数组
  仍表示选中该组件集成、只是不转发 feature，同名后层覆盖前层）。
- `[dep_options.<槽>."<包@包线>"]`：`variant`、`features`；同名包可简写 `"<包线>"`。
- `[default_components]` 只声明默认安装集合（条目 `name = {}`），不承载 Options。
- 现有 `[dep_features]` / `[dep_variants]` / `[component_presets]` 和
  `[default_components]` 内联选项已移除，不保留双语义兼容层。

匹配与优先级：

- Options 不能先合并再选线。最终 Selection 固定后，按当前作用域匹配块，按
  **Platform -> Product -> State 显式 -> CLI 显式** 合并字段；`component_options` /
  `dep_options` 的 `features` 用集合表达式在低层结果上求值（`name` 开、`-name` 关、
  `-*` 先清空低层结果）；`features = []` 报错，清空写 `["-*"]`。容器内层之间 Product 覆盖 Platform；同层多个命中
  `[target...]` 的标量冲突报错，集合叠加。
- 旧作用域 / 旧 Provider / 非 `managed` 来源的块不生效也不告警；换线、换 Provider 后
  上层显式 State Options 不继承，成功同步后清理旧块。
- 未知 feature / mode / variant 名始终报错。名字存在但 `requires` 不满足时：CLI / State
  显式选择在 Plan 阶段报错并说明条件；Bundle 默认告警并丢弃该 feature，不引入 `needs`。
- 组件 `deps` 转发按最终依赖槽、Provider 和包线校验；Bundle 默认转发条件不满足告警
  丢弃，CLI / State 显式转发报错。`component_deps` 转发按目标组件及其 feature 校验：
  目标组件未由组件 needs 带入本次方案时，Bundle 默认转发告警丢弃，CLI / State 显式
  转发报错；目标 feature 的 `requires` 条件同样按来源决定丢弃或报错。
- Options 解析阶段校验全部块的表结构、作用域格式、对象 / 槽 / Provider 包线是否存在，
  不依赖当前 Plan 闭包；`phprt audit` 对全部 Bundle（含未选中线和未命中 target 块）执行
  离选校验，检查 Recipe 能力名、变体、转发可达与 `requires` 声明结构。

依赖的默认 Feature：

- 默认值来自匹配作用域的 `[dep_options.<槽>."<包@包线>"] features`；只有依赖进入最终
  managed 图时生效，不写入 state。同层后写的块 / `[target...]` 按合并顺序覆盖上一层。
- 默认值允许 `-名字`：在后层减掉低层默认；同名 feature 以后写的层为准。
- 默认 Feature 的未知名字始终报错；条件不满足时告警并跳过，不拉入它的 `needs`。
- 用户 `--dep 'x=feature:[...]'` / state 是依赖自己的集合表达式，组件 `dep:NAME[...]` 和产品
  recipe 的 `deps` 是请求；都在默认值上加减，`-*` 先清空。

```toml
# bundles/platform/fedora43.toml：跨产品共享
name = "fedora43"
default = true

# Build Environment LTO 默认；Linker 跟随编译器族，不在这里配。
[toolchain.lto]
enabled = true

[deps]
zlib = "zlib-ng-compat@2.3"
jpeg = "libjpeg-turbo@3.1"

[dep_options.libzip."libzip@1.12"]
features = ["bzip2", "lzma", "zstd"]

# 只在 x86_64 开启 SIMD；缺 nasm 时默认告警并跳过。
[target.'cfg(target_arch = "x86_64")'.dep_options.jpeg."libjpeg-turbo@3.1"]
features = ["simd"]
```

产品 / 系列层示例：

```toml
# bundles/product/php/php@8.5.toml
[product]
product = "php"
series = "8.5"
package_name = "php"
tag = "default"
features = []

[components]
swoole = "6.2"
xdebug = "3.5"

[deps]
openssl = "3.5"

[component_options.swoole."6.3"]
features = ["pgsql"]

[component_options.openssl."8.5"]
features = ["argon2"]

[component_options.gd."8.5"]
features = ["jpeg", "webp", "freetype"]

[component_options.zip."8.5"]
deps = { libzip = ["encryption"] }

[dep_options.libxcrypt."4.5"]
variant = "static"

# 默认启用的组件；必须放在文件最后，只保留安装集合
[default_components]
openssl = {}
curl = {}
libxml = {}
```

`[target."<triple>".<字段>]` / `[target.'cfg(...)'.<字段>]` 在同一层内按平台命中共存：

- 允许覆盖的字段：`deps`、`dep_options`、`component_options`、`default_components`，
  以及产品 domain 明确列入白名单的 `sapi.default` / `thread_safety.default` /
  `modules.default`；Platform 层只允许 `deps` / `dep_options`。
- 条件里允许 Target 键和 `distro` / `distro_version` / `distro_like`；Recipe 的作用域
  不允许发行版键。
- 同层多个命中的平台表：集合字段取并集，标量不同则报错并列出各自来源；跨层不冲突，
  严格按系列 > 产品 > 全局覆盖。
- 非当前平台的表仍然校验语法、字段和引用；只是不参与合并。
- `target` 是保留字段，不会进入产品 domain。

- `[product]` 必须同时存在 `product` / `series` / `package_name` / `tag` 且符合 Header /
  标识符规则；`package_name` 必须对应 Package Index 中的一个 Product Package，其逻辑产品与
  `product` 一致、且支持该 `series`。顶层旧裸键一律拒绝。
- `[components]` 只写**有独立版本线的组件**（如 `swoole`、`xdebug`）；值只能是 catalog
  里存在的线或 `{ version, pin }`。bundled 组件（如 `openssl`、`curl`、`libxml`）没有
  自己的版本线，不能写在这里。
- `[product].features = ["名字", ...]`：默认启用的**产品 feature**；名字必须是当前产品
  recipe `features` 的键。不写就是一个都不开，和组件默认集合无关。CLI 的 `--feature`
  和 state 是集合表达式：在这里的默认集合上加减，`-*` 先清空；`--feature=-名字` 可以关掉
  这里的默认项。
- `[deps]` 只写依赖槽，key 必须是同名 `dep/*.star` 或 provider 声明能填的槽；值是该槽
  在 catalog 里的线。bundled 组件的同名库版本写在这里，例如 `openssl = "3.5"` 指
  OpenSSL 库，不是 PHP 的 openssl 组件。
- `[deps]` 的值可以写成 `包@线`，用 provider 包填依赖槽：
  `zlib = "zlib-ng-compat@2.3"`、`jpeg = "libjpeg-turbo@3.1"`。等号左边是依赖槽；
  省略包名时用同名包/唯一候选。provider 包本身不能写在 `[deps]` 的 key 上，也不能
  写在顶层组件表里。
- 顶层组件默认线和 `[deps]` 的值都可以写成表
  `{ version = "...", pin = "..." }`（`[deps.<槽>]` 子表或 inline table）：`version` 仍是原来的
  版本线和版本约束，`pin` 是当前 Bundle 固定使用的精确补丁版本。`pin` 必须属于
  `version` 声明的线，并且能在 catalog 该线里查到；版本不存在或不满足约束时直接报错，
  不静默回落到线内最大补丁。没有 `pin` 时完全沿用字符串写法和现有默认行为。
- `pin` 只影响当前（三层合并后的）Bundle 中声明的依赖 / 外部组件，不影响其他 Bundle；
  它是 Bundle 内对选用补丁的锁定，不是禁用 catalog 更新：`pin` 本身不写入、不修改
  `source.toml`，`catalog update` 仍照常更新该线的上游补丁；install / update / add /
  remove 使用 pin 的补丁，且该依赖不进入本次自动补丁检查，不会在使用时被自动升到线内
  新补丁。它不修改 catalog artifact 定义、不引入全局 pin 配置。跨层按
  Series > Product > Platform 覆盖：后层重写同名的版本线声明但没写 `pin` 时清除前层
  `pin`。解析具体补丁时优先级为 CLI 显式补丁 / `--lock` > Bundle `pin` > 线内最大补丁，
  Bundle `pin` 只在其声明的线与当前绑定线一致时生效。仓库中
  `bundles/product/nginx/nginx@1.30.toml` 留有注释掉的 luajit pin 示例，可供参考。
- 同一个名字不能同时出现在顶层和 `[deps]`。
- `[component_options]` 和 `[default_components]` 都是表；`[default_components]` 必须是
  文件最后一个表，且条目只能是 `{}`（Options 移到 `[component_options]`）。
- `[component_options.<组件>."<作用域>"]` 只在组件被选中时提供默认 `mode` / `features` /
  `deps`，**不会默认安装组件**；外部组件作用域是版本线，bundled 组件作用域必须等于
  当前产品系列。
- 只为当前方案里的组件构建配置；被 `--disable-default-component`（含 `all` 清空的基线）
  关闭或未选中的组件，其 `deps` 引用不要求依赖已经绑定。名字本身仍必须是当前产品系列的
  component recipe。
- `[default_components]` 决定默认安装集合，可以写 bundled 组件，也可以写兼容当前系列的
  外部组件（如 PHP 8.6 的 `ssh2` / `amqp` / `mongodb`）；外部组件按 profile 的 source
  默认 mode 和 `[components]` 默认版本线安装。
- 激活组件的 `needs` / `feature.needs` / `dep_configure` 必须指向已加载、已绑定的依赖；
  缺线时报 `--dep <依赖>=<线>`。未选中组件的同类声明不做运行时检查。
- 组件 `deps` / `component_deps` 转发在最终依赖槽、Provider、包线和方案闭包确定后校验；
  漏写目标槽 / 组件 / feature 报错。`component_deps` 的 Bundle 默认目标不在方案里时
  提示并丢弃，显式 State / CLI 报错；`component_configure` 的 key 必须在顶层
  `component_needs` 或某个 feature 的 `component_needs` 里。
- `component_options` 的 `component_deps` 作用域与 `mode` / `deps` 相同：外部组件用
  版本线，bundled 组件用当前产品系列；`component_configure` 只在 `component:NAME`
  被选中时生效。
- 激活组件的 `component_needs` / `feature.component_needs` 指向的组件必须存在、属于
  当前产品、与当前产品系列 compat 可用；目标未加载或成环在求解阶段报错，未选中
  组件的声明不做运行时检查。
- 选中组件时的 feature 优先级：CLI 显式 `feature:[...]` > State 显式（作用域匹配）>
  `[component_options]` > 空。State 保存的是带作用域的显式 Options，Bundle 默认值不写入
  State；旧 State 迁移为 `migrated` 快照，只在原作用域生效，`show` 会标明来源。
- `[default_components]` 只在首次初始化方案（`active=false`）时 seed。已有方案的项
  不会因为 bundle 新增默认项而自动安装，需要用 `add <安装目标>@<系列> <组件>` 显式加入；
  bundled 组件还要带 `=mode:shared` / `=mode:static`，和普通 `add` 规则一致。
- seed 只发生在最终执行环境的 `run_body`：OCI 的 `buildimages use` / 转发准备只写构建
  环境和 rootfs 家族配置，不提前写入默认组件，也不把 State 标记为 active。

## 3.5 Build Flow

Dep / Tool（非预编译）/ Product 用 `build` 声明构建方式。四个构造函数：

```python
build = autoconf(script="./configure", configure=["--prefix={prefix}"], make=["make", "make install"])
build = cmake(configure=["-DBUILD_SHARED_LIBS=ON"], build_dir="{build}/cmake-build")
build = cmake(configure=[...], build_dir="{build}/libzip-build-{variant}")
build = meson(configure=["-Dtests=false"], targets=[...], install_tags=["devel", "runtime"])
build = script(configure=[...], make=[...])
```

### shared / static 声明

dep 的各种 Flow 都可以额外声明库形态能力；只声明能力，不决定用户选哪种：

```python
build = autoconf(
    configure=["--prefix={prefix}"],
    shared={"on": ["shared"], "off": ["no-shared"], "artifacts": ["lib/libssl.so.3"]},
    static={"on": [], "artifacts": ["lib/libssl.a"]},
)
```

| 字段 | 含义 |
| --- | --- |
| `on` | 选中该形态时追加到 configure 的参数 |
| `off` | 选中另一种形态时追加到 configure 的参数（如 `--disable-shared`） |
| `artifacts` | 该形态的产物，相对安装前缀；允许 `*` 通配（只写在文件名一段） |

- 选择 shared 追加 `shared.on + static.off`；选择 static 追加 `static.on + shared.off`；
  每个变体单独跑一遍 configure。`on` / `off` 空列表表示不追加参数，phprt 不自动
  生成上游参数。互斥的上游开关写进各自的 `on` / `off`，基础 `configure` 只放两种
  形态共用的参数，不要依赖重复选项的先后顺序。
- 依赖按 link unit 请求的变体构建；同一 dep 被 static 和 shared 同时需要时，两次
  构建、两个前缀、两个 `build_id`。没有 `static+shared`，也没有 `separate_builds`。
- CMake 的 `build_dir` 可以写 `{variant}`（如 `{build}/libzip-build-{variant}`），
  每个变体用自己的构建子目录。
- 上游能区分 `.so` / `.a` 的 dep 都应声明 shared / static；只声明一种表示该 dep
  永远按那种形态使用（如 `jbigkit` 只声明 static）。两种都没声明才报错。libxcrypt
  同时声明 shared / static，nginx 与 PHP 7.4～8.1 的 bundle 用
  `[dep_options.<槽>."<作用域>"] variant` 选择 static。
- `Target.artifacts` 只放不随变体变化的产物（头文件、pkg-config、bin）；`.so` / `.a`
  写进对应变体的 `artifacts`，最终产物 = 基础 artifacts ∪ 本变体的 artifacts。
- 只有 dep 能声明 shared / static；`on` / `off` 不能有空参数，`artifacts` 不能为空。
- shared 的 `artifacts` 有两个用途：判定构建完成的产物检查，以及 `product-local`
  布局的**收库白名单**（`deploy_libs` 只复制声明的产物、它们的软链链和指向它们的
  SONAME 别名）。所以它必须覆盖该 dep 产出的**全部**运行时 `.so`：逐个写，或用
  `lib/libfoo_*.so` 这类通配。少写不会构建失败，但 `product-local` 装出来的树会
  缺库，运行时审计才会报错。
- pkg-config 的 `--static` 只给做最终链接、并且要链 `.a` 的节点，用来拿到
  `Requires.private` / `Libs.private` 的传递链接参数：
  - static 的产品 / 组件节点：步骤环境变量 `PHPRT_PKG_STATIC=1`，由 pkg-config 包装脚本补 `--static`；
  - shared 的 dep 节点链接了 static 依赖时（`--type=runtime-lib --deps-variant static`、
    `--runtime-lib '<包>=deps-variant:static'`）：步骤环境设 `PKG_CONFIG="pkg-config --static"`。
    meson、CMake `FindPkgConfig`、autoconf `PKG_CHECK_MODULES` 都按空格拆开这个值
    （2026-12-29 实测，CMake 4.3.2）。
  - static 的 dep 节点不补：它只产 `.a`，不做最终链接；shared 节点链 shared 依赖时也不补，
    避免把 `Libs.private` 里的静态库拉进 `.so`。
- 变体物化进 `build.configure` 和 `build.json`，因此同时进入 `inputs_digest` 和
  `signature()`；换变体是另一个 opt 条目，不覆盖旧前缀。
- 安装后清掉不属于本变体的库文件：上游不管开关同时装 `.a` / `.so` 时（如 bzip2），
  只留下本变体那一份，保证 `-lfoo` 选择唯一。

| Flow | 生成 |
| --- | --- |
| `autoconf` | `script + configure + feature/组件参数`，再按顺序执行 `make` |
| `cmake` | `cmake -S {build} -B <build_dir> -DCMAKE_INSTALL_PREFIX={prefix} + configure + 额外参数`，然后 `cmake --build` / `cmake --install` |
| `meson` | `prepare` 命令（源码目录），`meson setup --reconfigure <build_dir> {build} --prefix={prefix} --libdir=lib --buildtype=plain + configure + 额外参数`，然后 `meson compile -C <build_dir> [targets]` / `meson install -C <build_dir> --no-rebuild [--tags ...]` |
| `script` | 声明的 configure 程序及参数、make 命令 |

- `autoconf.script` 默认 `./configure`；`configure` 不含程序名。
- dep 启用 feature 的追加 `make` 命令排在 Flow 生成的命令之后、变体库清理之前。
- `cmake.build_dir` 默认 `{build}/cmake-build`，必须位于 `{build}` 下，不能是源码目录本身；
  同时用于 configure、build、install。`{variant}` 会展开成 `shared` / `static`，
  每个变体各用独立目录。使用 cmake flow 时 `tools` 必须声明 `"cmake"`。
- `meson.build_dir` 默认 `{build}/meson-build`，规则同 cmake，也支持 `{variant}`。使用
  meson flow 时 `tools` 必须声明 `"meson"` 和 `"ninja"`（Meson 是 Python 程序，上游
  要 Python 时 recipe 自己再声明 `"python3"`）。
  - `--buildtype=plain`：Meson 不加自己的优化 / 调试参数，编译参数只来自环境
    `CFLAGS` / `LDFLAGS` 等（setup 时读取），和 autoconf 一致。
  - `prepare`：setup 之前在源码目录按顺序执行的命令，用于裁掉上游没有选项能关的子目录
    （如 GLib 的 `subdir('girepository')`）；必须幂等，中断续跑时会再执行。步骤标签是
    `prepare`。
  - `targets`：只编这些目标（`meson compile` 的目标名），空表示全部默认目标。
  - `install_tags`：`meson install --tags`，空表示全部；只编部分目标时要配合使用，
    否则 install 会找不到没编的文件。
  - Linker 注入走 `[flow.meson.linker]`（`env` / `LDFLAGS`）。
- Flow 和 recipe 不再声明或执行 `clean`。非 dep 节点（产品、组件、工具）签名变化时，
  上层删除该节点的源码/构建工作目录并重新准备源码：有源码包的从下载缓存重新解压，
  bundled 组件从产品源码重新拷贝，无源码包的建空工作目录；然后执行命令并写新的
  `.phprt-sig`。依赖按 `build_id` 隔离工作区、由 `build-session` 恢复，不依赖签名清理。
- Component 不允许声明 `build`；它的构建方式仍由产品 profile 的 `modes[].steps` 声明。
- 预编译 Tool 不写 `build`；宿主专用工具（catalog 没有同名条目，如 perl）也不需要。

Executor 只执行 Flow 生成的命令，不再按 `Makefile` / `CMakeCache.txt` 猜清理方式。

## 4. dep

```python
def target(ctx):
    self = ctx["self"]
    return dep(
        name="openssl",
        version=self["version"],
        url=self["url"],
        sha256=self["sha256"],
        needs=[],
        features={
            "ssl": feature(
                needs=["openssl"],
                configure=["--with-openssl={dep:openssl}"],
                disable=["--without-ssl"],
            ),
        },
        build=autoconf(
            script="./Configure",
            configure=["--prefix={prefix}"],
            make=["make", "make install_sw"],
            shared={"on": ["shared"], "artifacts": ["lib/libssl.so.3"]},
            static={"on": ["no-shared"], "artifacts": ["lib/libssl.a"]},
        ),
        desc="OpenSSL 库",
    )

TARGET = target
```

字段：

- `version` / `url` / `sha256` 由 ctx 注入。
- 安装前缀是依赖共享存储里的条目：`<opt>/<包名>-<版本>-<8 位 build_id>`；本地默认
  `.phprt/opt`，全局默认 `~/phprtopt`。详见 [DEP-STORE.md](DEP-STORE.md)。
- 禁止产品 / 组件字段。
- `tools` 是这个依赖构建时需要的工具，如 `["cmake"]` 或
  `[tool("nasm", min = "2.13")]`；宿主满足就用宿主，否则从 catalog 构建到
  `.phprt/build/tools/`。`host_tools` 已删除。
- `dep()` 自动给每个依赖加产品无关的基线 `make` / `ar` / `ranlib` / `sh`；recipe
  只写基线之外的命令。依赖不继承产品 profile 的 `tools`，所以同一依赖在不同产品下
  的 `build_id` 相同，可以跨产品复用 opt 条目。
- dep recipe 不声明来源能力。它只描述能被构建成什么（线、变体、feature、产物）；
  某个产品 / 组件能否用 bundled 或 system，由消费边的 `need()` 声明，默认值由
  bundle `[dep_sources]` 提供。详见 §3 的依赖来源说明。

- `features` 由组件的 `dep:NAME[feature]` 或 `--dep 'NAME=feature:[...]'` 启用，
  `dep:NAME[-feature]` / `--dep 'NAME=feature:[-feature]'` 显式关闭（也用来抵消
  bundle 默认值）；没启用的 feature 会应用它的 `disable` 参数（用来关掉上游的自动
  探测），没有 `disable` 就不传。组件的 `dep:` 列表和 `--dep` 的列表都在默认值上加减，
  `-*` 先清空。
- dep 的 feature 可以用 `make` 声明启用后追加的构建 / 安装命令（命令列表，每项非空，
  支持现有占位符）。Flow 命令执行完后，按 feature 名顺序展开并追加这些命令，位置在
  基础 Flow 之后、变体库清理之前；展开后的命令进入 `build_id` 和 `plan` 输出。
  `make` 只允许用在 dep feature，产品 / 组件 / 工具的 feature 设置时报错。
- dep 的 feature 允许写 `requires.commands`（宿主机命令）；不允许 `requires.product` /
  `requires.dep`。例如 libjpeg 的 SIMD：

  ```python
  features = {
      "simd": feature(
          configure = ["-DWITH_SIMD=ON", "-DREQUIRE_SIMD=ON"],
          disable = ["-DWITH_SIMD=OFF"],
          requires = {"commands": ["nasm"]},
      ),
  }
  ```

- dep 的 `build` 决定 configure 与后续命令：autoconf 把 `configure` 交给 `script`，
  cmake 使用独立构建目录，script 原样执行声明的命令；详见 §3.5。不要在 recipe 里写
  `--parallel`：并发数由 `phprt.toml` 的 `parallel` / `--parallel` 通过
  `CMAKE_BUILD_PARALLEL_LEVEL` 给。
- `runtime_dirs` 声明 dep 前缀下要部署到产品树的运行时数据目录（相对安装前缀，例如
  `["share/lua/5.1"]`）；只用于 Dep Recipe，不进构建命令和 `build_id`。安装阶段由
  `deploy_runtime_data()` 复制到 `{tree}/<目录>`，目录可被多个 dep 合并；同一相对路径
  内容不同报错（写出两个包名），内容相同跳过。不区分变体的 dep 也参与，static 变体跳过，
  产品 `self_managed` 的槽不复制。清单写在 `{tree}/.phprt-files.json`，删除的目录和
  重新安装不再需要的目录会清掉。
- `rebuild` 控制重建时源码工作区的处理：`"incremental"`（默认）复用现有源码目录和
  构建目录；`"fresh"` 先删除源码目录，再从下载缓存重新解压。cmake 的独立构建目录
  （`{build}/cmake-build*`）在源码目录下，一起删除。只影响工作区，不进 `build_id`；
  只在这个依赖本次确实要构建时生效。只有明确存在旧产物污染风险的项目（例如 LuaJIT
  这种不跟踪编译参数的 Makefile）才声明 `fresh`。
- `lto` 声明该依赖的 LTO 模式：`"on"`（默认）继承 Build Environment LTO；`"off"`
  让该依赖不参与 LTO（如 libaio 的 `.symver` 内联汇编与 GCC LTO 不兼容）；`"self"`
  由 recipe 用 `ctx["lto"]` 控制上游开关，phprt 不注入统一参数。`"off"` 节点不注入
  LTO 编译 / 链接参数，`build.json` 的 `lto` 记录为关闭；其他依赖仍按有效 Build
  Environment LTO 构建。只用于 Dep Recipe。
- `ignored` 是「看过但决定不暴露」的上游选项 -> 理由；`phprt audit` 会对照上游清单检查。

### 4.1 provider dep

provider 是一个 dep recipe 用另一份源码填某个依赖槽，产出的头文件和 ABI 保持不变。
三个身份：

| 身份 | 例子 | 用途 |
| --- | --- | --- |
| 源码段 | `zlib-ng` | `source.toml` 的段、补丁数组、下载缓存 |
| 具体包 | `zlib-ng-compat` | recipe 文件名、构建目录、安装前缀、构建签名 |
| 依赖槽 | `zlib` | `needs`、`{dep:zlib}`、图节点、state `deps` 的 key、`--dep` 左边 |

provider 包在 `package.toml` 声明 `catalog = "zlib-ng"` 与 `[provides]`，recipe 只写构建：

```toml
# packages/dep/zlib-ng-compat/package.toml
name = "zlib-ng-compat"
catalog = "zlib-ng"

[provides."2.3"]
zlib = ["1.3"]
```

```python
# packages/dep/zlib-ng-compat/zlib-ng-compat.star

def target(ctx):
    self = ctx["self"]
    return dep(
        name="zlib-ng-compat",             # 包名，不是槽名
        version=self["version"],
        url=self["url"],
        sha256=self["sha256"],
        build=autoconf(
            configure=["--zlib-compat", "--prefix={prefix}"],
            shared={"on": [], "off": ["--static"], "artifacts": ["lib/libz.so"]},
            static={"on": [], "artifacts": ["lib/libz.a"]},
        ),
    )

TARGET = target
```

- 包名 = `package.toml` 的 `name`；槽名在解析时绑定。
- `catalog` 用于显式共享源码段，默认按类型生成（Component 为 `{product}-{name}`，
  Product 为逻辑产品名，Dep / Tool 为 `name`）；该段必须存在，且不能是产品段。一个源码段可以
  被多个包共用（native 包和 compat 包共享 `zlib-ng`），补丁只写一处。
- 包名和源码段相同、只填别的槽时不用写 `catalog`：

  ```toml
  # packages/dep/libjpeg-turbo/package.toml：源码段 libjpeg-turbo，槽 jpeg
  [provides."3.1"]
  jpeg = ["3.1"]
  ```

  这类槽没有同名包和同名 catalog 段，只由 provider 填充；bundle `[deps]`、`--dep`
  和 state 都按依赖槽处理。
- `[provides]` 的 key 必须是源码段里的线；value 是「依赖槽 -> 能填的逻辑线」，
  一个 provider 只填一个槽，因此每行内层必须恰好一个 key。
- `ctx["self"]["line"]` 是包线，也是源码段的线（`2.3`）；state 的 `line` 是同一条，
  逻辑线（`1.3`）单独算。
- 构建目录、安装前缀、构建身份用包名：依赖工作区在
  `deps/src/zlib-ng-compat/<stem>-<short8>-<opt8>/`（按 `build_id` 和 opt 根隔离，源码在 `src/`），
  安装前缀 `opt/zlib-ng-compat-<版本>-<8 位 build_id>`。下载缓存用源码段：
  `downloads/zlib-ng/<archive>`，同一份源码只存一份。
- 默认提供者是依赖槽的同名包；没有同名包时要求只有一个候选。显式写 `包@线` 才能换成
  provider。源码段名不是包：`--dep zlib=zlib-ng@2.3` 报错，要写
  `--dep zlib=zlib-ng-compat@2.3`；provider 包也不能直接当槽选择。
- 兼容性由 `PROVIDES` 人工声明；zlib-ng 2.3.3 compat 的 `zlib.h` 报告
  `ZLIB_VERSION "1.3.1.zlib-ng"`、`ZLIB_VERNUM 0x131f`，所以按逻辑线 `1.3` 写，
  不按版本字符串比较。
- 上游 `zlib` 是默认包，不需要 `PROVIDES`；同名包填自己的槽时兼容性就是它自己的线。

## 4.2 package.toml：按版本线选择 Recipe

`package.toml` 的顶层 `recipe` 是默认入口；外部组件可以在每条
`[compat.<线>]` 里用可选的 `recipe` 覆盖该版本线的 Star 文件。一个逻辑组件只有
一个包，多版本线共用同一份 `source.toml`、组件名、state key 和 Bundle key；只有
需要按版本线使用不同构建逻辑时才拆 Recipe 文件。
组件与依赖的逻辑名分属不同作用域：组件身份是 `(product, name)`，依赖身份是 `(dep, name)`。
Package 定义不写 `id`：加载时按作用域生成内部键（`component:{product}:{name}`、
`dep:{name}`、`tool:{name}`、`product:{name}:{series}`），Package 自然名按类型校验唯一性
（Product 为 `(name, series)`，Component 为 `(product, name)`，Dep / Tool 为 `name`）。
Component 默认源码段为 `{product}-{name}`（如 `php-lz4`），Dep / Tool 默认为自身 `name`，
Product 默认为逻辑产品名；显式 `catalog` 只用于共享源码段。Bundle 的 `[components]` 与
`[deps]` 允许同名；Resolver、Bindings、State、Lock 和 Scheme 中组件线与依赖线分开保存，
不能合并为按裸名字索引的 map。


以 `swoole` 为例：

```toml
# packages/components/php/swoole/package.toml
schema = 1

kind = "component"
name = "swoole"
product = "php"

[compat."4.8"]
recipe = "swoole-4.8.star"
series = ["7.4", "8.0", "8.1", "8.2"]
platform = 'cfg(not(windows))'

[compat."4.8".deps]
openssl = ["1.1.1"]

[compat."5.1"]
recipe = "swoole-5.1.star"
series = ["8.0", "8.1", "8.2", "8.3"]
platform = 'cfg(not(windows))'

[compat."5.1".deps]
openssl = ["1.1.1", "3.0", "3.5"]

[compat."6.0"]
recipe = "swoole-6.0.star"
series = ["8.1", "8.2", "8.3", "8.4"]
platform = 'cfg(not(windows))'

[compat."6.0".deps]
openssl = ["1.1.1", "3.0", "3.5"]

[compat."6.2"]
recipe = "swoole-6.2.star"
series = ["8.4", "8.5"]
platform = 'cfg(not(windows))'

[compat."6.2".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]

[compat."6.3"]
recipe = "swoole-6.3.star"
series = ["8.2", "8.3", "8.4", "8.5"]

[compat."6.3".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]
```

```text
packages/components/php/swoole/
├── package.toml
├── source.toml
├── swoole-4.8.star
├── swoole-5.1.star
├── swoole-6.0.star
├── swoole-6.2.star
└── swoole-6.3.star
```

规则：

- 顶层 `recipe` 仍是默认入口；`[compat.<线>].recipe` 存在时该版本线用逐线文件。
- 产品 / dep / tool 的顶层 `recipe` 必填。component 可省略顶层 `recipe`，但此时
  每条 `[compat.<线>]` 都必须写 `recipe`；缺少时在 `package.toml` 解析阶段报错，
  指出缺失的版本线。
- 逐线 `recipe` 和顶层 `recipe` 都必须是 Package 目录内的 `.star` 相对路径，文件
  必须存在；解析后不能越出 Package 根目录。
- 加载某条版本线时使用该线实际选中的 Recipe；声明缓存 key 带版本线，同包不同线
  不会互相覆盖。版本兼容矩阵（`series` / `platform` / `deps`）仍只写在
  `package.toml`，不重复写进 Star。
- 不需要区分版本构建逻辑的组件继续只写一个顶层 `recipe`；Bundle 始终只写组件名
  和默认线，不需要知道包内有几份 Star。
- dep 包按版本线拆 Star 用 `[recipes]` 表（版本线 -> 包内 `.star` 相对路径），多条线
  可指向同一个文件；写了 `[recipes]` 时顶层 `recipe` 可省略，没列出的线用顶层
  `recipe`，两者都没有时加载那条线报错。例：

  ```toml
  # packages/dep/openssl/package.toml
  [recipes]
  "1.1.1" = "openssl-1.1.1.star"
  "3.0" = "openssl-3.0.star"
  "3.5" = "openssl-3.5+.star"
  "4.0" = "openssl-3.5+.star"
  ```


## 4.3 package.toml：Product Package 声明

Product Package 的 `name` 是包定义自然名，`(name, series)` 唯一；可选的 `product`
表示逻辑产品，省略时等于 `name`。不同定义名可共用逻辑产品和系列（例如 `name = "php-small"`、
`product = "php"`、`series = "8.6"` 与 `name = "php"`、`series = "8.6"`），Bundle 用
`package_name` 选择包定义。Product Package 用 `series` 的值类型区分单系列和多系列：

- `series = "8.6"`：单系列。`[deps]` 和 `[components.<名>.deps]` 直接写 `依赖槽 = ["允许线"]`。
- `series = ["1.29", "1.30", "1.31"]`：多系列，至少两个元素且不能重复。`[deps."<系列>"]` 和
  `[components.<名>.deps."<系列>"]` 按系列分表；系列键必须属于声明的 `series`。
- 单元素数组 `series = ["8.6"]` 报错，单系列必须写字符串。

组件声明分成三个互不混用的分区：

```toml
# 固定编入 PHP 核心、无法单独拆分的扩展与内部基础组件：显式名单（顶层字段，写在任何表之前）
core_components = ["date", "filter", "hash", "json", "pcre", "random"]

# 有独立 Recipe 的可选/默认可配置内置组件：组件名 = 当前 Package 目录内相对路径
[component_recipes]
bcmath = "ext/bcmath.star"
gd = "ext/gd.star"
sysvmsg = "ext/sysvmsg.star"
x = "xxx.star"

# 组件依赖约束：只对 component_recipes 中登记的组件写
[components.gd.deps]
zlib = ["1.3"]

# 产品自身依赖约束
[deps]
libxcrypt = ["4.5"]
```

多系列时组件依赖写 `[components.gd.deps."1.30"]`。规则：

- `[component_recipes]` 和 `core_components` 只允许出现在 Product Package；两者名字不能重叠，
  `core_components` 不能重复且非空。`core_components` 只放无法单独拆分的 PHP 核心扩展和
  内部组件（如 date / filter / hash / json / pcre / random / reflection / spl / standard、
  lexbor / uri）；PHP 源码自带但可 static/shared 或可关闭的默认内置扩展（如 bcmath /
  calendar / ctype / exif / fileinfo / iconv / phar / posix / tokenizer / pdo / session）必须
  登记在 `[component_recipes]`，并由默认 Bundle 的 `[default_components]` 选中以保持默认构建。
  `mysqlnd` 不单独登记：启用 mysqli / pdo_mysql 时上游隐式编入，不用数据库时关闭这些驱动即可。
- `[component_recipes]` 路径必须是当前 Package 目录内的相对 `.star` 路径，文件必须存在；
  解析后不能越出 Package 根目录；同一 Recipe 文件不能被两个组件名登记。不扫描目录自动发现组件。
- 移除旧的 `[components.<名>].recipe`；出现时直接报错并提示改用 `[component_recipes]`。
- `[components.<名>.deps]` 的 `<名>` 必须在 `[component_recipes]` 中登记；核心组件不能声明依赖，
  未登记的名字（包括旧空表 `[components.bcmath]`）报错。
- 解析后 `Package.series` 仍为 `Vec<String>`；`Package.components` 同时包含 `component_recipes`
  的组件（有 Recipe 路径）与 `core_components` 的组件（无 Recipe），依赖约束合并进对应组件。
- `schema` 保持 `1`，旧写法不兼容，解析阶段直接报错。

## 5. component

```python
def target(ctx):
    self = ctx["self"]
    return component(
        name="swoole",
        product="php",
        source="external",          # bundled / external
        modes=["shared"],           # 契约允许的挂载方式
        version=self["version"],
        url=self["url"],
        sha256=self["sha256"],
        modules=["swoole"],
        needs=["libcurl", "openssl"],
        tools=[tool("autoconf", min = "2.68")],
        dep_configure={"libcurl": ["--enable-swoole-curl"]},
        configure=["--enable-swoole", "--with-openssl-dir={dep:openssl}"],
        ini="27-swoole.ini",
        desc="Swoole 扩展，契约只支持动态编译",
    )

TARGET = target
```

规则：

- `product` 必填；是否 bundled 由产品 recipe 的 `bundled` 推导。
- `source` 只能是 `bundled` / `external`：
  - `bundled` 的源码在产品源码树里；`source_path` 覆盖产品 profile 的 `bundled_path`
    （PHP 默认是 `ext/{name}`）。
  - `external` 必须有自己的 `url` + `version`；以 `fold` 构建时，`source_path` 同样
    覆盖复制进产品源码树的位置（未写时仍用 profile 的 `bundled_path`）。
- `modes` 非空，值由产品 profile 定义。组件支持的所有挂载方式都要列进 `modes`，
  默认方式只是其中之一。
- `default_mode` 可选：写了必须在该组件的 `modes` 里，不写按 profile 的 `defaults`
  按 source 推导。只有组件的默认方式和产品默认值不一致时才需要写，例如 PHP 7.4~8.4
  的 opcache 只有 `shared`，而 PHP 内置组件默认是 `static`。
- `modules` 是产品启动后应看到的模块名，由产品 profile 的 `verify_modules` 使用。
  同一产品选中的组件不能声明相同的 `modules` 项或相同的 `ini` 文件名（例如两个
  组件都提供 `swoole` 模块 / `27-swoole.ini`）；`plan::resolve` 在形成最终依赖图前
  报错并指出冲突的两个组件。
- `ini` / `ini_lines` 是安装后的登记文件，只有 profile 的 `register` 动作为 `php-ini`
  时使用；当前只有 shared 组件会写。静态 Zend 扩展没有 `.so`，必须把 `ini` 留空，
  不能靠默认的 `extension=<name>.so`。
- `tools` 是构建期工具要求：宿主满足就用宿主，否则从 `packages/tools/` 构建到
  `.phprt/build/tools/<name>-<version>-<签名前 8 位>`；参与构建顺序和 `PATH`，不参与 include/lib，
  也不进入产品运行时库收集。standalone 组件解析自己的 `tools`；fold 的外部组件也会
  把 `tools` 解析到产品节点（例如外部扩展 static fold 时 buildconf 需要 autoconf），
  bundled fold 组件仍不解析自己的 `tools`。
- `host_tools` 已删除，构建期工具统一写在 `tools`。
- `prepare` 是在构建之前于源码目录执行的 shell 命令列表，用来给上游源码
  打兼容补丁（如删除已移除头文件的 include），也可以做显式的源码文件准备，例如把只有
  `config0.m4` 的 PHP 扩展准备成 `config.m4`。standalone 组件在自己的构建节点执行；
  fold 的 external 组件在产品 `./configure` 之前执行，`{build}` 指向组件源码目录。
  bundled fold 组件和产品共用源码树，不执行。命令写进构建签名，变化会触发重编。
  只有 component 和 product 能用，dep / tool 报错；product 的 `prepare` 在产品
  configure 之前、fold 组件链接与 prepare 之后于产品源码目录执行（如 PHP 外部扩展
  fold 后的 `./buildconf --force`）。通用执行器不会按文件名自动处理。
- 产品 profile 声明了 `bundled_path`（或外部 fold 组件声明了 `source_path`）时，
  外部 fold 组件在 `prepare` 前先清掉上一次 standalone 构建留下的 phpize 产物，
  执行完 prepare 后复制到产品源码树的组件 `source_path`（优先）或 `bundled_path`
  （`{name}` 替换成组件名，如 PHP 的 `ext/{name}`），产品 configure 才能像内置扩展
  一样发现它；产品源码树里已有同名真实目录时报错。复制发生在产品节点，
  不会把产品构建产物写回组件解压目录。复制成功后在产品源码根写 `.phprt-fold-external`
  标记，供产品 `prepare` 判断是否有外部 fold 组件需要重新生成构建脚本。
- `needs` 是链接和运行时需要的依赖；裸字符串是 dep 槽，PHP 组件依赖单独写成
  `component("名字")` 目标，命名空间不混用：
  - 组件目标必须存在、属于当前产品，并在当前产品系列 compat 可用；`plan::resolve`
    把组件目标作为依赖边，先构建、先加载依赖组件；成环报错并列出环路径。
  - 不要猜测同名裸名：同名 dep 槽与组件名分别写 `"名字"` 和 `component("名字")`；
    固定核心组件（`date` / `hash` / `json` / `lexbor` / `pcre` / `random` /
    `reflection` / `spl` / `standard` / `uri`）不需要写组件目标；`mysqlnd` 不登记为
    组件，`component("mysqlnd")` 会报不存在。
  - `features.<名字>.needs` 也可以写 `component("名字")`：只有选中该 feature 时
    依赖组件才进入方案、构建顺序和链接闭包；未选中时不进入，也不出现在 `plan`。
  - 可选 / 条件集成（例如 `xmlreader` 探测到 `dom` 才要求、`ev` 可选 `sockets`、
    `exif` 可选 `mbstring`、`soap` 可选 `session`、`swoole` 可选 `openssl`）不要写成
    基础组件依赖；`redis` / `memcached` 的 `session`、`igbinary`、`msgpack` 写成可选
    feature。
  - 组件依赖只补进本次方案与构建闭包，不写回 state；state 仍只保存显式选中的组件。
    static fold 的依赖组件与父组件在同一个 link unit，其 C 依赖闭包并入父节点；
    standalone / shared 依赖先构建，ini 加载顺序由拓扑序保证。依赖组件的版本、模式、
    feature 和构建签名进入父组件构建签名。
- 产品运行时只收集 `needs` 的闭包和已启用 feature 的 `needs`，不会收集 `tools` 指向
  的构建工具。
- `env` 是组件自己的环境变量；fold 时合并进产品节点，standalone 时用于自己的构建节点。
- `runtime_ignore` 是组件级运行时审计白名单（SONAME -> 理由），只有 component 能用；
  只跳过安装后审计里“`DT_NEEDED` 有、但本节点声明闭包没有该 SONAME”的告警。
  用于上游产物会链接宿主进程已加载的库、但 recipe 不声明该依赖的版本线（例如
  swoole 4.8 / 5.1 在找到 `brotli` 依赖时默认链接 `libbrotli`，由 PHP 进程加载 `libbrotli`）。
  不影响按声明闭包复制依赖、`ldd` 解析检查或 RPATH 检查；key 不能为空或含 `/`，
  理由不能为空。
- `constraints` 是组件对父产品的约束，元素由 `conflicts()` 构造：
  `when` 是生效条件（目前只有 `{"mode": "<mode>"}`，必须是 `modes` 之一）；
  `fact` 是不允许成立的事实，`unit` 目前只有 `"parent"`，并分两种互斥写法：
  链接事实写 `dep`（必须是产品依赖槽名）+ `variant`（`shared` / `static`）；
  线程模型事实写 `thread_safety`（必须是产品 `domain.thread_safety.support` 里的值）。
  两种写法不能同时出现。`id` 必填且全仓唯一；`reason` 可选。只有 component 能用。
  它不是依赖边，也不改组件自己的构建参数；只有选中的 mode 生效。它是校验：命中就
  报错，不改写请求；链接事实在变体求并集后校验，线程模型事实在 `plan::resolve`
  形成最终依赖图后、构建前校验。`plan` 的 `constraints` 段会显示声明项
  （`id` / 方向 / 不允许的取值 / 剩余可用取值），线程模型规则写成
  `thread_safety:nts  only zts  ← parallel(shared)  [parallel-zts]`。`reason` 为空时
  报错改为打印声明这条规则的 recipe 与 id。链接事实用于产出 `.so`、从主程序解析
  符号的组件（nginx 的 pcre2）；线程模型事实用于 `parallel` 这类只支持 ZTS 的扩展。
- dep 也可以写 `constraints`（同一个 `conflicts()`），约束的是**这一份 dep 自己**，用来
  遵守上游的构建限制，不打补丁绕过：
  - `when` 写 `variant`（`shared` / `static`）和 / 或 `feature`（自己声明的 feature），
    都写时同时成立才生效；不能写 `mode`。
  - `fact.unit` 固定 `"self"`，两种写法互斥：`dep` + `variant`（它链接到的依赖槽是这种
    变体；`dep` 必须在它的 `needs` 或某个 feature 的 `needs` 里）；`feature` + `enabled`
    （自己的某个 feature 开 / 没开）。不能写 `thread_safety`。
  - `id` 在这个 dep 里唯一；`reason` 写上游的依据（文件和行号）。
  - 变体求完之后、构建之前校验（产品 install / plan 和 `--type=runtime-lib` 都查）；
    链接的依赖按 `variant::resolve` 取实际变体，和构建时选前缀的规则一致。命中时报错并
    列出能执行的改法（关 feature、改依赖变体、改自己的变体）；和 `--runtime-lib` 共用、
    只能 shared 的依赖不给「改 static」。只校验，不改请求。

  ```python
  # libzip 1.12.1 CMakeLists.txt 第 265～269 行：libzip 是 static 时固定链 zstd::libzstd_static
  constraints = [
      conflicts(
          id = "libzip-static-needs-static-zstd",
          when = {"variant": "static", "feature": "zstd"},
          fact = {"unit": "self", "dep": "zstd", "variant": "shared"},
          reason = "...",
      ),
  ]
  # libvips 8.19 meson.build 第 296～306 行：cgif 只在找到量化库时才查
  conflicts(
      id = "libvips-cgif-needs-imagequant",
      when = {"feature": "cgif"},
      fact = {"unit": "self", "feature": "imagequant", "enabled": False},
  )
  ```

- `configure` 是正向参数：fold 时交给产品的 configure，standalone 时交给组件自己的
  （或 profile 步骤里的）configure。
- 关闭参数不在组件 recipe 里，来自产品 recipe 的 `bundled_disable`。
  同一个 bundled 组件只会出现 `--with-*` 或 `--without-*` 其中一组。
- `dep_configure` 是“依赖名 → 选中 `dep:NAME` 时额外加给组件的 configure 参数”：
  - key 必须是 `needs` 里的依赖，或某个 feature 的 `needs` 里的条件依赖；
  - 值为空列表表示“只允许转发 feature，不加参数”。

  gd 的 jpeg 是条件依赖，所以可以写：

  ```python
  needs = ["libpng"]
  dep_configure = {"jpeg": []}
  features = {"jpeg": feature(needs=["jpeg"], configure=["--with-jpeg"])}
  ```

- `component_configure` 是“组件名 → 选中 `component:NAME` 时额外加给组件的 configure
  参数”，只用于 component recipe：
  - key 必须在顶层 `component_needs` 或某个 feature 的 `component_needs` 里（即该
    组件依赖确实由 recipe 声明）；
  - 值为空列表表示“只允许转发 feature，不加参数”；
  - 组件的 `component:NAME[a,-b]` 选择 / `[component_options].component_deps` 把
    feature 表达式作为 delta 转给目标组件；目标组件自己的 CLI / State feature
    表达式优先级更高（在转发请求上加减，`-*` 时替换）；
  - 转发目标组件未进入方案：Bundle 默认告警丢弃，CLI / State 显式报错。

  ```python
  needs = [component("raphf")]
  component_configure = {"raphf": ["--with-raphf-extra"]}
  # 组件 spec: http=component:raphf[foo,-bar]
  ```

- `features` 是组件自己的开关：

  ```python
  features = {
      "argon2": feature(
          configure = ["--with-openssl-argon2"],
          requires = {
              "product": ["8.4", "8.5", "8.6"],
              "dep": {"openssl": ["3.5", "4.0"]},
          },
      ),
  }
  ```

  - 允许 `needs` / `configure` / `requires`；`disable` 只用于 dep 的 feature。
  - `needs` 是**选中这个 feature 时**才加入构建顺序和链接闭包的依赖
    （例：swoole 的 `cares` 需要 `c-ares`，不选就不编 c-ares）。
  - `requires.product` 是允许的产品系列；`requires.dep` 是允许的依赖线，key 必须在
    `needs` 里；`requires.commands` 是需要出现在 PATH 里的宿主机命令（如 `nasm`）；
    `requires.thread_safety` 是需要父产品使用的线程模型（如 `zts`）。
  - 显式选择不满足时报错；bundle 默认不满足时提示并丢弃。
- `ignored` 记录看过但不暴露的上游选项，值为理由（不能为空）；`audit` 会对照上游清单
  检查遗漏和拼写错误。取舍规则见 [FEATURES.md](FEATURES.md)。
- 版本线通过 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 声明，不在 recipe 里写死。

## 5.1 tool

```python
def target(ctx):
    self = ctx["self"]
    return tool_target(
        name="autoconf",
        version=self["version"],
        url=self["url"],
        sha256=self["sha256"],
        tools=[tool("m4", min="1.4")],
        build=autoconf(
            configure=["--prefix={prefix}"],
        ),
        artifacts=["bin/autoconf"],
        desc="构建期工具：phpize 需要 autoconf",
    )

TARGET = target
```

规则：

- 路径是 `packages/tools/<名字>/<名字>.star`，节点 id 是 `tool:<名字>@<版本>`。
- 版本、url、sha256 由该包 `source.toml` 注入；每条线的数组元素都是一个可选版本。
- 安装前缀是 `.phprt/build/tools/<名字>-<版本>-<签名前 8 位>`，源码目录是
  `.phprt/build/tools/src/<名字>/<stem>`。
- 包没有 `source.toml` 时，这个工具**只由系统提供**：不下载、不编译，只读
  `feature_checks`（例：`packages/tools/perl/`）。有没有 `source.toml` 就是唯一判据，
  recipe 里不写“可构建 / 只能用宿主机”之类的标记。
- `feature_checks` 是“工具名 → 检查定义”，由使用方按名字点单：
  `tool("perl", min = "5.20", feature_checks = ["findbin"])`。检查用
  `feature_check(run = [...], on_fail = ...)` 写，`on_fail` 取
  `need_packages(names, reason = "")` 或 `error_msg(text)`；
  `reason` 会打进装包提示，也作为 `plan` 里“无法解析”的原因。详见 [TOOLS.md](TOOLS.md)。
- 不能声明 `needs`（工具不能依赖库），只能声明 `tools`（工具依赖工具）。
- 不允许产品 / 组件字段：`product` / `series` / `source` / `modes` / `bundled` /
  `components` / `domain` / `prepare` / `features` / `ignored`。
- 工具按 `--prefix={prefix}` 安装；`artifacts` 相对安装前缀检查。
- 工具节点不继承产品 profile 的 `tools`，也不带产品的 toolchain 兼容参数。

## 6. product 和 profile

```python
TARGET = product(
    name="php",
    series="8.5",
    bundled=["openssl", "curl", "libxml", ...],
    bundled_disable={
        "openssl": "--without-openssl",
        "libxml": "--without-libxml",
        "dom": "--disable-dom",
    },
    build=autoconf(
        configure=["--prefix={tree}", "--with-config-file-scan-dir={tree}/etc/conf.d"],
    ),
    profile=PROFILE,
    domain={
        "sapi": TARGETS,
        "thread_safety": {
            "support": ["nts", "zts"],
            "nts": {"flags": []},
            "zts": {"flags": ["--enable-zts"]},
        },
    },
    desc="PHP 8.5 本体",
)
```

`domain` 是产品专属声明，按能力分段；段名就是命令行参数名：

```python
TARGETS = {
    "cli": {
        "flags": ["--enable-cli"],
        "disable_flags": ["--disable-cli"],
        "artifacts": ["bin/php"],
        "config": {},
    },
    "fpm": {
        "flags": ["--enable-fpm"],
        "disable_flags": [],
        "artifacts": ["sbin/php-fpm"],
        "config": {
            "user": {"type": "string", "flags": "--with-fpm-user={value}"},
        },
    },
    "embed": {
        "flags": ["--enable-embed"],
        "disable_flags": [],
        "artifacts": ["lib/libphp.so"],
        "requires": ["cli"],
        "conflicts": ["embed-static"],
        "on_fail": error_msg("--enable-embed requires the CLI SAPI"),
    },
    "embed-static": {
        "flags": ["--enable-embed=static"],
        "disable_flags": [],
        "artifacts": ["lib/libphp.a"],
        "requires": ["cli"],
        "conflicts": ["embed"],
    },
}
```

- 段名、条目名和配置项名只允许字母、数字、`-`、`_`。
- 条目支持 `flags` / `disable_flags` / `requires` / `conflicts` / `on_fail` /
  `artifacts` / `post_install` / `verify` / `verify_modules` / `entry` /
  `entry_template` / `config`。
- `type` 只支持 `string` / `list`；`flags` 必须包含 `{value}`。
- `requires` 是同段内的条目名列表；不满足时用 `on_fail`（`error_msg(...)`）说明。
- `conflicts` 是同段内的条目名列表；列出的条目不能同时选中，命中时报「选择冲突」。
  与 `requires` 相反：`requires` 要求存在，`conflicts` 要求不存在。
- 产品声明了段时，产物 / 校验 / 入口 / 安装后动作由选中条目提供，见
  [DOMAIN.md](DOMAIN.md)。
- 默认选择只在 bundle 的 `[段名] default`，recipe 不写默认条目。
- 段声明写在各系列自己的文件里，不写进 `_profile.star`；版本差异直接在文件里覆盖。
- 产品模块（`src/domain/<产品>.rs`）解析段内容；通用层只读段名。
- FrankenPHP 的 `domain` 不是段，而是产品输入表：
  `{"php_path": {"flag": "php-path", "required": True, "kind": "dir", "bin": True,
  "desc": "...", "hint": [...]}}`。`src/domain/frankenphp.rs` 解析并校验；命令行是
  `--php-path`，值写进 state 的 `inputs`，并进构建签名。bundle 不写这个键。

- 路径是 `packages/product/<产品>/<系列>.star`；`series` 必须和文件名一致。
- 同一产品的所有系列共用 `products/<产品>/_profile.star` 里的 `PROFILE`；
  系列差异用 `extend_profile(PROFILE, ...)` 覆盖，详见 [PRODUCT.md](PRODUCT.md)。
- `version` / `url` / `sha256` 默认从 catalog 的同名产品注入。catalog 没有这个产品段时
  （目前只有 FrankenPHP），必须直接写 `version = "1.14.0"`，不再有源码包，`url` /
  `sha256` 为空；`--downloads` 不会为它下载任何东西。
- 没有源码包的产品可以没有 `profile.modes`，但也不能有 bundled 组件。
- `needs` / `deps`：产品链接和运行时需要的依赖库，以及要转给它们的 feature。
- `features`：产品自己的可选开关，`feature(needs=[...], configure=[...],
  configure_options={...}, disable=[...], tools=[...], requires={...}, artifacts=[...],
  verify=[...], desc="...")`；不支持 `make`（只用于 dep feature）。`tools` 只在
  feature 启用时并入产品的宿主工具要求，写法与 profile 的 `tool()` 相同；
  `needs` 只在 feature 启用时并进产品的依赖闭包，
  `configure` 追加到产品自己的参数列表，`configure_options` 按选项名合并值；
  未选中且可用时 `disable` 追加关闭参数；选中时 `artifacts` 并入产品产物、`verify`
  在安装后逐条执行（每条是一个完整 shell 命令，支持 `{tree}`）；`desc` 显示在
  `show`，不参与构建。`artifacts` 只支持 `{name}`，是安装树相对路径。
  `requires` 支持 product / platform / commands / dep，显式选择不满足时报错，
  bundle 默认不满足时提示并丢弃。默认启用集合只写在 bundle 的 `features`，
  recipe 不写默认。用户用 `--feature` 写集合表达式：`名字` / `-名字` 在 bundle 默认上加减，
  `-*` 先清空（`-*,a` 是精确集合）。表达式记进
  `state.json` 的 `features`；本次启用集合 = 在 bundle 默认上求值 state / CLI。
  bundle 默认值不写回 state，改了 bundle 下次构建会跟着变。
- `configure_options`：产品里「选项名 → 参数值列表」的可组合 configure 选项，只用于
  单值选项（如 nginx 的 `--with-ld-opt`）。`configure` 里的参数原样生成，这里每个选项
  只生成一条 `选项名=值 值 ...`；同一个选项不能同时写进 `configure`。
- `bundled`：该产品源码包内自带的组件名，和是否有 recipe 无关；不要求非空。
- `bundled_disable`：bundled 组件名 → 单个关闭参数；key 必须在 `bundled` 里。
- `toolchain` 是 `toolchain(gcc=[...], gxx=[...], clang=[...])`，声明编译器版本档位和每档的
  兼容参数；不写就不检查、不加参数。同一项的档位不能重叠，`gcc` 档位只写
  `cflags`，`gxx` 档位只写 `cxxflags`，`clang` 档位（C / C++ 共用一个版本）可写两者。
  档位只在选中对应族时生效：显式选 Clang 时只看 `clang`，选 GCC 或未显式选择时只看
  `gcc` / `gxx`。详见 [TOOLS.md](TOOLS.md) §4。
  dep 和 tool（`dep(toolchain = ...)` / `tool_target(toolchain = ...)`）也可以声明
  `toolchain`，但只写版本范围，只做存在性和版本检查，不选档、不加参数、不进签名；
  组件不允许。见 [TOOLS.md](TOOLS.md) §1.1。
- `compiler_conflicts`（product / dep / component 可写，tool 不允许）是
  `[compiler_conflict(family, min = "", max = "", reason = "...")]` 列表，声明节点与某族
  （可限定版本区间）不兼容；`reason` 必填。只参与校验：CLI / state 选中的族命中时解析期
  报错，Bundle 回退链跳过该候选；不会按节点换编译器。
- `lto` 是产品 LTO 声明：`"on"`（省略时默认，按 Product LTO 注入统一配方）、
  `"off"`（产品不支持 LTO；Product LTO 开启时解析期报错并提示 `--no-lto`）或
  `"self"`（recipe 用 `ctx["lto"]` 控制上游 LTO 开关，phprt 不注入统一参数）。
- `profile` 是 `product_profile(...)`，同产品的系列共用
  `products/<产品>/_profile.star` 里的 `PROFILE`：

  ```python
  PROFILE = product_profile(
      tools = [tool("make", min = "4.0"), "sh"],
      modes = {
          "static": mode(strategy="fold"),
          "shared": mode(
              strategy="standalone",
              steps = ["phpize", "./configure --with-php-config={tree}/bin/php-config {flags}",
                       "make", "make install"],
              artifacts = ["lib/php/extensions/*/{name}.so"],
          ),
      },
      defaults = {"bundled": "static", "external": "shared"},
      register = {"shared": "php-ini"},
      backup = backup(relative_dir = "backup", name = "{timestamp}_{component}.ini"),
      post_install = [
          ensure_dir("etc/conf.d"),
          write_component_ini("etc/conf.d", register = "php-ini"),
      ],
      verify = ["{tree}/bin/php", "-v"],
      entry = "myphp-{series}",
      entry_template = "entry.sh",
  )
  ```

  完整字段和 PHP 的实际 profile 见 [PRODUCT.md](PRODUCT.md) §2；系列的
  `extend_profile` 覆盖规则见 §3。字段含义：

| 字段 | 说明 |
| --- | --- |
| `tools` | 产品总是需要的构建期工具；`tool(name, min, max, probe, feature_checks)` 或字符串，宿主优先、否则从 catalog 构建，详见 [PRODUCT.md](PRODUCT.md) 与 [TOOLS.md](TOOLS.md) |
| `modes` | 挂载方式 → `mode(strategy, steps, artifacts, configure)` |
| `defaults` | 组件来源（bundled / external）→ 默认挂载方式 |
| `bundled_path` | bundled 组件的默认源码相对路径，支持 `{name}` |
| `runtime.lib_dir` | `product-local` 的依赖库统一运行目录，相对安装树；空表示不收集依赖库。不进入构建期搜索路径（构建期用依赖目录的 rpath） |
| `runtime.rpath` | 产品自己的额外 rpath：安装树内相对 glob → rpath；指向 `lib_dir` 的条目由布局自动生成，不再写在这里 |
| `runtime.self_managed` | 由产品自己装进产品树目录、不由 phprt 复制或写 rpath 的依赖槽名单；必须显式声明 |
| `register` | 挂载方式 → 登记动作名；要和 `post_install` 里 `write_component_ini` 的 `register` 一致 |
| `backup` | 组件登记文件的备份规则 `backup(relative_dir, name)`；`relative_dir` 相对工具目录（默认 `.phprt`，构建后的安装树所在），`name` 支持 `{timestamp}` / `{component}` / `{mode}` 且必须含 `{component}`；不写就不备份 |
| `post_install` | 安装后动作列表：`ensure_dir` / `write_file` / `copy_ca_bundle` / `write_component_ini` |
| `verify` / `verify_modules` | 产品启动验证；`verify_modules` 用来检查组件模块 |
| `entry` / `entry_template` | 项目入口名模板和产品目录下的模板文件名（如 `entry.sh`） |
| `env` | 产品专用环境变量，支持 `{tree}`、`{tool:<dep>}` |
| `audit` | 选项来源：`php-config-m4` / `configure-help` / `none` |
| `image` | `image(entrypoint, env, workdir, ports, config)` 运行镜像声明：exec 入口、运行时环境、工作目录、端口和覆盖文件（镜像内路径 → 产品目录文件名）；`entrypoint` / `env` 支持 `{tree}`，`config` 内容支持 `{tree}` / `{extension_dir}`；详见 [PRODUCT.md](PRODUCT.md) 与 [manual/RUNTIME-IMAGE.md](../manual/RUNTIME-IMAGE.md) |

`mode(strategy=...)`：

- `fold`：组件只贡献 configure 参数和源码，编进产品本体；`configure` 里的模板追加到
  产品 configure，支持 `{component_source}` / `{name}`。
- `standalone`：产品构建完之后，按 `steps` 单独构建；支持 `{name}` / `{product}` /
  `{flags}` / `{build}` / `{prefix}`；`artifacts` 支持 `{name}`。

### 6.1 动作契约

通用执行器只实现机制，产品差异全部由 recipe 声明；Rust 核心不判断产品名。
各动作的职责、顺序和签名规则：

| 动作 | 声明位置 | 职责 | 执行顺序 | 变量解析 | 签名规则 |
| --- | --- | --- | --- | --- | --- |
| `env`（profile） | `product_profile(env=...)` | 产品专用环境变量，如 PHP 的 `CC` / `CXX` | 构建节点环境的一部分，先于命令执行 | `{tree}` / `{tool:NAME}` / `{go_cache}`；只有节点 `tools` 含该工具且解析到 built 版本时展开，宿主提供时跳过该项 | 展开后的值进签名 |
| `env`（component） | `component(env=...)` | 组件专用环境变量 | 在 profile env 之后合并 | `{tree}` / `{dep:}` / `{source:}` 等占位符 | 展开后的值进签名 |
| `prepare` | `component(prepare=[...])` / `product(prepare=[...])` | 源码准备，如把 `config0.m4` 准备成 `config.m4`、打兼容补丁 | 组件的：standalone 构建之前、源码拷贝之后、profile steps 之前；fold external 组件在产品 configure 之前，cwd 为组件源码。产品的：fold 组件链接与 prepare 之后、产品 configure 之前，cwd 为产品源码 | 同 component env；fold 时 `{build}` 是组件源码目录；产品 prepare 用产品节点 ctx | 命令原文进签名 |
| `configure` | `dep` / `component` / `product` 的 `configure` | 生成构建文件 | prepare 之后、make 之前 | 占位符展开；dep 追加 feature 参数 | 展开后的全部参数进签名 |
| `configure_options`（product） | `product(configure_options=...)` / 产品 feature 的同名字段 | 单值选项按选项名合并值，每个选项只生成一条参数 | 产品 `configure` 之后、组件和 target 参数之前 | 值里的占位符展开，多个值用空格连成一个参数 | 展开后的参数进签名 |
| `steps`（profile mode） | `mode(steps=[...])` | standalone 组件的构建步骤模板 | prepare 之后，按声明顺序 | `{name}` / `{product}` / `{flags}` / `{build}` / `{prefix}` 先替换，再展开占位符 | 替换后的命令进签名 |
| `make` | 各 target 的 `make` | 编译 / 安装 | configure 之后 | 占位符展开 | 展开后的命令进签名 |
| `runtime` | `runtime(lib_dir, rpath, self_managed)` | 运行时收库和 rpath | 全部构建完成之后 | 不适用 | `lib_dir` / `rpath` / `self_managed` 变化会改变环境、patchelf 输入或复制集合，间接进签名；`dependency_layout` 直接进 `inputs_digest` |
| `post_install` | `product_profile(post_install=[...])` | 安装后整理：目录、文件、CA、组件 ini | 构建完成、收库之后，按声明顺序 | 固定原语，不执行任意 shell | 动作参数进 recipe 内容，间接进签名 |
| `verify` / `verify_modules` | `product_profile(...)` | 安装后验证 | `post_install` 之后 | `{tree}` | 不进签名（只验证不重编） |
| `entry` / `entry_template` | `product_profile(...)` | 项目入口 | 安装完成时 | `{series}` | 不进签名 |
| `domain`（product） | `product(domain=...)` | 产品段声明：条目 / flags / disable_flags / requires / conflicts / config / 可选产物与安装动作 | 产品 configure 和安装阶段 | 段名、条目名、配置名规范化为排序结构 | configure 参数和产物进签名；选择文本进方案指纹 |
| `[段名]`（bundle） | `[sapi] default` / `[thread_safety] default` / `[modules] default`；PHP 的 `[sapi] entry` 可覆盖入口名模板 | 该系列默认选哪些条目 / 哪个取值 | 没有 CLI / state 选择时 | 条目名、取值或入口名模板 | 不直接进签名 |

边界：执行器只负责「按顺序展开占位符并执行」；选什么参数、什么步骤、什么环境，
由 PHP / nginx 等产品 recipe 自己声明。新增产品行为时先查这张表，
能在现有动作里表达就不要加 Rust 分支。

## 7. 占位符

| 占位符 | 展开为 |
| --- | --- |
| `{tree}` / `{product}` | `.phprt/<安装目标>-<产品版本>` |
| `{deps}` | 依赖共享存储的根（本地 `.phprt/opt`，全局 `~/phprtopt`） |
| `{build}` | 当前节点的解包/构建目录 |
| `{prefix}` | 当前节点的安装前缀 |
| `{dep:名字}` | 当前节点变体的依赖前缀 `<opt>/<包名>-<版本>-<8 位 build_id>` |
| `{source:名字}` | 对应 dep / component 的解压源码根 |
| `{component_source}` | 仅 fold 模板：组件源码根 |
| `{tool:名字}` | built 工具的安装前缀 `.phprt/build/tools/<名字>-<版本>-<签名前 8 位>`；宿主提供时不生成该 env 项 |
| `{go_cache}` | Go 三个缓存目录的根 `<build>/goruntime`；`gocache = "system"`（或 `auto` 且解析到系统 Go）时不生成该 env 项 |

未知占位符在渲染阶段报错。`{source:名字}` 先找 dep，再找 component；找不到直接报错。
`cmake.build_dir` 里的 `{variant}` 是特例，由 Flow 在选择变体时替换，不进入通用渲染。

## 8. 校验清单

加载时检查：

0. 未知字段直接报错；`host_tools` 已删除，写了会报未知字段。
1. `name` 非空；dep 的 version/url；product 的 series/version/url。
1.1 Dep / 非预编译 Tool / Product 必须有 `build`；Component 不允许 `build`；预编译 Tool
   不写 `build`。`autoconf.script` 非空；`cmake.build_dir` 非空且位于 `{build}` 下，
   同时 `tools` 必须声明 `"cmake"`；`script` 不再接受 `clean` 字段。
   Dep / Tool / Product 不能再写旧的 `configure` / `make` 字段。只有 dep 能声明
   `shared` / `static`；每个声明的形态 `artifacts` 非空，`on` / `off` 里没有空参数。
2. dep 不出现产品 / 组件字段。
3. component 的 `product`、`source`、`modes`、默认 mode；external 必须有 version/url；
   component 不允许产品字段。
4. `needs` 指向的 `dep:*` 在 managed 时必须存在；非 managed 的槽不要求绑定或加载
   dep recipe。`need()` 必须写非空 `sources`，每个来源都要有对应的 `configure`
   参数，不能多也不能少；`sources` 里不能有重复。`component_needs` /
   `feature.component_needs` 指向的组件必须在 Registry 中存在、属于当前产品且当前
   系列 compat 可用；依赖成环报错；未激活组件的声明不做运行时解析。
5. `tools` 每项名字非空，且不能是编译器（`gcc` / `g++` / `gxx` / `cc` / `c++`）；
   编译器只属于 `toolchain`。工具在解析阶段按 catalog 选择版本，不要求 registry
   里已有同名目标。`packages/tools/` 也不允许编译器名。
6. `features.*.needs` 指向的 `dep:*` 在 managed 时必须存在。
7. `dep_configure` 的 key 在 `needs` 或某个 feature 的 `needs` 里；`component_configure`
   的 key 在 `component_needs` 或某个 feature 的 `component_needs` 里；component 的
   `features.*.requires.dep` 的 key 也在 `needs` 里。`component_configure` 只允许
   component；dep / product / tool 写它报错。`requires.commands` 每项非空，
   `requires.thread_safety` 非空；dep 的 feature 只允许 `commands` / `platform` 条件。`ignored` 只能出现在 dep / component 上，
   key 是 `--...` 选项，理由非空。`runtime_ignore` 只能出现在 component 上，key 是
   SONAME（非空且不含 `/`），理由非空。
8. product 的 `toolchain` 至少要声明 `gcc` / `gxx` 之一；每个档位必须有 min 或 max，
   同一项里的档位不能重叠，`gcc` 档位不能写 `cxxflags`、`gxx` 档位不能写 `cflags`。
   dep / tool 的 `toolchain` 同样校验，且任何档位都不能写 `cflags` / `cxxflags`。
8.1 product 的 `features` 名非空，`needs` 每项非空；`need()` 的 `sources` 只能
   是 managed / bundled / system。`disable` / `tools` / `requires` 支持，其中
   `tools` 校验规则同产品 `tools`，且只用于产品 feature；
   `requires.dep` 的 key 必须在 `needs` 里，`requires` 里的系列 / 命令 / 线非空；
   `artifacts` 是安装树相对路径、只支持 `{name}`；`verify` 每条非空、只支持
   `{tree}`；`desc` 只用于展示。
   `configure_options` 的 key 必须是不带值的选项名，每项值非空且恰好是一个参数；
   同一个选项不能同时出现在 `configure` 和 `configure_options` 里（product 和它的
   feature 都检查），也不能同时由产品基础 `configure` 和某个 feature 的
   `configure` / `disable` 声明；feature 的 `needs` 必须能在 bundle `[deps]` 里
   绑定到同名 dep，否则报错。组件的 feature 允许 `disable`，但不允许
   `configure_options` / `tools` / `artifacts` / `verify` / `desc` / `make`；dep 的 feature
   只允许 `needs` / `configure` / `disable` / `make` / `requires.commands` /
   `requires.platform`，`make` 每项非空。
9. product 的 `domain` 段名、条目名、配置项名、类型、`{value}` 模板必须合法；
   `requires` / `conflicts` 不能为空、不能重复、不能包含自己，`on_fail` 只支持
   `error_msg`；`thread_safety` 的 `support` 与同名条目必须一一对应。声明了段时，
   cli / state / bundle 里的未知条目或未知配置项都直接报错，不静默丢弃。
10. component 的 `modes` 必须在产品 profile 的 `modes` 里；默认 mode 也必须在 `modes` 里。
11. product 的 `bundled` 无重复；`bundled_disable` 的 key 是其子集，值是单个
   `--without-*` / `--disable-*`；profile 的 `modes` 非空、`strategy` 合法。
12. source 的产品系列与 Product Package / Recipe 集合一致。
13. Package Index 里每个组件（含 tool）都有对应入口；有 `source.toml` 的工具包必须有
    同样的源码段；组件兼容矩阵里的线必须和 `source.toml` 一致。
14. `LINES` 的每条线对组件必须有非空 `product` 数组；产品可以省略 `product`。
15. dep / tool recipe 不声明 `LINES` / `PRODUCT_LINES` / `PRODUCT_DEP_LINES`。
16. `PRODUCT_LINES` / `PRODUCT_DEP_LINES` 只用于 component；引用的系列必须存在，
    `PRODUCT_DEP_LINES` 的 key 必须是依赖槽，允许的线必须在该槽的可用线里
    （同名包 catalog 线 ∪ provider 的 `PROVIDES`）。
17. 既不是当前产品 bundled、也没有 catalog 记录的 component recipe 不加载。
18. `[default_components]` 只能是默认安装集合、条目写成 `{}` 且位于文件最后；
    旧 `[dep_features]` / `[dep_variants]` / `[component_presets]`、顶层裸 Header /
    组件线 / `features`、内联默认组件 Options 必须被拒绝并给出迁移提示。
19. `catalog` / `[provides]` 只用于 dep；`catalog` 指向的段必须存在且不是产品段，默认
    等于包名；每条包线必须在自己的源码段（`catalog`）里，每行只能声明一个依赖槽，
    内层是能填的逻辑线。
20. provider recipe 的 `TARGET.name` 必须等于包名（文件名）；槽名由解析绑定，二者可以
    不同。
21. Strip 配置只接受 Platform 的 `[build_environment]` 和 Product / Series 的
    `[product_build]`；未知字段 / 工具分组、非法参数和写错层在解析阶段报错；state
    的 `strip` 只接受 `tool = "gnu"` / `"llvm"` 和受支持的参数。LTO 配置只接受 Platform 的
    `[toolchain.lto]`（仅 Build Environment LTO 默认）和 Product / Series 的
    `[product_build.lto]`（Product LTO 默认）的 `enabled` 布尔值；recipe 顶层 `lto`
    只接受 `"on"` / `"off"` / `"self"`，只允许 Product / Dep Recipe；state 的 `lto`
    包含 `product.enabled` 和 `build_environment.enabled` 两个布尔值。
