# phprt Package 分包设计方案

**状态：设计讨论中**

## 1. 设计目标

当前 `recipes/` 的组织方式已经不能满足 phprt 作为通用构建工具的发展方向。

现有方式主要按照产品、组件、依赖等类型划分目录，Recipe、Catalog、Upstream 以及相关资源分散在不同位置。随着支持的产品和构建资源不断增加，这种组织方式会使构建定义之间产生不必要的耦合。

本次设计的目标是将当前 recipes 中的产品、组件、依赖和工具拆分为独立的 Package。

每个 Package 都有自己的目录、入口配置、构建定义、版本数据以及必要的辅助资源。

phprt 的构建资源由 `packages/` 统一组织，但具体的包身份和类型由每个包自己的 `package.toml` 描述，而不是由目录名称决定。

核心目标：

- 每个包具有独立的身份和资源边界。
- 包内的 Recipe、Catalog、Upstream 等资源归属于包自身。
- 包之间通过逻辑名称建立关系，不通过文件路径建立关系。
- 产品、组件、依赖不再因为目录布局而产生直接耦合。
- 新增产品和构建资源时，不需要改变整个资源组织方式。
- 先通过 Nginx 完成一条完整构建链路的分包实践，再逐步推广到其他产品。

本方案只讨论 Package 的组织和拆分设计，不涉及 Rust 加载器、目录扫描、Resolver、Plan 等程序开发设计。

## 2. Package 的基本概念

需要明确区分三个概念：

| 概念 | 职责 |
|---|---|
| Package | 独立的包组织和管理单位 |
| Recipe | 描述一个构建目标的构建定义 |
| Target | Recipe 对应的实际构建目标 |

Package 是一个独立目录。

一个 Package 可以包含一个或多个 Recipe，Recipe 的类型不要求与 Package 的类型相同。

例如：

Nginx 产品包可以包含 Nginx 本体的 Product Recipe。

PHP 产品包未来可以包含 PHP 本体以及该 PHP 版本的内置扩展 Component Recipe。

因此：

- Package 决定资源归属。
- Recipe 决定构建目标及其构建规则。
- Target 描述实际参与构建的对象。

不能把 Package 简化为一个 Recipe 文件的目录。

## 3. Package 的识别与入口

每个 Package 目录都必须包含一个 `package.toml`。

`package.toml` 是 Package 的入口配置，负责描述：

- 包的逻辑类型。
- 包的逻辑名称。
- 所属产品或产品系列（需要时）。
- Catalog 对应的逻辑身份。
- 包内包含的 Recipe 清单。
- Recipe 在包内的位置。

目录结构不代表包的类型。

例如：

```text
packages/
    product/
        nginx-1.30/
            package.toml

    components/
        nginx/
            lua-nginx-module/
                package.toml

    dep/
        openssl/
            package.toml
```

这里的 `product`、`components`、`dep` 只是方便开发者组织和查找资源的目录。

即使未来将一个依赖包移动到其他目录，它的类型也不会改变。

Package 的基本身份只能通过自己的 `package.toml` 确定。

### 3.1 包内 Recipe 清单

Package 可以拥有多个 Recipe。

`package.toml` 应显式声明包内包含的 Recipe，以及每个 Recipe 的逻辑名称和类型。

例如，一个 Package 可以包含：

- 一个 Product Recipe。
- 多个 Component Recipe。

Recipe 的文件名只用于文件定位和阅读，不决定逻辑名称。

例如：

```text
ext/ext-openssl.star
```

文件名是 `ext-openssl`，其逻辑目标名称仍然是 `openssl`。

### 3.2 包的独立性

包内部的资源都归该包所有。

例如：

- `_profile.star`
- `entry.sh`
- `ext/`
- 其他必要的构建辅助文件

这些资源应当可以从 Package 根目录定位。

包不应依赖父目录中的隐式文件，也不应通过相对路径引用其他 Package 中的 Starlark 文件。

公共构造函数等跨包共享资源属于独立的公共配置，不属于任何具体 Package。

## 4. Package 的目录组织方向

第一阶段采用以下目录组织方式：

