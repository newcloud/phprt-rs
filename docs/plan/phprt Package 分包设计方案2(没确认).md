# phprt Package 分包设计方案

**状态：设计讨论中（持续演化）**

## 1. 设计目标

当前 `recipes/` 的组织方式已经不能满足 phprt 作为通用构建工具的发展方向。

现有方式将产品、组件、依赖、版本数据和上游更新规则分散在不同目录中。随着支持的产品和构建资源增加，Recipe 之间逐渐形成了不必要的目录和文件耦合。

本次设计的目标是将产品、组件和依赖拆分成独立 Package。

每个 Package 都具有独立的身份、构建定义以及必要的源码来源配置。

phprt 的构建资源统一组织在 `packages/` 下，但包的身份和类型由包自己的 `package.toml` 描述，而不是由目录名称决定。

核心原则：

- 每个 Package 都是独立的资源组织单位。
- 每个 Package 可以包含一个或多个 Recipe。
- Package 不等于一个具体的软件补丁版本。
- 一个 Package 可以支持一个或多个版本系列。
- Recipe 负责构建规则和版本兼容关系。
- 源码下载和在线升级配置统一放在可选的 `source.toml`。
- 包之间通过逻辑名称建立关系，不通过物理文件路径建立关系。
- 不同类型的 Package 不要求采用相同的内部目录结构。

本方案只讨论 Package 的拆分、组织和职责，不涉及 Rust 代码修改、加载器、Resolver 或构建内核开发。

## 2. Package 的基本组成

一个 Package 采用三个基础文件：

```text
package/
    package.toml
    xxx.star
    source.toml
```

其中 `source.toml` 是可选文件。

| 文件 | 职责 | 必需 |
|---|---|---|
| package.toml | Package 的身份、类型、归属和内部 Recipe 清单 | 是 |
| xxx.star | 构建定义、版本线、产品兼容关系和依赖关系 | 是 |
| source.toml | 源码版本、下载地址、校验和、在线更新规则 | 否 |

### 2.1 package.toml

Package 的入口文件。

描述：

- 包的类型。
- 包的软件名称。
- 包所属的产品（需要时）。
- 包所属的产品系列（需要时）。
- 包的其他身份信息。
- 包内部有哪些 Recipe。

它回答的问题是：

**这个包是什么？它负责哪些构建资源？**

### 2.2 xxx.star

Package 的构建定义。

它描述：

- 产品、组件或依赖的实际构建方式。
- 支持的版本系列。
- 各版本系列的构建差异。
- 支持哪些产品版本。
- 依赖哪些其他构建资源。
- 构建参数及其他构建规则。

它回答的问题是：

**这个包如何构建？支持哪些版本和组合？**

继续保留当前 Recipe 的 Starlark 声明方式和多版本声明能力，不因为增加 Package 就重新设计一套构建 DSL。

### 2.3 source.toml

Package 的源码来源配置。

它统一承担当前 `catalog.toml` 和 `upstream` 的职责。

内容包括：

- 软件版本线。
- 具体补丁版本。
- 源码下载 URL。
- SHA256。
- 上游查询配置。
- 在线升级规则。

它回答的问题是：

**这个包从哪里获取源码？有哪些可用版本？是否支持在线更新？**

不再把 Catalog 和 Upstream 拆成两个文件。

## 3. source.toml 的可选性

不是每个 Package 都需要下载自己的源码，也不是每个 Package 都需要在线升级。

因此 `source.toml` 不应该是强制文件。

分为三种情况。

### 3.1 需要下载，支持在线升级

```text
openssl/
    package.toml
    openssl.star
    source.toml
```

`source.toml` 包含版本、下载地址、SHA256 和上游更新配置。

这是最完整的源码管理方式。

### 3.2 需要下载，但版本固定

```text
some-library/
    package.toml
    some-library.star
    source.toml
```

`source.toml` 只声明固定版本及其下载信息，不声明上游更新规则。

固定版本不代表没有源码来源。

这种情况下仍然需要保存下载地址和校验和，但不需要在线升级能力。

### 3.3 不需要下载源码

```text
some-component/
    package.toml
    some-component.star
```

不存在 `source.toml`。

例如某些直接使用产品源码树中已有代码的组件，或者只负责检查系统环境的构建资源。

没有独立源码来源，就没有必要增加空的 source.toml。

**是否存在源码来源，与是否支持在线升级，是两个独立问题。**

## 4. Package 的版本组织方式

这是整个分包设计的重要部分。

