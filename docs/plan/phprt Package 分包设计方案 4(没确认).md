# phprt Package 分包设计方案 4

**状态：设计讨论中（未确认）**

本文在方案 3 的基础上继续演化，重点明确 Package 的版本组织边界、产品与扩展的关系，以及不同类型 Package 的身份和资源归属。

本文只讨论 Package 的组织、职责、身份和关系，不涉及 Rust 加载器、Resolver、Plan 或构建内核的具体实现。

---

## 1. 设计目标

将当前 `recipes/` 中的产品、组件、依赖和工具拆分为独立 Package，统一组织在 `packages/` 下。

每个 Package 是一个独立的软件资源组织单位，具有自己的身份、构建定义、源码来源和必要的辅助资源。

本次设计希望解决：

- 产品、组件、依赖和工具拥有清晰独立的资源边界。
- Package 不等于一个具体的软件补丁版本或固定版本系列。
- 同一个 Package 可以根据实际资源组织管理一个或多个版本系列。
- 产品可以包含自己的内置组件 Recipe。
- 产品的外部扩展可以独立成为 Component Package，并明确声明自己扩展哪个产品。
- Package 之间通过逻辑身份和关系建立联系，不通过物理文件路径引用。
- 不同类型的 Package 不强制采用相同的内部结构。
- 保留当前 Starlark Recipe 的多版本构建能力；版本兼容矩阵作为索引信息放在 `package.toml`。
- 先通过 Nginx 完成完整分包实践，再逐步扩展到 PHP、GreatSQL 等产品。

## 2. Package 的基本组成

一个 Package 采用三个基础文件：

```text
package/
    package.toml        # 必需，包入口和身份
    xxx.star            # 必需，构建定义 Recipe
    source.toml         # 可选，源码版本和更新配置
    ...                 # 包内辅助资源
```

| 文件 | 职责 | 必需 |
|---|---|---|
| package.toml | Package 身份、类型、归属和 Recipe 清单 | 是 |
| xxx.star | 构建方式、版本系列、兼容关系和依赖关系 | 是 |
| source.toml | 源码版本、下载地址、SHA256、上游更新规则 | 否 |

### 2.1 package.toml

`package.toml` 是 Package 的唯一入口，负责描述：

- `schema`：文件格式版本。
- `kind`：包的类型，例如 `product`、`component`、`dep`、`tool`。
- `name`：包的逻辑名称。
- `series`：产品包所负责的一个或多个产品版本系列。
- `id`：产品包标识，仅产品包需要，例如 `php`、`php-frankenphp`；Bundle 通过这个标识关联具体产品包。产品本身不声明 `variant`，SAPI、线程模型、静态或共享等形态由产品包能力、Bundle 默认值和用户参数共同决定。
- `extends`：组件包所扩展的产品。
- `extendable`：产品是否允许独立组件扩展。
- `recipe`：包的主 Recipe 路径。
- `[compat]`：外部组件的版本兼容矩阵，按组件自身版本线声明支持的宿主系列、可选的平台限制和依赖线约束。
- `[components]`：产品包内置组件的索引，声明组件名、Recipe 路径和按产品系列的依赖线约束。

它回答的问题是：

**这个包是什么？它负责哪些构建资源？哪些版本组合可以使用？**

`package.toml` 是扫描阶段读取的索引文件，不要求先读取或执行 Star 脚本；兼容矩阵和依赖线约束必须在扫描时就能得到。

目录名称和目录层级只用于组织和阅读，不表达 Package 的程序语义。

### 2.2 Recipe

Package 的构建定义继续采用现有 Starlark 声明方式，不重新设计一套构建 DSL。

Recipe 负责：

- 实际构建方式。
- 各版本系列的构建差异。
- 依赖关系。
- feature 和构建参数。

版本兼容矩阵和依赖线约束不在 Recipe 中声明，由 `package.toml` 索引提供；Recipe 只处理已经选定的版本线和组合如何构建。

它回答的问题是：

**这个目标如何构建？支持哪些版本和组合？**

### 2.3 source.toml

`source.toml` 统一承担当前 `catalog.toml` 和 upstream 配置的职责。

内容包括：

- 软件版本系列。
- 具体补丁版本。
- 源码下载 URL。
- SHA256。
- 上游查询配置。
- 在线升级规则。

它回答的问题是：

**这个包从哪里获取源码？有哪些可用版本？是否支持在线更新？**

不再将 Catalog 和 Upstream 拆成两个文件。

## 3. source.toml 的边界

`source.toml` 是可选文件。

是否需要下载源码和是否支持在线升级，是两个不同的问题。

### 3.1 版本线结构

`source.toml` 的顶层按版本线组织，不重复写包名：

```toml
# packages/dep/openssl/source.toml

[versions."3.0"]
artifacts = [
  { version = "3.0.16", url = "https://.../openssl-3.0.16.tar.gz", sha256 = "..." },
]

[versions."3.5"]
artifacts = [
  { version = "3.5.4", url = "https://.../openssl-3.5.4.tar.gz", sha256 = "..." },
]

[upstream]
url = "https://api.github.com/repos/openssl/openssl/releases?per_page=100"
link = '...'
version = '...'
```

