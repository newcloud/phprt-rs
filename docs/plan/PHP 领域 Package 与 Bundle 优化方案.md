# PHP 领域 Package 与 Bundle 优化方案

状态：方案，未实现。

本文只针对 PHP 领域的 Package（`packages/product/php-*`、`packages/components/php/*`）和
Bundle（`bundles/product/php/*`）。Rust 代码侧见 [PHP 领域代码优化方案](<PHP 领域代码优化方案.md>)。

与已有方案的关系：

- [Package 与 Bundle 声明模型梳理及渐进式重构](<Package 与 Bundle 声明模型梳理及渐进式重构.md>)
  讨论 Product Package 内部的声明局部化，明确不改 Bundle 和 Component Package。本文处理的是
  **跨系列的文件复制**和 **Bundle 之间的重复**，两者不冲突。
- Bundle 的 `[component_options.<组件>."<作用域>"]` 是已落地的 line-scoped Options
  （[BUNDLE-LINE-SCOPED-OPTIONS](../history/completed/BUNDLE-LINE-SCOPED-OPTIONS.md)），本文不改它的语义。

## 1. 定位约束

recipe 是用户了解"怎么编"的唯一入口，数据侧优化按以下顺序取舍：

1. 用户能找到并读懂某个组件在某个 PHP 系列下的实际 recipe；
2. 一个事实只写在一处，改一处所有系列生效；
3. 系列之间的差异显式可见，不靠对比文件发现；
4. 新增 PHP 系列的成本低。

不做"自动推导出用户没写的东西"，例如自动把所有兼容扩展加进 Bundle（见 4.4）。

## 2. 现状

数据来自 2026-12 对仓库的统计（`find`、`md5sum`、去掉版本号后 `diff`）。

### 2.1 内置扩展 recipe 按系列复制

- `packages/product/php-{7.4,8.0,8.1,8.2,8.3,8.4,8.5,8.6}/ext/` 共 414 个 `.star`，约 7300 行。
- 按扩展名统计：46 个扩展的 8 份内容完全相同；`dom`、`pdo_pgsql`、`xsl` 各有 2 种写法；
  另有若干扩展只在部分系列存在。
- 系列目录里的其他文件：`entry.sh` 8 份相同；`_profile.star` 只有 3 种；
  `php.star`、`package.toml`、`source.toml` 每个系列不同。

问题：

- 改一个通用写法（如 curl 的 configure 参数）要同步改 8 个文件，漏改只在某个系列出错。
- 用户和维护者看不出 `dom.star` 在哪些系列不同、为什么不同。
- 新增一个 PHP 系列要复制约 50 个文件。

### 2.2 Bundle 之间重复

- `bundles/product/php/` 下 `php@<系列>` 和 `php-full-ext@<系列>` 各 8 个文件。
- 去掉系列号后比较：相邻系列的 `php-full-ext` 差 71–111 行，`php@8.4` 与 `php@8.5` 几乎一致。
- `php-full-ext@X` 把 `php@X` 的 `[deps]`、`[default_components]`、`[component_options]` 整段重写。
  基础 Bundle 改了默认组件，full-ext 不会跟着变。

### 2.3 full-ext 扩展列表手工维护

`php-full-ext@8.5.toml` 注释写着"列出当前支持 PHP 8.5 的全部外部扩展"，而这个信息已经在各
`packages/components/php/*/package.toml` 的 `[compat]` 里。新接入一个扩展（如近期的 uuid、decimal）
需要手工加到每个系列的 full-ext Bundle，漏加不会报错。

### 2.4 Component Package 结构

`packages/components/php/*`（39 个）是一个扩展一个目录，`compat` 声明兼容系列，`versions` 列下载包，
结构清晰。本文不改它的格式。`source.toml` 里残留"从 recipes/catalog.toml 迁移"注释，可清理。

## 3. 目标

- 内置扩展 recipe：相同内容只存一份，系列差异显式标出。
- `php-full-ext@X` 只写相对 `php@X` 的增量。
- full-ext 漏掉兼容扩展时，`audit` 能报出来。
- 新增 PHP 系列需要新写的文件数量明显减少，并有固定步骤。
- 每个系列解析出的最终 recipe、方案和构建产物与改造前一致。

## 4. 方案

### P1：内置扩展 recipe 共享加覆盖

结构：

```text
packages/product/php/ext/          # 共享 recipe（新）
  curl.star
  dom.star
  ...
packages/product/php-8.5/
  package.toml                     # [component_recipes] 不变
  ext/
    dom.star                       # 只放和共享版本确实不同的文件
```

查找规则（需在 `src/package.rs` 的 `component_recipes` 解析处实现）：

1. 先找系列目录 `php-<系列>/ext/<名>.star`；
2. 找不到再找共享目录 `php/ext/<名>.star`；
3. 都找不到报错，报错写出两个查找路径。

待定：用目录回退实现，还是在 `package.toml` 里显式写共享路径
（如 `curl = "../php/ext/curl.star"`）。显式写法对用户更透明，但现有
`resolve_package_file_with_real` 禁止 recipe 路径逃出 Package 目录（有 `../outside.star` 测试），
需要放开到"允许指向同产品的共享目录"。**倾向显式写法**，因为用户看 `package.toml` 就知道用的是哪份文件。