```text
packages/
│
├── defs.star
│
├── bundles/
│
├── images.toml
│
├── toolchain.toml
│
├── product/
│   └── nginx-<series>/
│       ├── package.toml
│       ├── catalog.toml
│       ├── upstream.toml
│       ├── nginx.star
│       └── ...
│
├── components/
│   └── nginx/
│       ├── lua-nginx-module/
│       │   ├── package.toml
│       │   ├── catalog.toml
│       │   ├── upstream.toml
│       │   └── lua-nginx-module.star
│       │
│       └── ngx_devel_kit/
│           ├── package.toml
│           ├── catalog.toml
│           ├── upstream.toml
│           └── ngx_devel_kit.star
│
└── dep/
    ├── openssl/
    │   ├── package.toml
    │   ├── catalog.toml
    │   ├── upstream.toml
    │   └── openssl.star
    │
    ├── pcre2/
    │   ├── package.toml
    │   ├── catalog.toml
    │   ├── upstream.toml
    │   └── pcre2.star
    │
    └── luajit/
        ├── package.toml
        ├── catalog.toml
        ├── upstream.toml
        └── luajit.star
```

这是第一阶段的目录组织建议，不要求未来所有 Package 都必须放在这些固定目录下。

## 5. 产品包（Product Package）

产品包代表一个具体产品及其产品系列。

第一阶段以 Nginx 为例。

建议按产品系列拆分：

```text
packages/product/
    nginx-<series>/
        package.toml
        catalog.toml
        upstream.toml
        nginx.star
```

每个产品系列是一个独立 Package。

产品包负责：

- 产品自身源码和版本数据。
- 产品本体的构建规则。
- 产品自身的构建选项。
- 产品本身提供的功能模块。
- 产品构建所需要的配置和辅助资源。

产品包不负责管理第三方组件的源码和版本数据。

例如 Nginx 使用的 OpenSSL、PCRE2，以及 Lua Nginx 模块，不应该因为它们参与 Nginx 构建就归入 Nginx 产品包。

产品包通过逻辑名称与其他 Package 建立关系。

## 6. 组件包（Component Package）

组件包代表一个可以独立管理的产品组件。

第一阶段主要验证 Nginx 第三方模块的组织方式。

例如：

- lua-nginx-module
- ngx_devel_kit
- headers-more-nginx-module
- echo-nginx-module

每个组件拥有自己的 Package。

```text
packages/components/nginx/
    lua-nginx-module/
        package.toml
        catalog.toml
        upstream.toml
        lua-nginx-module.star

    ngx_devel_kit/
        package.toml
        catalog.toml
        upstream.toml
        ngx_devel_kit.star
```

组件包负责：

- 自己的上游源码。
- 自己的版本和下载信息。
- 自己的构建规则。
- 自己所需要的依赖关系。
- 自己的产品归属和兼容范围。

组件包独立于 Nginx 产品包存在。

即使组件最终通过 `--add-module` 等方式集成到 Nginx 的构建产物中，也不改变它独立 Package 的身份。

需要区分源码归属和最终构建产物归属。

组件源码归自己的 Package 管理，最终可以集成到产品中。

### 6.1 产品自身模块与第三方组件

Nginx 自身提供的模块和第三方模块需要区别对待。

Nginx 自带的模块，例如：

- ngx_http_ssl_module
- ngx_http_v2_module
- ngx_http_stub_status_module

这些模块属于 Nginx 自身的源码和构建能力，不需要单独拆成 Package。

它们由 Nginx 产品 Recipe 描述和管理。

第三方模块，例如 lua-nginx-module，则拥有独立的上游项目、源码、版本和构建规则，应当成为独立 Component Package。

不能因为它们最终都进入 Nginx，就将两者归为相同的资源类型。

## 7. 依赖包（Dep Package）

依赖包代表可独立构建和管理的基础库。

例如：

- OpenSSL
- PCRE2
- LuaJIT

每个依赖库拥有独立的 Package。