- `[versions]` 的 key 是版本线，不是具体补丁号。
- 每条版本线用 `artifacts` 数组保存补丁，每个补丁声明 `version` / `url` / `sha256`。
- 默认取数组内版本最大的补丁，与顺序无关；显式 `--version` / `--lock` 按版本精确取源码，缺失时报错。
- 旧补丁保留不删除，每条线的 `artifacts` 不能为空。

### 3.2 需要源码并支持在线升级

存在 `[upstream]` 表示整包支持在线更新。

- `[upstream]` 是包级别的一个规则，属于该包唯一的源码来源流，不按版本线分别写多套规则。
- 在线更新只更新已声明版本线内的补丁，不自动新增版本线。
- 新增版本线仍需同时处理 `package.toml` 的系列或兼容矩阵、`source.toml` 的新线以及对应 Star 构建规则。
- 是否支持在线更新由是否存在 `[upstream]` 决定，不由版本线数量决定。

### 3.3 需要源码但版本固定

不需要引入 `fixed = true` 或特殊的单版本语法。固定版本仍然是一条普通版本线，只是没有 `[upstream]`：

```toml
[versions."1.5"]
artifacts = [
  { version = "1.5", url = "https://.../libunistring-1.5.tar.xz", sha256 = "..." },
]
```

- 没有 `[upstream]` 的包不参与自动更新，版本和地址手工维护。
- 版本线和具体补丁号可以不同，例如 `[versions."7.88"]` 下只有补丁 `7.88.1`。
- 第一阶段不增加“同一包内部分版本线可更新、部分固定”的线级开关。

### 3.4 不需要独立下载源码

不需要源码的包可以没有 `source.toml`：

```text
some-tool/
    package.toml
    some-tool.star
```

例如宿主系统提供的工具，没有源码版本线。产品包的内置扩展也不单独写版本线，直接跟随产品包的源码版本和 `source.toml`。

### 3.5 版本线集合的校验

`source.toml` 的版本线集合必须与包的索引一致：

| 包类型 | `source.toml` 中 `[versions]` 的 key |
|---|---|
| 产品包 | 必须与 `package.toml` 的 `series` 完全一致 |
| 外部组件包 | 必须与 `package.toml` 中 `[compat]` 的 key 完全一致 |
| 依赖包、工具包 | 即该包自己的版本线集合；没有宿主系列矩阵 |
| 产品包的内置扩展 | 不单独写 `[versions]`，版本跟随产品包 |

- 产品包少了某个 `series` 对应的线、或多了未声明的线，都报错。
- 外部组件 `source.toml` 的版本线和 `[compat]` 必须一一对应。
- 依赖包和工具包没有宿主兼容矩阵，版本线直接由 `source.toml` 定义。

### 3.6 一个 Package 的源码来源边界

一个 Package 最多管理一条独立的软件源码来源流。

例如：

- PHP 本体及其内置扩展共用 PHP 源码来源，可以放在同一个产品包。
- Swoole 有自己的独立上游源码，应成为独立组件包。
- OpenSSL 有自己的独立上游源码，应成为独立依赖包。

一个 Package 可以包含多个 Recipe，但不能因为 Recipe 数量增加，就把多个独立软件的源码来源混合在一个 Source 中。

不同 Package 不共享可变的 Source 数据。在线更新只写入拥有对应版本数据的 Package。

## 4. Package 的版本组织原则

Package 不等于具体软件补丁版本，也不强制所有产品采用相同的版本系列拆分方式。

需要区分：

| 概念 | 示例 | 含义 |
|---|---|---|
| 软件身份 | PHP、Nginx、OpenSSL、Swoole | 这是什么软件 |
| 版本系列 | PHP 8.5、Nginx 1.30、OpenSSL 3.5 | 软件所属的版本线 |
| 具体补丁版本 | PHP 8.5.13、Nginx 1.30.2 | 实际下载和构建的版本 |
| Package | php-8.4-8.5、nginx、swoole | 资源组织和管理单位 |

**Package 的划分应当由构建资源的组织边界决定，而不是直接由软件版本系列决定。**

不同类型的软件可以采用不同的 Package 组织方式。

### 4.1 产品包：根据产品资源组织版本系列

产品包不强制一个版本系列对应一个 Package。

是否将多个系列放在同一个 Package，重点考虑：

- 产品构建定义是否能够合理共用。
- 产品内置扩展 Recipe 的集合是否一致。
- Profile、入口模板和其他包内辅助资源是否能够共用。
- 是否存在明显不同的源码来源或资源维护边界。

对于只存在构建参数、configure 参数或少量版本分支差异的情况，优先留在同一个 Package，通过 Recipe 描述版本差异。

对于产品内置扩展集合存在明显差异，需要不同的 Recipe 清单和辅助资源时，可以拆成不同的产品 Package。

不要为了减少文件数量，把实际上不同的产品资源强行放进同一个 Package；也不要因为版本系列名称不同，就机械地创建多个 Package。

### 4.2 PHP 产品包

PHP 是需要重点考虑内置扩展差异的产品。

不同 PHP 版本系列可能具有不同的内置扩展集合、扩展构建方式和产品源码组织。

因此 PHP 可以按照内置扩展资源的实际情况划分产品包。

例如，假设 PHP 8.4 和 8.5 的内置扩展资源集合一致：