Package 不能简单地等同于一个具体软件补丁版本。

需要区分三个概念：

| 概念 | 示例 | 含义 |
|---|---|---|
| 软件身份 | PHP、OpenSSL、Redis | 这是什么软件 |
| 版本系列 | PHP 8.5、OpenSSL 3.5 | 这个软件支持哪条版本线 |
| 具体补丁 | PHP 8.5.13、OpenSSL 3.5.10 | 实际下载和构建的版本 |

不同 Package 的版本组织方式可以不同。

不能强制产品、组件和依赖全部使用相同的版本划分策略。

### 4.1 产品包：按照产品系列拆分

产品包以产品名称和版本系列为边界。

例如：

```text
packages/
    product/
        nginx-1.30/
        php-8.5/
        php-8.6/
```

PHP 8.5 是一个独立 Package。

它表示 PHP 产品的 8.5 系列，而不是固定的 PHP 8.5.13。

`package.toml`：

```toml
schema = 1

kind = "product"
name = "php"
series = "8.5"
```

实际补丁版本由 `source.toml` 管理：

```toml
[versions."8.5"]
artifacts = [
    { version = "8.5.11", url = "...", sha256 = "..." },
    { version = "8.5.12", url = "...", sha256 = "..." },
    { version = "8.5.13", url = "...", sha256 = "..." },
]

[upstream]
# 上游更新规则
```

因此：

- PHP 8.5.13 是一个具体源码版本。
- PHP 8.5 是一个产品系列。
- PHP 8.5 Package 负责整个 8.5 系列。
- 8.5.13 升级到 8.5.14，不需要创建新的 Package。

PHP 8.6 则有自己的 Package，可以拥有不同的构建定义和内置扩展。

### 4.2 依赖包：一个包支持多个版本系列

基础依赖通常按照软件身份拆分，而不是按照版本系列拆分。

例如：

```text
packages/
    dep/
        openssl/
            package.toml
            openssl.star
            source.toml
```

`package.toml`：

```toml
schema = 1

kind = "dep"
name = "openssl"
```

`openssl.star`：

```python
LINES = {
    "3.0": {
        # 3.0 系列构建定义
    },

    "3.5": {
        # 3.5 系列构建定义
    },

    "4.0": {
        # 4.0 系列构建定义
    },
}
```

`source.toml`：

```toml
[versions."3.0"]
artifacts = [
    { version = "3.0.17", url = "...", sha256 = "..." },
    { version = "3.0.22", url = "...", sha256 = "..." },
]

[versions."3.5"]
artifacts = [
    { version = "3.5.9", url = "...", sha256 = "..." },
    { version = "3.5.10", url = "...", sha256 = "..." },
]

[versions."4.0"]
artifacts = [
    { version = "4.0.3", url = "...", sha256 = "..." },
]

[upstream]
# 上游更新规则
```

这样 OpenSSL 可以在同一个 Package 中管理多条版本线。

它不属于 Nginx，也不属于 PHP。

不同产品都可以使用同一个 OpenSSL Package 中的版本。

### 4.3 组件包：一个包支持自己的多个版本线和产品兼容关系

以 Redis PHP 扩展为例：

```text
packages/components/php/redis/
    package.toml
    redis.star
    source.toml
```

`package.toml`：

```toml
schema = 1

kind = "component"
name = "redis"
product = "php"
```

`redis.star`：

```python
LINES = {
    "6.3": {
        "product": ["8.2", "8.3", "8.4", "8.5", "8.6"],
    },

    "6.4": {
        "product": ["8.3", "8.4", "8.5", "8.6"],
    },
}
```

`source.toml`：

```toml
[versions."6.3"]
artifacts = [
    { version = "6.3.0", url = "...", sha256 = "..." },
]

[versions."6.4"]
artifacts = [
    { version = "6.4.0", url = "...", sha256 = "..." },
]

[upstream]
# PECL 上游更新规则
```

这里有两个不同的版本维度：

1. Redis 自身的版本系列。
2. Redis 支持的 PHP 产品系列。

前者决定 Redis 自己有哪些可用版本。

后者决定 Redis 能与哪些 PHP 版本组合。

这两种关系必须保留在不同的语义层中。

## 5. package.toml 与 xxx.star 的职责边界

需要避免 Package 和 Recipe 重复声明同一份信息。

建议采用以下职责划分：