```text
packages/dep/
    openssl/
        package.toml
        catalog.toml
        upstream.toml
        openssl.star

    pcre2/
        package.toml
        catalog.toml
        upstream.toml
        pcre2.star

    luajit/
        package.toml
        catalog.toml
        upstream.toml
        luajit.star
```

依赖包负责自己的源码、版本信息和构建规则。

它不属于某个具体产品。

例如 OpenSSL 可以同时被 Nginx、PHP、GreatSQL 等产品使用，但这些产品不应该各自维护一份 OpenSSL Package。

依赖关系通过逻辑名称建立。

## 8. Nginx 第一阶段的完整关系

第一阶段需要围绕 Nginx 构建一条完整的资源关系链。

主要包含：

**产品：**

- Nginx。

**基础依赖：**

- OpenSSL。
- PCRE2。
- LuaJIT。

**第三方组件：**

- lua-nginx-module。
- ngx_devel_kit。
- 其他实际需要验证的 Nginx 第三方模块。

概念上的关系：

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

这里表示构建资源之间的关系方向，具体的构建依赖、版本兼容和组件启用条件，以各自 Recipe 的实际声明为准。

这一阶段需要验证：

- 产品是否可以独立拥有自己的 Package。
- 第三方模块是否可以独立于产品包管理。
- 不同组件是否能够拥有自己的版本数据。
- 多个组件是否可以使用同一个依赖包。
- 包与包之间能否通过逻辑名称建立关系，而不依赖物理路径。

## 9. Catalog 按包归属

每个 Package 自己拥有 `catalog.toml`。

Catalog 只负责该包对应源码的版本线、补丁版本、下载地址和 SHA256。

不再将所有产品、组件和依赖的版本信息集中在一个全局 catalog.toml 中。

例如：

Nginx 产品包：

```text
nginx-<series>/
    package.toml
    catalog.toml
```

OpenSSL 依赖包：

```text
openssl/
    package.toml
    catalog.toml
```

lua-nginx-module 组件包：

```text
lua-nginx-module/
    package.toml
    catalog.toml
```

Catalog 身份由 `package.toml` 确认。

默认情况下，Catalog 身份可以使用包的逻辑名称。

当包名称与实际上游源码名称不同时，可以在 `package.toml` 中声明 Catalog 身份。

例如：

```toml
kind = "dep"
name = "zlib-ng-compat"
catalog = "zlib-ng"
```

### 9.1 Catalog 的版本线归属

产品包按产品系列拆分，因此每个产品系列包只管理自己的版本线。

组件包和依赖包可以管理自己对应的多条版本线。

允许多个 Package 使用相同的 Catalog 身份，但它们必须负责不同的版本线。

例如：

| Package | Catalog 身份 | 版本线 |
|---|---|---|
| nginx-1.30 | nginx | 1.30 |
| nginx-1.31 | nginx | 1.31 |
| openssl | openssl | 3.5、4.0 |
| lua-nginx-module | lua-nginx-module | 对应上游版本线 |

相同 Catalog 身份下，同一版本线只能有一个 Package 负责。

Catalog 的原有版本比较、补丁保留和注释信息等规则继续保持。

## 10. Upstream 随包管理

Upstream 是 Package 的上游查询资源。

上游查询规则与对应的 Catalog 属于同一个 Package。

例如：

```text
openssl/
    package.toml
    catalog.toml
    upstream.toml
```

更新 OpenSSL 的上游版本时，使用 OpenSSL Package 自己的上游配置，并更新自己的 catalog。

不同 Package 不应该通过一个全局 upstream 文件集中管理查询规则。

对于未来多个产品系列包使用相同上游项目的情况，可以分别拥有自己的上游配置，独立管理各自负责的版本线。

Upstream 的具体描述格式仍属于后续可以继续讨论的设计问题。本阶段首先确定它的归属：随 Package 管理。

## 11. 包之间的关系

Package 的物理目录和逻辑关系必须分离。

例如：

```text
packages/product/nginx-1.30/
packages/components/nginx/lua-nginx-module/
packages/dep/openssl/
```

这些目录的位置只是为了让开发者容易浏览。

实际构建关系应该使用逻辑名称：