```text
packages/
└── product/
    └── php-8.4-8.5/
        ├── package.toml
        ├── php.star
        ├── source.toml
        ├── _profile.star
        ├── entry.sh
        │
        └── ext/
            ├── ext-openssl.star
            ├── ext-curl.star
            └── ext-ffi.star
```

`package.toml`：

```toml
schema = 1

kind = "product"
name = "php"

series = ["8.4", "8.5"]
id = "php"

extendable = true

recipe = "php.star"

[components.openssl]
recipe = "ext/ext-openssl.star"

[components.curl]
recipe = "ext/ext-curl.star"

[components.ffi]
recipe = "ext/ext-ffi.star"
```

这个 Package 同时负责 PHP 8.4 和 PHP 8.5。

PHP 8.4.1、8.4.2、8.5.1、8.5.2 等具体源码版本由 Source 管理。

如果 PHP 8.6 的内置扩展集合或包内资源组织与前两个系列存在明显差异，则可以独立成为另一个 Package：

```text
packages/
└── product/
    └── php-8.6/
        ├── package.toml
        ├── php.star
        ├── source.toml
        ├── _profile.star
        ├── entry.sh
        └── ext/
            └── ...
```

这里需要注意：

- PHP 8.4 和 8.5 可以属于同一个 Package。
- PHP 8.6 可以拥有自己的 Package。
- 每个 Package 都有自己的源码版本数据。
- 内置扩展 Recipe 跟随所在产品包的版本系列。
- 不同 Package 不需要强制拥有相同的内置扩展清单。

以上仅用于说明资源组织原则，不提前锁定 PHP 各版本最终的扩展清单。

### 4.3 Nginx 产品包

Nginx 当前支持的 1.29、1.30、1.31 可以放在同一个产品 Package。

```text
packages/
└── product/
    └── nginx/
        ├── package.toml
        ├── nginx.star
        ├── source.toml
        ├── _profile.star
        └── entry.sh
```

`package.toml`：

```toml
schema = 1

kind = "product"
name = "nginx"

series = ["1.29", "1.30", "1.31"]
id = "nginx"

extendable = true

recipe = "nginx.star"
```

Nginx 的不同版本系列在同一个 Recipe 中管理。

如果某个系列存在构建参数或构建过程差异，继续使用现有 Starlark 版本声明方式处理。

只有当后续版本出现真正独立的资源组织边界时，才考虑进一步拆包。

不为了版本系列的独立性而提前创建多个相同的产品包。

### 4.4 依赖包：按软件身份组织

依赖库一般按照软件自身身份拆分。

例如：

```text
packages/
└── dep/
    ├── openssl/
    │   ├── package.toml
    │   ├── openssl.star
    │   └── source.toml
    │
    ├── pcre2/
    │   ├── package.toml
    │   ├── pcre2.star
    │   └── source.toml
    │
    └── libcurl/
        ├── package.toml
        ├── libcurl.star
        └── source.toml
```

OpenSSL 一个 Package 可以管理：

- 3.0
- 3.5
- 4.0

不同版本系列的构建差异在 OpenSSL Recipe 中声明，源码版本在 Source 中管理。

OpenSSL 不属于 Nginx，也不属于 PHP，可以被多个产品共同依赖。

### 4.5 组件包：按组件身份组织

外部组件按照所属宿主产品和组件身份组织。

例如：

```text
packages/
└── components/
    └── php/
        ├── redis/
        │   ├── package.toml
        │   ├── redis.star
        │   └── source.toml
        │
        └── swoole/
            ├── package.toml
            ├── swoole.star
            └── source.toml
```

同一个组件 Package 可以支持自己的多个版本系列，并通过 Recipe 声明兼容哪些宿主产品系列。

例如 Swoole 可以在同一个 Package 中管理 5.x、6.x。

新增 Swoole 版本时，不需要创建新的 Package。

### 4.6 工具包

工具包按照独立工具身份组织。

一个工具 Package 可以包含多个版本，但不因为产品使用了不同版本的工具，就为每个产品复制一份工具包。

工具的具体构建和版本关系仍由各自 Recipe、Source 管理。

## 5. 产品与外部扩展的关系

这是 Package 体系中需要明确的一项关系。

产品本体和外部扩展属于不同的 Package，但它们不是普通的依赖关系。

借鉴 Spack 的 Extension 设计：

- 宿主产品声明自己是否允许扩展。
- 外部扩展包主动声明自己扩展哪个产品。
- 扩展包自己负责源码、版本及构建规则。
- 扩展与产品的版本兼容关系由扩展 Recipe 声明。

Spack 对应的概念是宿主包的 `extendable = True` 和扩展包的 `extends("python")`。

phprt 借鉴这种关系表达，但不照搬 Spack 的安装目录、View 和运行环境集成行为。

### 5.1 宿主产品声明

PHP：

```toml
schema = 1

kind = "product"
name = "php"

series = ["8.4", "8.5"]
id = "php"

extendable = true

recipe = "php.star"

[components.openssl]
recipe = "ext/ext-openssl.star"

[components.curl]
recipe = "ext/ext-curl.star"
```

`extendable = true` 表示 PHP 可以接受独立组件 Package 的扩展。

产品不需要维护所有外部扩展的清单。