| 信息 | 归属 |
|---|---|
| Package 类型 | package.toml |
| Package 软件名称 | package.toml |
| Package 产品归属 | package.toml |
| Package 产品系列 | package.toml |
| Package 内部 Recipe 文件清单 | package.toml |
| Recipe 的实际构建目标 | xxx.star |
| Recipe 的构建参数 | xxx.star |
| Recipe 的版本线构建规则 | xxx.star |
| Recipe 支持的产品版本 | xxx.star |
| Recipe 的依赖声明 | xxx.star |
| 具体补丁版本及下载信息 | source.toml |
| 在线升级配置 | source.toml |

一个 Package 可以包含多个不同类型的 Recipe。

例如：

```text
php-8.6/
    package.toml
    source.toml
    php.star
    ext/
        ext-openssl.star
        ext-ffi.star
        ext-curl.star
```

整个 Package 是 PHP 产品包，但内部 Recipe 可以分别代表：

- PHP 产品。
- OpenSSL 内置扩展。
- FFI 内置扩展。
- Curl 内置扩展。

因此不能要求 Package 类型与每个 Recipe 的 Target 类型完全相同。

### 5.1 避免重复声明

`package.toml` 不应该成为另一个构建 DSL。

例如，不应该在 package.toml 和 redis.star 中同时手工维护完整的版本兼容关系。

Package 描述包本身，Recipe 描述构建目标。

对于 `package.toml` 中的 Recipe 清单，优先只记录文件路径：

```toml
[[recipes]]
path = "redis.star"
```

Recipe 自己通过现有 Starlark 声明构建目标的名称和类型。

不在 manifest 中重复声明 Recipe 的 `kind`、`name` 和兼容性数据。

对于 Package 身份与 Target 身份出现相同字段的情况，后续应继续明确唯一事实来源，不能让维护者需要在两个文件里同时修改同一个语义属性。

## 6. Nginx 第一阶段分包设计

第一阶段只围绕 Nginx 完成一条完整的分包链路。

不同时迁移 PHP、GreatSQL 或其他产品。

建议目录：

```text
packages/
│
├── defs.star
│
├── product/
│   └── nginx-<series>/
│       ├── package.toml
│       ├── nginx.star
│       └── source.toml
│
├── components/
│   └── nginx/
│       │
│       ├── lua-nginx-module/
│       │   ├── package.toml
│       │   ├── lua-nginx-module.star
│       │   └── source.toml
│       │
│       └── ngx_devel_kit/
│           ├── package.toml
│           ├── ngx_devel_kit.star
│           └── source.toml
│
└── dep/
    │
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
    └── luajit/
        ├── package.toml
        ├── luajit.star
        └── source.toml
```

这是初始组织示例，不代表未来必须固定使用这些目录名称。

### 6.1 Nginx 产品包

Nginx 本体独立成为 Product Package。

负责：

- Nginx 本体源码。
- 产品版本系列。
- 产品自身构建定义。
- 产品自身提供的功能模块。

Nginx 自带的模块不需要全部拆成独立 Package。

例如：

- ngx_http_ssl_module
- ngx_http_v2_module
- ngx_http_stub_status_module

它们属于 Nginx 本身的构建能力。

### 6.2 Nginx 第三方组件包

以下属于独立组件：

- lua-nginx-module
- ngx_devel_kit
- headers-more-nginx-module
- echo-nginx-module

每个组件都拥有自己的 Package。

组件包管理自己的源码版本和构建规则。

即使最后通过 `--add-module` 等方式集成进 Nginx，也不改变其独立包的身份。

### 6.3 Nginx 基础依赖包

第一阶段重点包括：

- OpenSSL。
- PCRE2。
- LuaJIT。

每个依赖库独立成为 Dep Package。

例如 LuaJIT 是依赖库，lua-nginx-module 是组件包，二者不能因为共同参与 Lua 功能而合并。

## 7. 包之间的关系

Package 的逻辑关系和物理位置必须分离。

例如：

```text
nginx
    │
    ├── openssl
    │
    ├── pcre2
    │
    └── lua-nginx-module
            │
            ├── ngx_devel_kit
            │
            └── luajit
```

这是概念上的资源关系。

实际构建关系仍由各 Recipe 的现有构建声明负责。

包之间不能通过物理文件路径建立关系。

例如：

- 不通过相对路径引用其他包的 Recipe。
- 不从父目录寻找其他包的构建定义。
- 不根据文件名前缀判断组件的逻辑名称。
- 不根据目录名称确定包的逻辑类型。

包可以改变所在目录，而不改变自身的逻辑身份。

## 8. 公共配置和包内资源

