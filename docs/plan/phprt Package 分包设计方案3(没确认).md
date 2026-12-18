# phprt Package 分包设计方案 3

**状态：设计讨论中（没确认）**

本文只讨论 Package 分包的目标、职责边界、身份规则和迁移方向，不涉及 Rust 代码、加载器、Resolver 或构建内核的实现方式。方案尚未定稿，示例不构成最终字段规格。

## 1. 目标

把产品、组件、依赖和工具从当前按类型目录集中管理的 `recipes/` 中拆出来，组织成 `packages/` 下的独立 Package：

- 每个 Package 自己拥有身份、Recipe、可选源码来源和包内辅助资源。
- Package 之间只通过逻辑身份和依赖关系关联，不通过物理文件路径关联。
- 包目录可以移动、重命名，不改变包的逻辑身份、类型和查找结果。
- 一个包可以独立阅读和理解，不依赖旧 `recipes/` 或其他包的私有文件。
- 旧 `recipes/` 保留作为归档，不删除，不作为新 Package 的事实来源。

核心区分：

| 层面 | 职责 | 位置 |
|---|---|---|
| Package | 包是什么、有哪些 Recipe、包的类型和逻辑身份 | `package.toml` |
| Recipe | 目标怎么构建、支持哪些版本线、依赖和产品兼容关系 | `*.star` |
| Source | 源码版本、下载地址、校验和、上游更新规则 | 可选 `source.toml` |
| Bundle | 跨包的产品默认组合和策略，不是包 | `bundles/` |

## 2. Package 的基本组成

```text
package/
    package.toml        # 必需，包入口和身份
    *.star              # 必需，构建定义 Recipe
    source.toml         # 可选，源码版本和在线更新配置
    ...                 # 包内私有资源，例如 _profile.star、entry.sh、ext/
```

### 2.1 package.toml

`package.toml` 是发现 Package 的唯一入口。遍历 `packages/` 时，只要一个目录包含 `package.toml`，这个目录就是一个 Package；目录名和目录层级只用于人阅读和组织，不表达任何程序语义。

`package.toml` 描述：

- `schema`：格式版本。
- `kind`：包的角色，例如 `product`、`component`、`dep`、`tool`。
- `name`：包的逻辑名。
- `product`：组件所属的产品（仅组件包需要）。
- `series`：产品包的版本系列（仅产品包需要）。
- `recipes`：包内要加载的 Recipe 文件列表，按包根目录相对路径书写。

示例（产品包）：

```toml
schema = 1
kind = "product"
name = "php"
series = "8.5"
recipes = ["php.star", "ext/ext-openssl.star", "ext/ext-ffi.star"]
```

示例（组件包）：

```toml
schema = 1
kind = "component"
name = "redis"
product = "php"
recipes = ["redis.star"]
```

示例（依赖包）：

```toml
schema = 1
kind = "dep"
name = "libcurl"
recipes = ["libcurl.star"]
```

`package.toml` 不重复声明 Recipe 的构建参数、版本线兼容关系、依赖关系等内容；它只负责包身份和 Recipe 清单。清单只记录文件路径，Recipe 的目标类型和名称由 Recipe 自己声明，但产品包内的 Recipe 必须遵循下节的组合规则。

### 2.2 Recipe

Package 的构建定义继续使用 Starlark 声明，不因为分包而重新设计构建 DSL。Recipe 负责：

- 目标的实际构建方式。
- 支持的版本线及各线的构建差异。
- 支持的产品版本和产品兼容关系。
- 依赖关系、feature 和构建参数。

### 2.3 source.toml

`source.toml` 统一承担原 `catalog.toml` 和 upstream 配置的职责，放在包根目录：

```toml
[versions."8.5"]
artifacts = [
    { version = "8.5.11", url = "...", sha256 = "..." },
    { version = "8.5.12", url = "...", sha256 = "..." },
    { version = "8.5.13", url = "...", sha256 = "..." },
]

[upstream]
url = "..."
link = '...'
version = '...'
join = "..."
```

职责规则：

- `source.toml` 是可选文件。没有独立源码下载的包不需要它，例如直接使用产品源码树的内置扩展、只检查宿主环境的工具。
- 需要下载源码但版本固定的包仍然需要 `source.toml`，只是不写 `[upstream]`。
- 是否需要源码下载和是否支持在线升级是两个独立问题。
- 一个包最多只有一条独立源码来源流。一个包内如果存在两个需要各自独立下载和升级的软件，应拆成两个包。
- `source.toml` 只属于当前包，不通过全局名称被其他包引用；多个包各自维护自己的 `source.toml`，不同包之间不共享可变版本数据。
- 在线更新只写入拥有该版本数据的包的 `source.toml`。

## 3. 唯一事实来源

Package、Recipe、Source 三层必须避免重复维护同一个语义属性。

### 3.1 包身份归 package.toml