### 5.2 外部扩展主动声明

Swoole：

```toml
schema = 1

kind = "component"
name = "swoole"

extends = "php"

recipe = "swoole.star"
```

这里的 `extends = "php"` 明确表达：

**Swoole 是 PHP 的扩展，而不是 PHP 的普通构建依赖。**

Swoole 自己管理：

- Swoole 源码和版本。
- Swoole 构建规则。
- 自身依赖。
- 构建参数及功能选择。

### 5.3 扩展兼容矩阵放在 package.toml

需要区别两个维度：

1. Swoole 自身支持哪些版本线。
2. 每条 Swoole 版本线支持哪些 PHP 系列。

`package.toml` 是扫描阶段读取的索引，不读取 Star。兼容矩阵在 `package.toml` 中按组件自身版本线声明：

```toml
schema = 1
kind = "component"
name = "swoole"
extends = "php"

recipe = "swoole.star"

[compat."4.8"]
series = ["7.4", "8.0", "8.1", "8.2"]
platform = 'cfg(not(windows))'

[compat."4.8".deps]
openssl = ["1.1.1"]

[compat."5.1"]
series = ["8.0", "8.1", "8.2", "8.3"]
platform = 'cfg(not(windows))'

[compat."5.1".deps]
openssl = ["1.1.1", "3.0", "3.5"]

[compat."6.0"]
series = ["8.1", "8.2", "8.3", "8.4"]
platform = 'cfg(not(windows))'

[compat."6.0".deps]
openssl = ["1.1.1", "3.0", "3.5"]

[compat."6.2"]
series = ["8.4", "8.5"]
platform = 'cfg(not(windows))'

[compat."6.2".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]

[compat."6.3"]
series = ["8.2", "8.3", "8.4", "8.5"]

[compat."6.3".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]
```

含义：

- `compat` 的 key 是组件自己的版本线，必须与 `source.toml` 的版本线集合一致。
- `series` 是这条版本线支持的宿主产品系列；宿主产品名由 `extends` 固定，不在每个格子里重复。
- `platform` 可选，是这条版本线的平台限制。
- `deps` 可选，是这条版本线对依赖槽允许的版本线。
- 兼容矩阵按自身版本线列出；反向的“某 PHP 系列有哪些可用 Swoole 线”由索引在内存中展开，不在文件中另写一份。

矩阵只声明允许的组合，不声明默认值；默认线仍写在 bundle。暂时没有任何 Swoole 版本线支持 PHP 8.6 时，PHP 8.6 没有 Swoole 候选，bundle 不能列出 Swoole，显式选择也必须报错。

Recipe 的 Star 中不再写 `LINES` 一类兼容声明，只保留选定版本线后的构建规则。

### 5.4 扩展关系不等于普通依赖

需要明确：

```text
swoole extends php
```

与：

```text
swoole depends_on openssl
```

具有不同的含义。

前者表达宿主扩展关系。

后者表达构建或运行依赖关系。

不能用普通依赖替代扩展关系，也不能因为声明了扩展关系，就认为它自动拥有所有构建依赖。

扩展最终如何安装和集成，仍然由现有 Recipe 的构建及产品集成规则决定。

### 5.5 Nginx 第三方模块

Nginx 的第三方模块也可以独立成为 Component Package。

例如：

```toml
schema = 1

kind = "component"
name = "lua-nginx-module"

extends = "nginx"

recipe = "lua-nginx-module.star"
```

这里的 `extends` 表达它属于 Nginx 的外部组件。

但是它与 PHP 运行时扩展的集成方式不同。

Nginx 模块可能通过：

- `--add-module`
- `--add-dynamic-module`

等方式参与 Nginx 构建。

具体采用静态集成还是动态模块，由组件 Recipe 和产品构建配置负责。

`extends` 不负责决定这些构建细节。

## 6. 产品内置扩展与外部扩展

需要明确区分两种不同的扩展。

### 6.1 产品内置扩展

产品源码本身提供的扩展，属于产品 Package。

例如：

```text
php/
    package.toml
    php.star
    source.toml

    ext/
        ext-openssl.star
        ext-curl.star
        ext-ffi.star
```

这些扩展：

- 不需要独立的 Package。
- 不需要独立的 Source。
- 不拥有独立的软件补丁版本体系。
- 跟随产品包的版本系列。
- 可以拥有自己的 Component Recipe。
- 可以在产品包内使用产品源码树进行构建。

PHP 不同系列的内置扩展集合可能不同，因此可以通过不同产品 Package 表达不同的内置资源集合。

### 6.2 外部扩展

外部上游项目提供的扩展应独立成为 Component Package。

例如：

```text
components/php/
    redis/
        package.toml
        redis.star
        source.toml

    swoole/
        package.toml
        swoole.star
        source.toml
```

这些扩展：

- 有自己的软件身份。
- 有自己的源码来源。
- 有自己的版本体系。
- 有自己的构建定义。
- 主动声明扩展哪个产品。
- 可以被多个产品版本系列使用，只要兼容关系允许。

不能因为最终集成到 PHP，就将外部扩展的源码、版本和 Recipe 放回 PHP 产品包。

### 6.3 内置扩展的索引声明