系列差异的处理：

- 能用条件表达的差异（只差 configure 参数、依赖版本）写进共享 recipe，用 `ctx` 里的系列判断，
  不再保留系列副本。需要先确认 `ctx` 当前是否提供系列信息。
- 差异大的（如整段构建方式不同）保留系列副本，文件开头注释写明与共享版本的区别。

防回退：

- `audit` 新增检查：系列目录里的覆盖文件和共享版本内容相同时报警告。
- `show` 或 `plan` 输出组件使用的 recipe 文件路径，用户能直接打开。

迁移步骤：

1. 先处理 46 个完全相同的扩展，移到共享目录，删除系列副本。
2. 再逐个处理 `dom`、`pdo_pgsql`、`xsl`。
3. `entry.sh`（8 份相同）、`_profile.star`（3 种）按同样规则处理。
4. `php.star`、`package.toml`、`source.toml` 本身就是系列事实，不动。

### P2：Bundle 继承

```toml
# bundles/product/php/php-full-ext@8.5.toml
extends = "php@8.5"

[components]
swoole = "6.2"
...
```

合并规则，实施前定死并写进文档：

- 表按键合并，子 Bundle 的键覆盖父 Bundle；
- 数组整体替换，不追加；
- 只允许继承一层，且父子 `[product]` 的 product 和 series 必须一致；
- 删除父 Bundle 的某一项需要显式写法（待定），不靠省略。

可解释性：`show` 提供查看合并后完整 Bundle 的方式，并标出每项来自哪个文件。

### P3：full-ext 列表加 audit 检查

不自动推导扩展列表：自动推导会让 full-ext 的内容随着新扩展入库悄悄变化，违背"同样的输入同样的结果"。

改为在 `audit` 里检查：对每个 `php-full-ext@X`，列出 `[compat]` 兼容系列 X、但 Bundle 里没有的外部扩展。
确实不收录的扩展，在 Bundle 里显式写排除项并注明原因（写法待定）。

### P4：新增 PHP 系列的固定步骤

P1、P2 完成后，新增系列只需要：

- `packages/product/php-<新系列>/`：`package.toml`、`source.toml`、`php.star`，以及确有差异的 recipe；
- `bundles/product/php/php@<新系列>.toml` 和继承它的 `php-full-ext@<新系列>.toml`；
- 各 Component Package 的 `[compat]` 按实测补系列。

把这些步骤写进 [版本升级开发流程](版本升级开发流程.md)。暂不做生成脚本，步骤稳定后再评估。

### P5：清理迁移遗留

- 删除 `source.toml` 中"从 recipes/catalog.toml 迁移"一类注释；旧 `recipes/` 已拆成
  `packages/` 与 `bundles/`，注释只剩历史意义。
- 顺带清理代码与测试注释中仍提到 `recipes/catalog.toml` 的地方（如 `src/main.rs` 测试注释）。

## 5. 阶段与顺序

| 顺序 | 项 | 需改代码 | 用户可见变化 |
| --- | --- | --- | --- |
| 1 | P1 共享 recipe（46 个相同文件） | 是，`package.rs` 查找规则 | `show` 显示 recipe 路径 |
| 2 | P1 差异文件与 `entry.sh`、`_profile.star` | 可能，取决于 `ctx` 是否有系列 | 无 |
| 3 | P3 audit 检查 | 是，`audit.rs` | audit 新增警告 |
| 4 | P2 Bundle 继承 | 是，`bundle.rs` | Bundle 写法新增 `extends` |
| 5 | P4 流程文档 | 否 | 无 |
| 6 | P5 清理 | 视核实结果 | 无 |

P2 改的是 Bundle 格式，用户自己写的 Bundle 也会受影响，放在 P1、P3 之后，单独确认。

## 6. 验收

- 改造前，对 8 个系列的 `php@X`、`php-full-ext@X` 各记录一次 `plan` 输出和解析后的 recipe 内容，作为基线。
- 每一步完成后与基线对比，内容一致；构建产物抽查 `php@8.5` 和 `php-full-ext@8.5` 各一次真实安装。
- `cargo test --workspace` 通过；`tests/ci/php-ext-matrix.sh` 结果不变。
- P1 完成后：`packages/product/php-*/ext/` 下的文件数从 414 降到只剩确有差异的文件。
- P3 完成后：故意从某个 full-ext Bundle 删掉一个兼容扩展，`audit` 能报出。

## 7. 不做

- 不改 Component Package 格式。
- 不改 line-scoped Options 的语义。
- 不自动推导 full-ext 扩展列表。
- 不处理 nginx、GreatSQL、FrankenPHP 的 Package 和 Bundle。
- 不拆分 packages 为独立分发的集合（base / php），等 PHP 领域完成后另立方案。

## 8. 文档同步

- P1：`docs/design/PRODUCT.md`（目录结构，其中第 1 节的示例已与现状不符，一并更新）、
  `docs/design/CONTRACT.md`、`docs/manual/PHP.md`。
- P2：`docs/design/` 中 Bundle 相关文档、`docs/manual/RECIPES.md`。
- P3：`docs/manual/USER.md` 的 audit 章节。
- 完成后本文移入 `docs/history/completed/`。
