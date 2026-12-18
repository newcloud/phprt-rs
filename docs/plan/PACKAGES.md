# recipes 按包拆分（packages 目录）

状态：方案，未实现。方案尚未定稿，本文只记录目标和设计方向，不记录实现步骤和代码改动方案；落地前以后续确认的契约为准。

## 1. 目标

当前的 `recipes/` 把所有产品、组件、依赖和版本数据放在按类型划分的目录里，recipe、catalog、upstream 和共享资源分散在多个位置。目标是把这些内容拆成互相独立的包：

- 每个包是一个独立目录，目录内自包含自己的 recipe、版本数据和可选的上游查询规则。
- phprt 遍历 `packages/` 查找包，不再依赖目录名和目录层级判断包的类型。
- 产品、扩展、依赖之间的关系通过逻辑名解析，不通过跨包的文件路径引用。
- 先迁移 PHP 8.5 和 PHP 8.6：只配置这两个版本对应的包，其他 PHP 版本暂不拆；后续再按同样方式迁移其他产品、组件和依赖。
- 旧 `recipes/` 保留在原处，不再使用，也不删除。

## 2. 边界

本阶段只确定拆包的目标和结构方向，不确定以下内容：

- Rust 侧加载器、命令行参数和错误信息的具体实现。
- 现有求解、构建、安装、opt store 和 state 的行为变更。
- 未迁移产品、旧版本的兼容策略细节。
- 包的最终字段集合和校验细则。

不修改现有构建逻辑来适配拆包方案；如果设计需要改变现有契约，先在设计评审中确认。

## 3. 包与入口

### 3.1 包识别

- `packages/` 根目录递归查找名为 `package.toml` 的文件。
- 只要一个目录下有 `package.toml`，这个目录就是一个包；没有它的目录只是组织层级。
- 目录名、目录层级和文件名不表达包类型。产品、组件、依赖、工具等分类全部从 `package.toml` 声明。
- 包内不允许再嵌套另一个带 `package.toml` 的包。
- 每个包目录固定包含 `package.toml`；`catalog.toml`、`upstream.toml` 是可选文件，放在包根目录。

### 3.2 包的基础信息

`package.toml` 是包的入口配置，声明包身份和入口 recipe 清单。方向上是：

- `kind`：包的逻辑类型，例如产品、组件、依赖、工具。
- `name`：包的逻辑名，与 recipe 中的目标名一致。
- `product` / `series`：需要时声明所属产品和版本系列。
- `recipes`：包内要加载的 recipe 文件列表，按包根目录相对路径书写。
- 当包的源码版本段名与包名不一致时，用 `package.toml` 声明 catalog 身份，不放进 catalog 文件或 recipe 里重复声明。

包的文件名和路径只用于定位和诊断；包身份只来自 `package.toml`。

### 3.3 包内资源

- `_profile.star`、`entry.sh`、`ext/` 等资源都归包自己所有，相对路径按包根目录解析。
- 包内不再依赖从父目录推导出来的共享文件；共享 profile 需要复制到对应包内，保证包可以单独移动和阅读。
- 包之间不通过相对路径引用文件或 Starlark 定义。

### 3.4 共享配置

以下内容属于跨包共享配置，不是包，也不带 `package.toml`：

- `packages/defs.star`
- `packages/bundles/`
- `packages/images.toml`
- `packages/toolchain.toml`

它们由 phprt 按固定入口读取，包内 recipe 继续使用 `defs.star` 提供的公共构造函数，不复制到每个包。bundle 继续按产品和组件逻辑名引用包，不引用文件路径。

## 4. Catalog 与 upstream

### 4.1 catalog 按包归属

- 每个包的版本和下载地址写在包根目录的 `catalog.toml` 中。
- `catalog.toml` 不再写 `[产品名]`、`[组件名]` 这类重复的包段；包的身份由 `package.toml` 确定，catalog 只声明该包负责的版本线和补丁数组。
- 多个包可以拥有相同的逻辑 catalog 名称但负责不同版本线，例如 PHP 8.5 包和 PHP 8.6 包分别提供 `php` 的 `8.5`、`8.6` 线。
- 合并时按“catalog 身份 + 版本线”识别唯一性：相同身份的不同版本线允许合并；同一身份、同一版本线出现在两个包中要报错。
- 产品包只声明自己 `package.toml` 中系列对应的版本线；组件包和依赖包可以在一个文件中声明多条版本线。
- catalog 的注释随条目一起迁移，不丢失。

### 4.2 upstream 随包

- `upstream.toml` 放在对应包根目录，只描述该包 catalog 的上游查询规则。
- 更新某条版本线时使用拥有这条线的包目录下的 `upstream.toml`，并写回该包的 `catalog.toml`。
- 不同 PHP 版本包可以各自携带同一上游规则，分别更新自己负责的版本线，不需要建立全局 upstream 文件。

## 5. 包的关系与作用域

- 产品包按“产品名 + 系列”区分，每个系列一个包。
- 依赖包和外部组件包按逻辑名区分；组件包声明所属产品。
- 产品版本包可以包含该版本的产品 recipe 和该版本内置扩展的 recipe，例如 `php-8.6/ext/ext-openssl.star`；这些内置扩展跟随产品版本包的作用域，不和其他 PHP 版本的扩展包冲突。
- 不在产品源码内置的外部扩展作为独立组件包管理，例如 `components/php/redis/redis.star` 放在自己的包目录中。
- 同名目标必须在作用域内唯一；出现重复定义时直接报错，不静默覆盖。
- 产品对组件的引用、依赖对组件的引用、bundle 的默认集合都按逻辑名解析；文件名前缀（例如 `ext-`）只用于可读性，不决定目标名称。

## 6. PHP 8.5 / 8.6 的第一批方向

- `products/php/php-8.5/` 和 `products/php/php-8.6/` 作为两个独立的产品包，分别带自己的 `package.toml`、产品 recipe、`catalog.toml`、`upstream.toml`、profile、入口模板和内置扩展 recipe。
- 该版本支持的内置扩展复制到对应版本的 `ext/` 目录，文件命名为 `ext-<扩展名>.star`，并登记到产品包的入口清单。
- PHP 非内置扩展按独立组件包拆分，例如 `components/php/redis/` 下放自己的 `package.toml`、recipe、`catalog.toml` 和可选的 `upstream.toml`。
- 依赖库同样按独立包拆分，例如 `dep/libcurl/` 下放自己的 `package.toml`、`libcurl.star`、`catalog.toml` 和 `upstream.toml`。
- 其他 PHP 版本和其他产品本轮不拆。

## 7. 迁移方向

- 新加载方式只读取带 `package.toml` 的包；`packages/` 中没有包入口的旧平铺文件不参与加载，旧 `recipes/` 不参与加载。
- 迁移期间旧 `recipes/` 和 `packages/` 中的未拆文件可以继续保留，但不能作为新加载器的第二事实来源。
- PHP 8.5 / 8.6 能正常解析前，需要把它们依赖闭包中的外部组件、依赖库和构建工具迁移成包；不能一边保留旧目录读取，一边只迁移 PHP 本体。
- 方案落地后，同步更新 `docs/manual/RECIPES.md`、`docs/design/RECIPES.md`、`docs/design/CONTRACT.md`、`docs/design/CATALOG-MODEL.md`、`docs/design/CATALOG-UPDATE.md` 和 `docs/design/DESIGN.md` 等现行文档，并把本文移到 `docs/history/completed/`。