内置扩展没有自己的版本线，版本跟随产品包。依赖线约束同样属于索引信息，写在产品包的 `package.toml` 中，不写在 Star 中。

原 `PRODUCT_LINES`（默认约束同名依赖）和 `PRODUCT_DEP_LINES`（约束指定依赖槽）统一为 `deps`：按产品系列和依赖槽列出允许的版本线。

示例（PHP 8.4 / 8.5 共用一个产品包）：

```toml
schema = 1
kind = "product"
name = "php"
series = ["8.4", "8.5"]
id = "php"
extendable = true

recipe = "php.star"

[components.openssl]
recipe = "ext/ext-openssl.star"

[components.openssl.deps."8.4"]
openssl = ["1.1.1", "3.0", "3.5"]

[components.openssl.deps."8.5"]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]

[components.gd]
recipe = "ext/ext-gd.star"

[components.gd.deps."8.5"]
libpng = ["1.6"]
jpeg = ["3.1"]
```

规则：

- 产品包中声明的内置组件作用于该包 `series` 的全部系列；如果某个扩展只在部分系列存在，应拆成不同产品包。
- 内置组件的身份由 `(产品名, 系列, 组件名)` 推导。
- 某一系列没有写 `deps`，表示没有额外依赖线约束；写了某个依赖槽就按列出的版本线严格约束。
- 内置组件没有自己的 `source.toml` 版本线，使用产品版本，跟随产品包的 `source.toml`。
- Star 只描述构建、feature、`needs` 和 configure，不再声明 `PRODUCT_LINES` / `PRODUCT_DEP_LINES`。
- 包的 Recipe 清单由主 `recipe` 路径和每个内置组件的 `recipe` 路径共同构成；未登记的 `.star` 文件不能被加载。

## 7. Package 的身份和作用域

不同类型的 Package 具有不同的身份规则。

| 类型 | Package 身份 | 版本组织 |
|---|---|---|
| Product | 产品名称 + 产品系列 + 产品包标识 `id` | 一个或多个系列 |
| Component | 宿主产品 + 组件名称 | 一个或多个自身版本系列 |
| Dep | 依赖名称 | 一个或多个版本系列 |
| Tool | 工具名称 | 一个或多个版本系列 |

### 7.1 产品包身份

一个产品可以有多个 Package。同一产品系列可以由多个产品 Package 提供，它们用各自的产品包标识 `id` 区分。

产品本身没有 `variant` 字段：PHP 的 SAPI、线程模型、静态或共享形态，以及 FrankenPHP 方向，都是“产品包 + Bundle + 用户参数”组合产生的构建结果，不是产品包的固定身份属性。

例如：

```text
PHP Package A:
    product = "php"
    series = ["8.4", "8.5"]
    id = "php"

PHP Package B:
    product = "php"
    series = ["8.6"]
    id = "php"

PHP Package C:
    product = "php"
    series = ["8.6"]
    id = "php-frankenphp"
```

身份检查以：

```text
(product, series, id)
```

为单位。

因此：

- PHP 8.6 的标准能力和 FrankenPHP 方向可以由两个不同 Product Package 提供，因为它们的 `id` 不同。
- 同一 `(product, series, id)` 只能有一个 Product Package 提供。
- Bundle 通过 `package` 字段指定具体产品包标识 `id`；不存在时直接报错，不回退到其他产品包。

`id = "php-frankenphp"` 的产品包只声明自己支持的能力，例如只提供 FrankenPHP 所需的 SAPI、线程模型和组件；Recipe 因此不需要写标准包中的所有分支。产品包能力由 Recipe、索引和领域声明决定，不由 `id` 字段自动推导。

目录名称变化不能改变产品版本的逻辑身份。

### 7.2 内置组件身份

产品包内的内置扩展 Recipe 按：

```text
(product, series, id, component)
```

确定身份。

例如：

```text
(php, 8.4, php, openssl)
(php, 8.5, php, openssl)
(php, 8.6, php, openssl)
(php, 8.6, php-frankenphp, openssl)
```

即使目标都叫 `openssl`，它们仍然属于不同产品系列或不同产品 Package 的资源作用域。

同一 `(product, series, id)` 不能由两个来源重复提供同一个组件。

### 7.3 外部组件身份

外部组件包按：

```text
(extends, component name)
```

确定组件身份。

例如：

```text
(php, swoole)
(php, redis)
(nginx, lua-nginx-module)
```

具体某个外部组件目标能否用于宿主产品的某个系列，再由 Recipe 的兼容关系决定。

同一个宿主产品系列中的同名扩展不能出现多个来源。

### 7.4 依赖和工具身份

依赖包：

```text
(dep, name)
```

工具包：

```text
(tool, name)
```

不同版本系列仍然由同一个 Package 管理，除非实际资源边界要求拆分。

## 8. 内置扩展和外部扩展的冲突规则

产品包内置扩展和外部组件包可能出现相同目标名称。

必须明确唯一来源。

例如，某个 PHP 产品包已经提供内置 `openssl` 扩展，不能再由外部 PHP 扩展包为同一 `(product, series, id)` 提供另一个相同身份的 `openssl` 目标。

规则：