- 包的类型、逻辑名、所属产品、产品系列由 `package.toml` 作为唯一来源。
- 包的主 Recipe 继承包的逻辑身份，不再独立维护与包相同的 `name`、`product`、`series` 等字段；Recipe 只声明该目标自己的构建信息。
- 包内辅助 Recipe 只声明自身独有的目标名称和类型（例如产品包内的内置扩展 `openssl`），所属产品和系列从包继承。
- 如果某处为了兼容保留了重复字段，只能作为校验信息，值必须与 `package.toml` 一致，不能在两边分别修改。

### 3.2 源码版本数据归 source.toml

- 版本线、补丁版本、下载地址、校验和和上游更新规则只在 `source.toml` 中出现。
- Recipe 的版本线构建规则中引用的版本线，必须能在同一个包的 `source.toml` 中找到对应版本；两边不允许静默漏掉或忽略不匹配。
- 产品包的内置扩展 Recipe 跟随产品包的版本，不需要也不允许为自己的产品内置身份单独声明下载版本线。
- Source 数据是包内局部数据，不再需要全局 `catalog key`。包逻辑名与源码名不一致时（例如 `zlib-ng-compat` 使用 zlib-ng 的源码线），直接用包内的版本线表达，不要求在 `source.toml` 中重复包名或维护额外的全局段名。

### 3.3 Bundle 归公共配置层

Bundle 仍负责跨包的默认组合策略，不进入单个 Package，也不复制到包的 `source.toml`。Bundle 按逻辑身份引用产品和组件，不引用包目录路径。

## 4. 包类型与内部组合规则

不是所有包都允许无限混合 Recipe。建议明确以下组合边界：

### 4.1 产品包

- 包含一个主产品 Recipe，其逻辑身份与 `package.toml` 的 `name`、`series` 一致。
- 可以包含该产品、该版本系列的内置扩展 Recipe。这些 Recipe 的目标类型是组件，所属产品和系列继承产品包。
- 不允许包含无关产品、独立依赖库、独立第三方组件或工具 Recipe。

示例：

```text
php-8.6/
    package.toml
    source.toml
    php.star
    _profile.star
    entry.sh
    ext/
        ext-openssl.star
        ext-ffi.star
        ext-curl.star
```

产品自带的能力仍然写产品 Recipe，不必全部拆成独立 Recipe。例如 Nginx 的 `ngx_http_ssl_module`、`ngx_http_v2_module` 等仍属于 Nginx 产品构建定义。

### 4.2 组件包、依赖包、工具包

- 只包含一个主目标 Recipe。
- 目标类型和逻辑名必须与 `package.toml` 一致。
- 组件包的产品归属由 `package.toml` 声明，Recipe 只在自身需要的版本线兼容关系中声明支持的产品系列。
- 这类包不承载多个互相独立的下载来源；需要多个独立来源时拆成多个包。

### 4.3 包内资源

- `_profile.star`、`entry.sh`、`ext/` 等辅助资源归包自己所有。
- 包内所有相对路径按包根目录解析，不按 Recipe 文件的父目录解析。
- 包不再从父目录寻找其他文件的隐式共享定义，也不通过相对路径引用其他包的文件。

## 5. 版本组织与身份作用域

Package 不等于补丁版本，也不要求所有包采用相同的版本划分方式。

### 5.1 版本边界

- 产品按“产品名 + 系列”分包：例如 `php-8.5`、`php-8.6`、`nginx-1.30` 各是一个包。具体补丁版本放在该包的 `source.toml` 中，例如同一个 `php-8.5` 包管理 8.5.11、8.5.12、8.5.13。
- 依赖按软件身份分包：一个依赖逻辑名只对应一个包，多条版本线放在同一个包内，例如 `dep/openssl` 同时管理 3.0、3.5、4.0。
- 组件按“所属产品 + 组件身份”分包：自己的多条版本线和产品系列兼容关系写在同一个组件包内，例如 `components/php/redis` 管理 redis 6.3、6.4 及其支持的产品系列。
- 同名软件的不同角色是不同身份：`dep/openssl` 和 PHP 的 openssl 组件不是同一个包，也不共享逻辑身份。

### 5.2 身份键

| 对象 | 逻辑身份 |
|---|---|
| 产品包 | `(product, series)` |
| 依赖包 | `(dep, name)` |
| 工具包 | `(tool, name)` |
| 外部组件包 | `(product, component name)`，通过 Recipe 的版本线兼容关系支持若干产品系列 |
| 产品包内内置组件 Recipe | `(product, series, component name)` |

规则：

- 同一个逻辑身份在两个包或两个 Recipe 中出现时必须报错，不静默覆盖。
- 包目录改名、移动不改变逻辑身份。
- 外部组件包支持的 `(product, series, component)` 与某个产品包内的内置组件 Recipe 落在同一个身份时视为冲突，不使用隐式优先级；需要迁移时，外部组件包的支持系列必须明确排除已经由产品包内置 Recipe 负责的系列。

## 6. Bundle 与解析边界

Bundle 继续使用逻辑名称引用：