```text
nginx
    ├── openssl
    ├── pcre2
    └── lua-nginx-module
```

不能通过以下方式建立包关系：

- 引用其他包的相对目录。
- 从上级目录寻找其他包的 Recipe。
- 通过文件名前缀判断组件关系。
- 根据 `product/`、`components/`、`dep/` 推导包的身份。

Package 的逻辑身份与关系不应该受到物理目录变化的影响。

## 12. 跨包共享配置

有些资源并不属于任何单独 Package，而是跨包共享的公共配置。

例如：

```text
packages/
    defs.star
    bundles/
    images.toml
    toolchain.toml
```

这些资源属于 packages 的公共配置层，不需要创建 `package.toml`。

其职责分别是：

- `defs.star`：各个 Recipe 共用的 Starlark 构造函数。
- `bundles/`：产品、系列及平台相关的默认组合策略。
- `images.toml`：构建环境镜像相关的共享配置。
- `toolchain.toml`：工具链相关的共享配置。

需要坚持的原则：

公共构造函数属于共享层，不属于具体包。

Bundle 负责组织和组合 Package，不应该成为某个产品包的私有构建定义。

Recipe 可以使用公共构造函数，但包之间不通过共享 Recipe 文件形成依赖。

## 13. 第一阶段的范围

第一阶段只围绕 Nginx 展开，不同时迁移 PHP、GreatSQL 或其他产品。

需要完成设计和资源拆分的范围：

1. Nginx 产品包。
2. Nginx 使用的 OpenSSL 依赖包。
3. Nginx 使用的 PCRE2 依赖包。
4. Lua Nginx 模块等第三方组件包。
5. 上述组件实际需要的基础依赖包。
6. Nginx 这条构建链路需要的其他独立工具包。
7. 包之间的逻辑关系和共享配置归属。

第一阶段不要求把所有 Nginx 第三方模块都拆完，而是选取有代表性的模块，验证 Package 的组织方式。

## 14. 后续扩展方向

Nginx 完成分包实践后，再根据实际遇到的问题调整 Package 设计。

之后才考虑其他产品：

- PHP。
- GreatSQL。
- 其他未来产品。

扩展时仍遵循相同的基础原则：

- 每个产品系列是独立产品包。
- 独立扩展或组件可以成为独立组件包。
- 基础依赖独立成为依赖包。
- 产品自身的内置功能不必全部拆成独立包。
- 包之间通过逻辑名称建立关系。
- 共享资源集中放在公共配置层。

不同产品的源码组织和构建方式不必完全相同。

Package 的设计应当容纳这些差异，而不是要求不同产品采用同样的内部目录结构。

## 15. 旧 recipes 的处理边界

当前旧 `recipes/` 保留。

它不再作为新 Package 设计的组成部分，也不与新 `packages/` 混合作为同一套构建资源来源。

旧目录不删除，不在本阶段对未迁移产品和依赖进行拆分。

Nginx 第一阶段以新 Package 组织自己的完整构建资源。

不为了保持旧目录结构而增加新旧 Package 之间的文件依赖。

## 16. 本方案的核心原则

本次分包设计最终要解决的不是目录排列问题，而是构建资源的独立性。

需要坚持以下原则：

**1. Package 独立性**

每个包都有自己的身份、入口、构建定义和所属资源。

**2. 目录无语义**

目录只用于组织和查找，不决定包的分类与身份。

**3. 逻辑关系优先**

产品、组件、依赖通过逻辑名称建立关系，不通过物理路径建立关系。

**4. 资源归属明确**

产品负责本体，组件负责自己的上游项目和构建定义，依赖负责基础库。

**5. 共享与私有分离**

公共构造函数和组合配置属于共享层，包自己的辅助资源属于包自身。

**6. 渐进式演化**

先通过 Nginx 完成完整分包实践，在真实构建关系中检验设计，再逐步扩展到其他产品。

本方案是持续讨论的设计基础，不提前锁定所有 Package 字段、目录细节和未来产品的组织形式。

后续讨论可以根据 Nginx 实际拆包过程中发现的问题持续调整。