- 同一 `(product, series, id, component)` 只能存在一个来源。
- 内置扩展由某个产品包提供时，不允许外部扩展在相同产品系列和相同产品包 `id` 提供相同身份。
- 外部扩展可以通过兼容范围明确排除已由产品内置实现的产品系列或产品包。
- 如果出现多个候选，直接报错。
- 如果没有候选，明确报出缺少的扩展提供者。
- Bundle 的默认组件选择和显式组件选择都不能静默解决身份冲突。

不建立隐式优先级，不让目录扫描顺序决定最终使用哪个扩展。

## 9. 公共配置和包内资源

Repository 包含 `packages/` 和 `bundles/` 两类资源；跨包共享配置不属于具体 Package。例如：

```text
repository/
    packages/
        defs.star
        images.toml
        toolchain.toml
        ...
    bundles/
        platform/
        product/
```

其职责：

| 资源 | 职责 |
|---|---|
| packages/defs.star | 公共 Starlark 构造函数 |
| packages/images.toml | 构建环境镜像 |
| packages/toolchain.toml | 工具链共享配置 |
| bundles/platform/ | Platform Bundle，平台环境默认配置 |
| bundles/product/ | Product Bundle，产品场景的入口和默认配置 |

包内资源：

```text
_profile.star
entry.sh
ext/
其他构建辅助文件
```

归各自 Package 所有。

包内所有相对路径以 Package 根目录为基准。

不从父目录推导共享文件，不通过相对路径引用其他 Package 的私有资源。

公共配置也不反向引用某个包的私有实现。

## 10. Bundle 与 Package 的关系

Bundle 是默认配置和入口，不拥有产品、扩展和依赖的构建定义。Package 声明能力范围，Bundle 选择或关联一个 Package 能力并给出一套默认配置；Package 不包含、不知道也不反向依赖 Bundle。

Bundle 只通过逻辑身份关联 Package，不引用物理目录路径。产品、组件、依赖和工具都按逻辑名解析；内置扩展和外部扩展之间的选择遵循前面的唯一身份规则。

### 10.1 两类 Bundle

| 类型 | 作用 | 是否关联产品 Package |
|---|---|---|
| Platform Bundle | 平台环境默认：toolchain/linker、跨产品共享依赖默认线、dep features、平台 target 默认 | 否 |
| Product Bundle | 产品场景默认：SAPI、线程模型、默认组件、组件 preset、产品依赖线、产品 feature 等 | 是，通过 `package` 关联具体产品 Package 的 `id` |

Repository 中 `packages/` 和 `bundles/` 并列；Bundle 文件平铺在对应目录下：

```text
bundles/
├── platform/
│   ├── fedora43.toml
│   └── debian13.toml
└── product/
    └── php/
        ├── php-8.6.toml
        ├── php-8.6-zts-fpm.toml
        ├── php-8.6-frankenphp.toml
        └── php-8.5.toml
```

### 10.2 Bundle 内容声明

Platform Bundle 示例：

```toml
# bundles/platform/fedora43.toml
name = "fedora43"
default = true

# toolchain / deps / dep_features / target 默认等
```

Product Bundle 示例：

```toml
# bundles/product/php/php-8.6.toml
product = "php"
series = "8.6"
package = "php"
name = "default"
default = true

# sapi / thread_safety / default_components / deps 等
```

```toml
# bundles/product/php/php-8.6-frankenphp.toml
product = "php"
series = "8.6"
package = "php-frankenphp"
name = "frankenphp"
default = false

# 只写 FrankenPHP 方向的默认组合
```

规则：

- 文件名只用于人阅读，Bundle 的身份由文件内容声明。
- Product Bundle 必须声明 `product`、`series`、`package`、`name`；`package` 是产品包 `id`，不是产品变体。Platform Bundle 声明 `name`，不声明产品或产品包。
- `package` 必须能在已加载的产品 Package 索引中找到对应的 `(product, series, id)`；找不到直接报错，不回退到其他产品包。
- `name` 是方案名，供以后 CLI 显式选择；当前不设计 CLI 参数。
- `default = true` 是默认方案标记；省略或 `false` 表示非默认。
- 一个 `(product, series)` 只有一个默认 Bundle；其他同系列 Bundle 是非默认入口。
- 产品构建形态（SAPI、线程模型、静态/共享等）由所选产品包、Bundle 默认值和用户参数组合产生，不写入产品包身份，也不由 Bundle 的 `name` 代替。

### 10.3 默认 Bundle 的查找和选择

遍历顺序固定为：**按相对路径字典序排序后遍历**，不依赖文件系统 `readdir` 顺序。

Platform：

1. 遍历 `bundles/platform/`，逐个读取 Bundle 声明。
2. 遇到第一个 `default = true` 的 Platform Bundle，选中并停止平台方案遍历。
3. 多个 `default = true` 时不判断冲突，按排序后的第一个选中，后面的不再加载。
4. 找不到任何 `default = true`：平台默认层为空，只使用 Product Bundle 和用户显式配置。

Product：

1. 按 `(product, series)` 作用域分别查找；遍历 `bundles/product/<产品>/`，逐个读取声明。
2. 只看声明中 `product` 和 `series` 都匹配当前目标的文件，再找其中第一个 `default = true` 的 Bundle。
3. 命中后停止该 `(product, series)` 作用域的遍历；非默认文件跳过，不加载、不合并。
4. 同系列多个 default 时不判断冲突，按排序后的第一个选中。
5. 停止只针对当前 `(product, series)`，不影响同一产品目录下其他系列的默认查找。
6. 当前系列找不到 default：默认安装无法确定方案，报错。

