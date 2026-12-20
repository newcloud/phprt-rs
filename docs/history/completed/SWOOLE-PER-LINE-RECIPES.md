# Swoole 按版本线分 Recipe（单组件包）

状态：已完成（2026-12-20）。仅作历史；现行行为见
[manual/RECIPES.md](../../manual/RECIPES.md)、[design/CONTRACT.md](../../design/CONTRACT.md)
§4.2 / §5、[design/ADD-RECIPE.md](../../design/ADD-RECIPE.md) §7.2、
[design/PHP-8.6-EXTENSIONS.md](../../design/PHP-8.6-EXTENSIONS.md) §3.8。代码与本文
冲突时以代码实际行为为准。

## 1. 目标

Swoole 只有 4.8 / 5.1 / 6.0 / 6.2 / 6.3 五条版本线，逻辑上仍是同一个组件 `swoole`。
保留单个 Package 和单个 `source.toml`，只把按版本线分支的 Recipe 拆成每个版本线
一份独立 Star 文件，由 `package.toml` 的 `[compat.<线>]` 指定：

| 版本线 | Recipe 文件 | PHP 系列 | platform | openssl 依赖线 |
| --- | --- | --- | --- | --- |
| `4.8` | `swoole-4.8.star` | 7.4、8.0、8.1、8.2 | `cfg(not(windows))` | 1.1.1 |
| `5.1` | `swoole-5.1.star` | 8.0、8.1、8.2、8.3 | `cfg(not(windows))` | 1.1.1、3.0、3.5 |
| `6.0` | `swoole-6.0.star` | 8.1、8.2、8.3、8.4 | `cfg(not(windows))` | 1.1.1、3.0、3.5 |
| `6.2` | `swoole-6.2.star` | 8.4、8.5 | `cfg(not(windows))` | 1.1.1、3.0、3.5、4.0 |
| `6.3` | `swoole-6.3.star` | 8.2、8.3、8.4、8.5 | 无 | 1.1.1、3.0、3.5、4.0 |

保持不变的部分：

- Package 身份仍是 `name = "swoole"` / `id = "swoole"`；
- `--component swoole`、`swoole=version:<线>`、state key、下载缓存目录仍是 `swoole`；
- PHP 模块名仍是 `swoole`，ini 仍是 `27-swoole.ini`；
- static fold 默认仍落到 `ext/swoole`（包名就是 `swoole`，使用 profile 的
  `bundled_path = "ext/{name}"` 即可）；
- Bundle 无感：`bundles/` 下任何文件都不修改，`bundles/product/php/php@<系列>.toml`
  顶层仍是 `swoole = "<默认线>"`，默认线选择、`--disable-default-component` 和
  `component_presets` 的用法都不变；
- `php@8.6` 不写 swoole，不增加 8.6 兼容。

不再新增 `swoole-4.8` / `5.1` / `6.0` / `6.2` / `6.3` 独立组件包，也不引入
`--component swoole-*` 别名。

## 2. 设计原因

- **一个逻辑组件只应有一个 Package 身份。** 5 条线都是 `swoole` 的版本，而不是 5 个
  不同组件。拆成独立包会把 `--component`、state key、bundle key、下载缓存和产物模块
  名都跟着拆开；用户只想选“swoole 的哪条线”，不应感知包里放了几份 Recipe。
- **版本差异属于 Recipe，版本线索引属于 `package.toml`。** `package.toml` 的
  `[compat.<线>]` 已经声明了这条线支持哪些 PHP 系列、平台和依赖线；把这条线的
  Recipe 路径放在同一处，兼容矩阵和构建实现一一对应，扫描 Package 时就能校验每
  条线都有 Recipe，不需要等执行 Star 才知道。
- **每份 Star 只描述一条线，去掉运行时分叉。** 原先把 `needs`、`prepare`、
  `configure`、`runtime_ignore`、`ignored` 都写在 `target(ctx)` 的
  `self["line"]` 分支里；拆成每线一份 Star 后，每条线的构建差异是独立、可审计的
  文件，新增或删除版本线只改 `source.toml`、`package.toml` 和对应的 Star，不会
  碰到其它线。
- **`source.toml` 和 Bundle 不需要变化。** 五条线的补丁、下载地址和 PECL
  `[upstream]` 规则本来就在同一个 `source.toml`；Bundle 只关心 `swoole` 的默认线，
  顶层 `swoole = "<线>"` 写法完全无感。