- 产品目标使用产品名和系列；
- 组件使用组件名；
- 依赖使用依赖槽名；
- 全部从已加载的 Package 索引中解析，不依赖物理目录。

对于产品包内内置组件和外部组件包可能同名的情况：

- 当前产品系列的内置组件由产品包提供，作用域是 `(product, series)`。
- 外部组件包只有在自己的兼容系列中才成为候选。
- 同一 `(product, series, component)` 只能有一个来源，Bundle 默认组件和显式组件选择都不能在存在歧义时自行选一个。
- 如果不存在任何候选或出现多个候选，直接报错并说明是哪些包提供的。

## 7. 公共配置

以下内容属于公共配置层，不是 Package，不带 `package.toml`：

```text
packages/
    defs.star           # 公共 Starlark 构造函数
    bundles/            # 产品、系列、平台的默认组合和策略
    images.toml         # 构建镜像配置
    toolchain.toml      # 工具链共享配置
```

- `defs.star` 由包内 Recipe 共用，不复制到每个包。
- 公共配置不包含任何单个包的私有实现，也不反向引用包的私有文件。
- 包内私有 profile、入口模板和扩展 Recipe 留在包内，不为了共享配置把它们移到公共目录。

## 8. 第一阶段范围：Nginx

第一阶段只把 Nginx 及其实际依赖闭包迁成 Package，用来验证包的边界和组合规则。

建议范围：

- Nginx 产品包：按当前支持的版本系列拆成产品包。
- 现有 Nginx 第三方组件：例如 `lua-nginx-module`、`ngx-brotli`，各自成为组件包。
- 实际依赖：例如 `openssl`、`pcre2`、`brotli`、`luajit`、`lua-resty-core`、`lua-resty-lrucache` 等，各自成为依赖包。
- 必要的构建工具：按工具包迁移。
- Nginx 自带的模块继续写产品 Recipe，不新增独立包。

第一批不把新增 Nginx 模块和“验证分包模型”混在一起；新增组件应作为独立需求处理，避免无法判断问题来自 Package 结构还是新引入的组件。

## 9. 后续阶段：PHP 等产品

Nginx 验证通过后，再迁移 PHP、GreatSQL 和其他产品。

PHP 的方向：

- `php-8.5`、`php-8.6` 等按产品系列各自成为产品包。
- 内置扩展 Recipe 复制到对应产品包的 `ext/` 下，按该版本实际支持的内置扩展组织，属于产品包作用域。
- 非内置扩展独立成为组件包，例如 `components/php/redis`。
- 依赖库继续按软件身份建包，多条版本线在同一包中。
- PHP 阶段重点验证“一个产品包包含多个内置扩展 Recipe”的组合规则、内置组件与外部组件包的冲突边界，以及产品多系列共享依赖包的行为。

## 10. 旧 recipes 与迁移方向

- 旧 `recipes/` 保留原样，不删除，不迁移进 `packages/` 后继续作为事实来源。
- 新加载只以带 `package.toml` 的目录为包，旧位置中未迁移的平铺文件不和新 Package 混读。
- 迁移以完整可运行的依赖闭包为单位；不能只迁产品本体而让依赖仍从旧目录读取。
- 不在运行时长期保留“新包 + 旧 recipes”双轨事实来源。若为了分阶段合入需要临时保留旧布局读取，只能按产品整体切换，禁止同一逻辑身份同时存在于新旧布局，并在全部迁移完成后删除过渡支持。
- 第一阶段 Nginx 完成后，未迁移的产品应视为尚未进入新 Package 体系，不能依赖旧目录继续参与新加载。

## 11. 本方案确定的设计原则

1. `package.toml` 是包发现和包身份的唯一入口，目录不决定包类型。
2. Package、Recipe、Source 各司其职，同一语义属性只有一个事实来源。
3. `source.toml` 统一管理源码版本和上游更新，按包局部保存，可选存在。
4. Package 是资源边界，不等于补丁版本；不同角色可以采用不同的版本拆分边界。
5. 产品包允许包含一个产品主 Recipe 和该版本的内置组件 Recipe；其他包只含一个主目标。
6. 身份按作用域解析，内置组件和外部组件包的身份冲突必须显式报错。
7. 包之间只通过逻辑名称建立关系，包内资源路径以包根目录为基准。
8. 先用 Nginx 现有依赖闭包验证，再迁移 PHP 等更复杂的产品；迁移期间不形成长期双事实来源。

## 12. 尚待确认的事项

- `package.toml` 的最终字段集合和 `schema` 版本规则。
- 主 Recipe 继承包身份后的 Starlark 声明形式（不涉及实现代码，只确定声明层字段）。
- 产品包包含多个内置 Recipe 时的清单书写方式。
- `source.toml` 的最终字段结构，尤其是多个版本线、固定版本和无源码包的表达。
- 迁移期是否允许临时读取旧布局，以及切换时点的产品可用性要求。
- Bundle 默认组件与产品包内置组件的精确匹配规则在 PHP 阶段如何落地。