非默认 Bundle 当前只作为备选入口存在，不自动参与合并和校验；以后 CLI 支持显式选择时再按 `(product, series, name)` 或平台方案名选中。

### 10.4 叠加顺序

Platform Bundle、Product Bundle 和用户显式配置叠加时，优先级为：

```text
用户显式配置 > Product Bundle > Platform Bundle
```

- 同一张表按键合并；标量、列表按现有 Bundle 规则覆盖，不做隐式拼接。
- 平台 Bundle 中的依赖默认线只在所选产品 Package 的依赖图需要该槽时生效；Package 不支持的版本线、组件、SAPI、线程模型或 Feature 不能被 Bundle 强行打开。
- 最终配置违反 Package 的兼容矩阵、feature 约束或依赖线约束时报错，并指出来自哪个 Bundle 或用户参数。

### 10.5 Bundle 与产品 Package 能力边界

- 通用产品包能力范围可以很大，支持多种 SAPI、线程模型、组件和依赖组合；对应可以按场景提供多个 Product Bundle 入口。
- 定制产品包可以只为特定目标实现少量路径，例如 `id = "php-frankenphp"` 的产品包；它的 Recipe 不需要写通用包中的全部分支，通常一个入口即可。
- 同一个产品包也可以被不同 Bundle 配置成不同的产品形态，例如 NTS 默认包和 ZTS fpm 方案；产品形态是组合结果，不是包内固定字段。
- Bundle 是默认配置和入口，不需要穷举或覆盖 Package 的所有组合；用户显式覆盖的配置仍由 Package/Recipe 能力检查。
- 新增、删除或重命名 Bundle 不改变 Package 身份和构建规则；一个 Package 可以被多个 Bundle 作为默认入口，一个 Bundle 只关联一个产品 Package 的 `id`。

## 11. 第一阶段：Nginx

第一阶段以 Nginx 为主，完成完整 Package 分包链路。

建议组织：

```text
packages/
│
├── product/
│   └── nginx/
│       ├── package.toml
│       ├── nginx.star
│       ├── source.toml
│       ├── _profile.star
│       └── entry.sh
│
├── components/
│   └── nginx/
│       ├── lua-nginx-module/
│       │   ├── package.toml
│       │   ├── lua-nginx-module.star
│       │   └── source.toml
│       │
│       └── ngx-brotli/
│           ├── package.toml
│           ├── ngx-brotli.star
│           └── source.toml
│
├── dep/
│   ├── openssl/
│   ├── pcre2/
│   ├── brotli/
│   └── luajit/
│
└── ...
```

Nginx 产品包先统一管理：

- 1.29
- 1.30
- 1.31

第三方模块独立成为 Component Package。

Nginx 自带模块继续留在产品 Recipe，不全部拆成独立 Package。

LuaJIT 等基础库独立成为 Dep Package。

Lua 模块、lua-resty-core、lua-resty-lrucache 等资源需要根据其实际独立源码和构建角色分别确定 Package 类型，不能仅仅因为它们共同参与 Lua 功能就混为一个包。

第一阶段重点验证：

- 一个产品 Package 管理多个版本系列。
- 多个版本系列使用同一个 Source。
- 第三方模块独立成为 Package。
- `extends` 能表达产品和外部组件的关系。
- 组件的构建集成方式仍由 Recipe 决定。
- 多个组件共用同一依赖 Package。
- Bundle 能够通过逻辑身份组合资源。

不为了验证分包体系而同时引入大量新的 Nginx 功能。

## 12. 第二阶段：PHP

Nginx 完成实际分包实践后，再迁移 PHP。

PHP 重点验证：

- 不同 PHP 系列可以根据内置扩展资源划分不同产品 Package。
- PHP 8.4 和 8.5 在资源集合一致时可以共用一个 Package。
- PHP 8.6 等内置扩展集合不同的系列可以独立成为 Package。
- 同一 PHP 系列可以有多个产品 Package，以不同 `id` 区分，例如标准 PHP 和只为 FrankenPHP 集成的 PHP；Bundle 通过 `package` 字段关联产品包 `id`。
- 内置扩展 Recipe 继承所属产品 Package 的系列作用域。
- Swoole、Redis 等外部扩展独立成为 Component Package。
- 外部扩展声明 `extends = "php"`。
- 一个外部扩展可以管理多个自身版本系列。
- 外部扩展通过 `package.toml` 的 `[compat]` 按自身版本线声明支持多个 PHP 系列。
- 内置扩展和外部扩展出现同名身份时必须明确报错。
- 多个 PHP 产品 Package 可以共享 OpenSSL、libcurl 等依赖 Package。
- Product Bundle 按 `(product, series)` 查找默认方案，并通过 `package` 找到对应产品包 `id`；非默认方案留待后续显式选择。

PHP 阶段是验证产品包内部多 Recipe 组织和外部扩展关系的重要阶段。

## 13. 其他产品和后续演化

GreatSQL 和其他未来产品按照同样的原则组织。

不要求所有产品采用相同的内部结构。

产品本体负责自己的产品构建定义。