- **不采用拆包方案。** 拆成 5 个包会改变对外组件名、Bundle key、state 和缓存路径，
  还要用 `source_path` 覆盖、同模块/同 ini 互斥等框架机制去模拟“一个组件”的行为；
  这些框架机制即使保留为通用能力，也不应成为 Swoole 拆分版本线的理由。
- **顶层 `recipe` 继续作为默认值。** 现有单 Star 组件包一行都不用改；组件包只在
  需要按版本线使用不同 Star 时逐线覆盖，保持最小扩展面。

## 3. `package.toml`：按兼容线指定 Recipe

外部组件包在 `[compat.<线>]` 里增加可选字段 `recipe`，值为包目录内的 Star 文件相对
路径：

```toml
schema = 1

kind = "component"
name = "swoole"
id = "swoole"
product = "php"

[compat."4.8"]
recipe = "swoole-4.8.star"
series = ["7.4", "8.0", "8.1", "8.2"]
platform = 'cfg(not(windows))'

[compat."4.8".deps]
openssl = ["1.1.1"]

[compat."6.2"]
recipe = "swoole-6.2.star"
series = ["8.4", "8.5"]
platform = 'cfg(not(windows))'

[compat."6.2".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]

# 5.1 / 6.0 / 6.3 同样在各自 [compat.<线>] 写 recipe。
```

规则：

- 顶层 `recipe` 仍是默认入口；`[compat.<线>].recipe` 存在时覆盖该版本线的入口。
- 产品、dep、tool 和没有逐线 recipe 的组件包保持现状，顶层 `recipe` 仍必填。
- component 包可以省略顶层 `recipe`，但此时每条 `[compat.<线>]` 都必须写 `recipe`；
  任何一条 compat 线解析不到 Recipe 时在 `package.toml` 解析阶段报错，指出文件和
  缺少 recipe 的版本线。
- 逐线 `recipe` 与顶层 `recipe` 走同一套路径校验：必须是包目录内的相对路径，文件
  必须存在。
- 顶层 `recipe` 与逐线 `recipe` 同时存在时，逐线优先；未写的线回落到顶层。
- 同一组件的不同版本线可以指向不同 Star 文件，也可以共用同一个文件。

对应的数据模型和加载改动：

- `Package` 保存顶层 Entry（可空）和 `compat.<线>.recipe` 路径；新增按版本线取
  Recipe 的方法，供组件加载使用。
- 组件目标加载（`load_package_component_target` 等）先确定选中的版本线，再取该线
  Recipe；`recipe` 字段、错误路径、`validate` 和声明缓存都使用实际选中的那份文件。
- `load_package_metas` 为组件元数据记录默认/首条线的路径；版本线兼容、platform 和
  deps 仍从 `package.toml` 的 `[compat]` 读取，不在 Star 里重复声明。
- 声明缓存 key 已包含包 id、目标名和版本线，同包不同线的求值不会互相覆盖。
- 旧的单 Recipe 包不需要改 `package.toml`，行为不变。

## 4. Swoole 包结构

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

- `source.toml` 保留全部五条版本线、补丁和同一个 PECL `[upstream]` 规则。
- 删除按 `self["line"]` 分支的 `swoole.star`。
- 五份 Star 各自只实现一条版本线，不再读取 `self["line"]` 做分支；各线原来的
  `needs`、`prepare`、`configure`、`runtime_ignore`、`ignored`、`features` 原样
  保留：
  - 4.8：`needs = ["libcurl", "openssl"]`；`configure = ["--enable-openssl"]`；
    `prepare` 保留 bundled nghttp2 放进 `PHP_HTTP2=yes` 的补丁；`runtime_ignore`
    保留 libbrotli 两项；`ignored` 含 4.8 选项集合。
  - 5.1：`needs = ["libcurl", "openssl", "nghttp2"]`；
    `configure = ["--enable-openssl", "--with-nghttp2-dir={dep:nghttp2}"]`；无
    prepare；`runtime_ignore` 保留 libbrotli 两项。
  - 6.0 / 6.2 / 6.3：`needs = ["libcurl", "openssl", "nghttp2"]`；
    `configure = ["--enable-swoole", "--with-openssl-dir={dep:openssl}",
    "--with-nghttp2-dir={dep:nghttp2}"]`；`prepare` 保留关闭 brotli auto 分支的
    sed；6.0 的 `ignored` 多 `--enable-openssl`，6.2 多 `--enable-swoole-stdext`，
    6.3 两者都没有。