跨包共享配置不属于具体 Package。

例如：

```text
packages/
    defs.star
    bundles/
    images.toml
    toolchain.toml
```

这些文件属于 Package 体系的公共配置层。

其中：

- `defs.star`：公共 Starlark 构造函数。
- `bundles/`：跨包的产品、版本系列和平台组合策略。
- `images.toml`：构建环境镜像配置。
- `toolchain.toml`：工具链共享配置。

与之相对，`_profile.star`、`entry.sh` 等包内辅助文件属于各自 Package。

不应该为了共享配置而让 Package 相互引用其他 Package 的私有文件。

## 9. 包目录的组织原则

当前建议使用：

```text
packages/
    product/
    components/
    dep/
```

这些目录只是方便维护者浏览和管理。

它们不具有程序语义。

未来即使变成：

```text
packages/
    vendor/
        openssl/
```

也不会因为目录变化而改变 OpenSSL 的包类型。

Package 的基本身份只由自己的 `package.toml` 描述。

一个 Package 应该可以独立阅读、移动和理解，不需要依靠旧 `recipes/` 中的隐式文件才能明确自己的构建规则。

## 10. 第一阶段及后续演化

### 第一阶段：Nginx

完成：

- Nginx 产品包。
- OpenSSL、PCRE2 等基础依赖包。
- lua-nginx-module 等第三方组件包。
- LuaJIT 等组件依赖包。
- 必要的构建工具包。
- 各个 Package 的身份、源码来源和构建规则拆分。

重点验证 Package 的组织边界，而不是追求一次迁移所有 Nginx 模块。

### 第二阶段：其他产品

Nginx 完成实际分包实践后，再逐步推广。

后续包括：

- PHP。
- GreatSQL。
- 其他产品。
- 其他独立扩展和依赖库。

PHP 未来可以采用每个产品系列一个 Package 的方式。

同一个产品 Package 可以包含产品本体和该版本的内置扩展 Recipe。

独立扩展仍然可以成为单独的 Component Package。

依赖库则可以像 OpenSSL 一样，在一个 Package 中维护多条版本线。

这些是后续扩展方向，不属于 Nginx 第一阶段的迁移范围。

## 11. 旧 recipes 的处理

当前旧 `recipes/` 保留。

不删除，不参与新 Package 设计，也不与新 Package 混合形成两套事实来源。

第一阶段只针对 Nginx 组织新的完整 Package。

未迁移的产品、扩展和依赖仍然保留在旧位置，暂不拆分。

## 12. 当前设计的核心原则

1. **Package 是资源边界，不是补丁版本边界。**

   一个 Package 可以支持一个或多个版本系列。

2. **Package、Recipe、Source 各司其职。**

   包身份归 package.toml，构建规则归 star，源码版本和下载规则归 source.toml。

3. **source.toml 可选。**

   不需要独立源码的包不需要 source.toml；固定版本仍然可以拥有 source.toml，但不配置上游升级规则。

4. **保留当前多版本 Recipe 能力。**

   不能因为分包而丢失一个 Recipe 支持多个版本系列和产品兼容关系的能力。

5. **包内允许多个 Recipe。**

   产品包可以包含本体和内置扩展等不同类型的构建定义。

6. **目录不决定包类型。**

   目录用于组织，Package 的身份由 package.toml 确定。

7. **包之间通过逻辑名称发生关系。**

   不依赖其他 Package 的物理路径。

8. **先用 Nginx 验证，再推广。**

   不提前为了未来产品一次性构建复杂的抽象体系。

## 13. 尚待继续讨论的问题

以下问题暂不作为已经确定的规格：

- Package 内多个 Recipe 的身份和组织关系如何表达得更自然。
- Package 身份与 Recipe Target 身份之间可能重叠的字段如何避免重复维护。
- 产品系列与具体补丁版本之间的边界如何在不同产品中表达。
- 多个版本系列是否允许使用不同数量或不同结构的 Recipe。
- 固定版本、固定源码和不支持在线升级的具体表达形式。
- source.toml 中版本线、源码补丁和上游更新规则的最终字段结构。
- 特殊依赖包与实际源码名称不一致时的身份表达。
- Bundle 与 Package 之间的默认组合关系。

这些问题应该围绕 Nginx 的实际分包经验继续讨论，不需要提前设计出完整而复杂的通用规格。

**本方案是 Package 分包设计的持续讨论基础。设计允许根据实际分包中发现的问题逐步演化，不要求机械地执行当前所有示例。**