第三方组件负责自己的上游源码和构建定义。

依赖库负责自己的源码、版本和构建规则。

扩展关系明确表达宿主产品。

不同产品的版本组织方式可以不同：

- PHP 可以因为内置扩展集合差异拆成多个产品包。
- Nginx 可以让多个版本系列共用产品包。
- Swoole 可以在一个组件包中管理多个版本系列。
- OpenSSL 可以在一个依赖包中管理多个版本系列。

不为了未来可能出现的特殊情况提前建立复杂抽象。

遇到实际资源边界变化时，再调整 Package 组织。

## 14. 旧 recipes 的处理

旧 `recipes/` 保留原样。

它不作为新 Package 的事实来源。

新 Package 只通过 `package.toml` 识别。

迁移以完整可运行的依赖闭包为单位：

- 不只迁移产品本体而保留依赖在旧目录。
- 不让新旧目录对同一个逻辑身份同时提供定义。
- 不建立新 Package 对旧 Recipe 私有文件的长期依赖。
- 可以按产品逐步迁移，但不能长期形成两套事实来源。

第一阶段 Nginx 完成后，尚未迁移的产品仍然处于旧体系，不参与新 Package 的资源解析。

## 15. 本方案的核心原则

1. **Package 是资源边界，不是软件补丁版本边界。**

   一个 Package 可以管理一个或多个版本系列。

2. **产品包的系列分组由资源组织决定。**

   不强制一个产品系列对应一个 Package，也不要求一个软件只能有一个 Package。

3. **Package、Recipe、Source 各司其职。**

   包身份、兼容矩阵和依赖线约束归 `package.toml` 索引，构建规则归 star，源码版本和下载规则归 `source.toml`。扫描阶段只读索引即可完成候选与冲突检查。

4. **产品可以包含内置组件 Recipe。**

   内置组件属于产品资源，继承产品的系列作用域。

5. **外部扩展独立成为 Component Package。**

   扩展包通过 extends 声明宿主产品，自身管理源码、版本和构建规则。

6. **扩展关系与普通依赖关系分离。**

   extends 表达宿主关系，依赖声明表达实际构建或运行依赖。

7. **版本兼容关系归 `package.toml` 索引。**

   外部组件的兼容矩阵、内置组件的依赖线约束都在索引中声明；Star 只保留构建规则，不在索引和 Recipe 中重复维护兼容条件。

8. **Source 按 Package 管理。**

   一个 Package 不混合多个独立源码来源。

9. **Package 身份必须唯一。**

   产品按 `(product, series, id)`、内置扩展和外部扩展都有明确作用域，Package 身份冲突直接报错。Bundle 的默认选择按排序路径取第一个 `default`，不额外判断冲突。产品不声明 `variant`，静态/共享等变体只属于基础库和构建形态。

10. **目录和文件名不决定程序语义。**

    Package 身份由 `package.toml` 内容确定；Bundle 的产品、系列、产品包标识、方案名和默认标记也由文件内容声明；目录和文件名只负责组织和阅读。

11. **Bundle 是入口和默认配置。**

    Bundle 不定义 Package 能力，不拥有 Package；Platform Bundle 提供平台环境默认，Product Bundle 通过 `package` 关联产品 Package 的 `id`。Bundle 不需要穷举所有组合；通用或定制产品 Package 都可以通过对应入口使用。

12. **渐进式演化。**

    先用 Nginx 验证，再扩展 PHP 和其他产品，不提前建设复杂抽象；非默认 Bundle 的 CLI 选择方式留待后续开发。

## 16. 尚待确认的事项

以下内容仍属于后续设计讨论，不提前锁定具体字段规格：

- `package.toml` 的最终字段集合及 schema 版本规则。
- 产品包 `series` 多值声明的最终格式。
- 多个产品系列如何在产品 Recipe 中继承包身份。
- `package.toml` 中内置组件条目的最终字段形态。
- `extendable` 与 `extends` 的最终字段形式及校验规则。
- 产品包系列分组时，内置扩展集合差异的具体判定边界。
- Bundle 对内置扩展与外部扩展的匹配规则。
- 外部组件是否需要对特定产品包 `id` 增加兼容维度，以及产品包 `id` 与 Bundle `package` 字段的最终命名。
- 非默认 Platform / Product Bundle 的 CLI 选择方式（后续开发）。
- 迁移期新旧资源的切换边界。

这些问题围绕 Nginx 和 PHP 的实际分包经验继续讨论。

**本方案是持续演化的设计基础，不要求机械执行所有示例，也不提前锁定未来所有产品的 Package 结构。**

---

## 参考资料

Spack 官方文档：

- [Packaging Guide – Defining a Package](https://spack.readthedocs.io/en/latest/packaging_guide_creation.html)
- [Spack Extensions](https://spack.readthedocs.io/en/latest/packaging_guide_creation.html#extensions)
- [Spack Package API](https://spack.readthedocs.io/en/latest/package_api.html)

借鉴重点：

- 一个软件 Package 管理多个版本。
- 通过版本条件表达不同版本的构建差异。
- 宿主产品使用 `extendable` 声明扩展能力。
- 独立扩展包通过 `extends` 声明宿主产品。
- 扩展关系与普通依赖约束分别表达。