- 每份仍只声明 `modules = ["swoole"]`、`modes = ["static", "shared"]`、
  `ini = "27-swoole.ini"`；因为包名仍是 `swoole`，shared 产物和 static fold 默认
  路径继续由产品 profile 的 `lib/php/extensions/*/{name}.so` 与 `ext/{name}` 提供，
  不需要在 Recipe 里重复写 `ini_lines` / `artifacts` / `source_path`。

## 5. 保留的通用框架能力

以下改动与拆包无关，作为通用框架能力保留，不随单包方案撤回：

- external fold 组件的 `source_path` 可以覆盖复制到产品源码树的位置；未声明时继续
  使用产品 profile 的 `bundled_path`。
- `plan::resolve` 校验同一方案里两个选中组件不能声明相同 `modules` 项或相同 `ini`
  文件名；错误信息指出冲突组件和共同模块 / ini。

Swoole 单包方案本身不会触发这两个分支；它们由单独的单元测试覆盖。

## 6. 测试与验收

- `src/package.rs` 单测：
  - component 省略顶层 `recipe`、每条 `[compat.<线>]` 指定不同 Star 可以加载；
  - 缺少任一条线的 `recipe`（且无顶层默认）时报错；
  - 逐线 `recipe` 路径越出包目录或文件不存在时报错；
  - 顶层 `recipe` 作为默认、逐线覆盖生效；非 component 包缺顶层 `recipe` 仍报错。
- `src/recipe.rs` / `tests/*_package.rs`：按 PHP 系列选择默认线时加载对应 Star，
  验证 4.8 / 5.1 / 6.0 / 6.2 / 6.3 的 configure、needs、平台和依赖线；8.5 的
  `swoole = 6.2` 和显式 6.3 都解析到正确 Recipe；8.6 拒绝 `swoole`。
- `tests/static_plan.rs`：`swoole` 仍为外部组件名，shared 的 `swoole.so` /
  `27-swoole.ini` 与 static fold 的 `ext/swoole` 不变；保留 `source_path` 覆盖和
  同模块/同 ini 互斥的通用回归。
- `audit`：在 7.4～8.5 的全部兼容版本线上加载各自 Recipe，`audited=true` 且
  `missing=[]`、`stale=[]`。
- 多版本矩阵：7.4～8.5 每个系列选一个版本线，shared 与 `STATIC=1` 两种模式都跑；
  8.5 额外验证另一条线 `6.3`；8.6 不跑 swoole。
- Bundle 回归：`git diff -- bundles/` 为空，现有 bundle 默认线测试直接通过。
- 脚本和记录见 `tests/ci/history/20261220-1900-swoole-per-line/`。

验收命令：

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/check-bundles.py
python3 scripts/check-docs.py check

# plan-only 覆盖 7.4～8.5 全部兼容线
tests/ci/php-ext-matrix.sh --plan-only \
  --matrix '7.4:swoole;8.0:swoole;8.1:swoole;8.2:swoole;8.3:swoole;8.4:swoole;8.5:swoole'

# shared / static 真实构建，及 8.5 的 swoole 6.2 / 6.3
```

## 7. 落地后同步文档

整篇落地后按 `docs/README.md` 规则移到 `history/completed/` 并更新索引，同时同步：

- `docs/design/CONTRACT.md`：`package.toml` 的 `[compat.<线>].recipe` 字段、顶层
  `recipe` 可选条件和加载时按线选择 Recipe 的规则，并附一段以 `swoole` 为完整
  示例的 `package.toml` 与目录结构，说明多条 `[compat.<线>].recipe` 各自指向
  对应的 Star 文件；
- `docs/design/ADD-RECIPE.md`、`docs/agents/EXAMPLES.md`：新增组件版本线时写
  `source.toml`、`[compat.<线>]` 和对应 Star，示例直接指向 `swoole` 的单包多
  Star 布局；
- `docs/manual/RECIPES.md`、`docs/manual/USER.md`、`docs/agents/VALIDATION.md`：
  `swoole` 仍是单个组件包，`--component swoole` 用法不变，按线分 Star 的示例；
- `docs/design/PHP-8.6-EXTENSIONS.md`：记录单包按线分 Recipe 的做法，不写拆包；
- `docs/plan/SWOOLE.md`：顶部说明各版本线 Star 的位置，保留旧构建开关盘点；
- `docs/README.md`：更新本方案标题与索引。
