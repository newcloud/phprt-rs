# libjpeg-turbo 替换 jpeg 槽（PHP 7.4–8.6）

状态：方案，未实现。实现后按第 8 节同步现行文档；代码与本文冲突时以代码实际行为为准。

## 1. 目标与范围

把 PHP 7.4–8.6 bundle 的默认 JPEG 依赖，从「包名和槽名都叫 `jpeg`」改成 provider 写法：

```toml
[deps]
jpeg = "libjpeg-turbo@3.1"
```

- 逻辑依赖槽仍是 `jpeg`，`gd` 的 `needs = ["jpeg"]`、`PRODUCT_DEP_LINES`、`dep:jpeg`
  写法和 feature 都不变。
- 具体包和 catalog 源码段都改成上游项目名 `libjpeg-turbo`。
- 不新增 IJG libjpeg 源码线；当前 catalog 的 `jpeg` 源本来就是 libjpeg-turbo，
  本方案只是把包身份写清楚。
- 不新增 3.2 线，不升补丁；版本仍由 catalog 的 `3.1` 线决定（当前 3.1.4.1）。
- 不改构建参数、优化开关和默认 feature；`simd` 仍是显式 feature。

| PHP 系列 | 现在 | 本次 |
| --- | --- | --- |
| 7.4 | `[deps]` 没有 jpeg | 增 `jpeg = "libjpeg-turbo@3.1"` |
| 8.0 / 8.1 / 8.2 / 8.3 / 8.4 / 8.5 / 8.6 | `jpeg = "3.1"` | `jpeg = "libjpeg-turbo@3.1"` |

## 2. 现状

- `recipes/catalog.toml` 的 `[jpeg]` 段只有 `"3.1"` 一条线，URL 和 sha256 指向
  libjpeg-turbo 3.1.4.1；段名、包名、依赖槽名三者混用。
- `recipes/dep/jpeg.star` 实际执行的是 libjpeg-turbo 的 CMake 构建：
  `ENABLE_SHARED=ON`、`ENABLE_STATIC=OFF`、`WITH_TURBOJPEG=OFF`，产物
  `lib/libjpeg.so`；唯一的 feature 是 `simd`（需要 `nasm`）。
- `recipes/bundles/php/7.4.toml` 没有 jpeg 默认线；8.0–8.6 都写 `jpeg = "3.1"`。
- `recipes/components/php/gd.star` 的 `IMAGE_LINES` 对 7.4–8.6 都允许 jpeg `3.1`，
  所以改包身份不需要动消费者 recipe。
- `recipes/upstream/jpeg.star` 已按 libjpeg-turbo 的 GitHub release 查询版本；
  catalog 自检要求每个源码段有同名 upstream 脚本。

## 3. 设计决定

### 3.1 三个身份

按 [PROVIDER.md](../design/PROVIDER.md) 的模型拆开：

| 身份 | 本次取值 | 用途 |
| --- | --- | --- |
| 源码段 | `libjpeg-turbo` | catalog 段、补丁数组、下载缓存 |
| 具体包 | `libjpeg-turbo` | recipe 文件、构建目录、安装前缀、构建签名 |
| 依赖槽 | `jpeg` | `needs`、`dep:jpeg`、state `deps` 的 key、`--dep` 左边 |

包名和源码段相同，所以 recipe 不写 `CATALOG`；包名和槽名不同，所以必须用
`PROVIDES` 声明它能填 `jpeg` 槽。

### 3.2 catalog 与 upstream

- 把 `[jpeg]` 段改名为 `[libjpeg-turbo]`，补丁数组原样保留。
- 段上加注释，说明默认 v6b ABI 的选择（见 3.4）。
- `recipes/upstream/jpeg.star` 改名为 `recipes/upstream/libjpeg-turbo.star`，更新
  文件头注释；查询规则和 URL 模板不变。
- `phprt catalog update libjpeg-turbo` 更新这个源码段；`catalog update jpeg`
  应报 catalog 里没有这个组件。

### 3.3 dep recipe

`recipes/dep/jpeg.star` 改名为 `recipes/dep/libjpeg-turbo.star`：

```python
PROVIDES = {
    "3.1": {"jpeg": ["3.1"]},
}


def target(ctx):
    self = ctx["self"]
    return dep(
        name = "libjpeg-turbo",
        ...
        artifacts = ["lib/libjpeg.so"],
    )
```

- `name` 是包名 `libjpeg-turbo`，不是槽名。
- `PROVIDES` 的 key 是 catalog 的包线 `3.1`，内层是槽 `jpeg` 和它能声明的逻辑线
  `3.1`；消费者继续按逻辑线 `3.1` 约束。
- 不写 `CATALOG`，因为源码段和包名相同。
- `configure` / `make` / `artifacts` / `simd` 都不改。

### 3.4 ABI：保持 libjpeg v6b 兼容

libjpeg-turbo 默认 100% 兼容 libjpeg v6b 的 ABI，产物 SONAME 是 `libjpeg.so.62`。
本方案明确**不打开**：

- `-DWITH_JPEG7=ON`
- `-DWITH_JPEG8=ON`

原因：打开任一项后 SONAME 会变成 `libjpeg.so.7` / `libjpeg.so.8`，不再向后兼容
v6b；旧程序或按 v6b 头文件编译的依赖在链接这个库时可能出现结构体大小不匹配，
进而段错误或运行时异常。当前消费者（PHP gd）只需要 v6b 接口，没有使用 v7/v8 的
算术编码、内存源/目标管理器等特性。

因此：

- 不把 JPEG7 / JPEG8 暴露成 feature；将来真有消费者需要时，另开方案，优先做独立的
  包，不翻转默认包。
- 继续保留上游默认的 `ENABLE_SHARED=ON` / `ENABLE_STATIC=OFF` /
  `WITH_TURBOJPEG=OFF`。
- `simd` 默认为关，仍由 `dep:jpeg[simd]` 显式打开；它只影响优化，不改变 ABI。

### 3.5 选择写法

bundle 和命令行都用「槽 = 包@线」：

```toml
[deps]
jpeg = "libjpeg-turbo@3.1"
```

```bash
phprt install php@8.6 --component 'gd=feature:[jpeg]'
phprt install php@8.6 --component 'gd=feature:[jpeg]' --dep jpeg=libjpeg-turbo@3.1
phprt install php@8.6 --component 'gd=feature:[jpeg]' --dep jpeg=3.1
```

- `--dep jpeg=3.1` 仍然有效：没有同名包 `jpeg` 时，`jpeg` 槽只有
  `libjpeg-turbo` 一个候选，省略包名就选它。
- `--dep jpeg=libjpeg-turbo@3.1` 是显式写法，效果相同。
- `--dep libjpeg-turbo=3.1` 报错：provider 包不能直接当依赖槽选择，必须写
  `--dep jpeg=libjpeg-turbo@<线>`。
- `--dep jpeg=libjpeg-turbo@3.2` 报错：包线不在 catalog，提示可用 `3.1`。
- `gd=dep:jpeg[simd]` 不变，作用在选中后的 libjpeg-turbo 包上。

### 3.6 state 迁移

旧 state（v4）里 `deps.jpeg.package` 和 `bindings.jpeg.package` 可能是 `jpeg`。
包改名后它不再是 recipe，`update` / `install` 在解析 pin 时会直接报「jpeg 不是
recipe」。因此 `ProjectState::load` 在 v3 迁移之后增加一次性的包名迁移：

```text
deps.jpeg.package == "jpeg"     -> "libjpeg-turbo"
bindings.jpeg.package == "jpeg" -> "libjpeg-turbo"
```

只改 `package`，`line` / `version` / `features` 不动。旧包和新包一直是同一份
libjpeg-turbo 源码，迁移不改变实际产物。

安装树标记里的 `scheme` digest 仍会变化：provider 包名进入方案指纹。已装项目升级
recipes 后第一次 `install` 会提示方案不同，需要按提示加 `--force` 重装一次，旧树
按现有规则改名备份。这是切换 provider 已有的行为，不新增特殊处理。

## 4. 改动清单

| 文件 | 改动 |
| --- | --- |
| `recipes/catalog.toml` | `[jpeg]` 改名 `[libjpeg-turbo]`，保留 `3.1` 补丁数组，加 ABI 注释 |
| `recipes/upstream/jpeg.star` | 改名为 `libjpeg-turbo.star`，更新注释 |
| `recipes/dep/jpeg.star` | 改名为 `libjpeg-turbo.star`，`name` 改包名，加 `PROVIDES` 和 ABI 注释 |
| `recipes/bundles/php/7.4.toml` | `[deps]` 新增 `jpeg = "libjpeg-turbo@3.1"` |
| `recipes/bundles/php/8.0.toml` … `8.6.toml` | `jpeg = "3.1"` 改成 `jpeg = "libjpeg-turbo@3.1"` |
| `src/state.rs` | 加载时迁移 `deps` / `bindings` 里的 `jpeg` 包名；加单元测试 |
| `src/recipe.rs` | 依赖 catalog 段名的测试改用 `libjpeg-turbo`；断言绑定包名 |
| `docs/manual/USER.md` | `--dep` provider 例子补 jpeg；state 迁移说明 |
| `docs/manual/RECIPES.md` | 如有默认依赖表或示例，同步 jpeg 槽写法 |
| `docs/manual/PHP.md` | 说明 `dep:jpeg` 实际包是 libjpeg-turbo，ABI 默认 v6b |
| `docs/design/PROVIDER.md` | 三种身份、选择语法、state 迁移、验收都补 jpeg 例子 |
| `docs/design/CONTRACT.md` | provider 示例补一个 `PROVIDES` 无 `CATALOG` 的包 |
| `docs/design/ADD-RECIPE.md` | PHP 8.5 / 8.6 当前默认快照改成新写法 |
| `docs/design/CATALOG-UPDATE.md` | 当前组件名从 jpeg 改为 libjpeg-turbo |
| `README.md` | 依赖线示例补 `--dep jpeg=libjpeg-turbo@3.1`，说明默认值 |

消费者 `recipes/components/php/gd.star`、`gd` 的 preset、`IMAGE_LINES`、
`PRODUCT_DEP_LINES` 都不改。

## 5. 验证

解析层（不需要编译）：

```bash
for s in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  cargo run -- plan php@$s | grep dep:jpeg
done
# 每行都应是 3.1.4.1 package libjpeg-turbo

cargo run -- plan php@8.5 --component gd        # 依赖 jpeg 槽，包是 libjpeg-turbo
cargo run -- plan php@8.6 --component 'gd=feature:[jpeg]' --dep jpeg=3.1
cargo run -- plan php@8.6 --component 'gd=feature:[jpeg]' --dep jpeg=libjpeg-turbo@3.1
cargo run -- plan php@8.6 --component 'gd=feature:[jpeg]' --dep libjpeg-turbo=3.1   # 必须报错
cargo run -- audit php@8.5
```

构建层：

- `install php@8.5 --component gd`，确认 `gd_info()` 的 JPEG Support 为 yes，
  `ldd` 中 `libjpeg.so.62` 来自安装树 `lib/phprt/`。
- `readelf -d .phprt/php-8.5.*/deps/libjpeg-turbo-*/lib/libjpeg.so | grep SONAME`
  必须是 `libjpeg.so.62`，不能出现 `.so.7` / `.so.8`。
- 至少再编一次 7.4（最老系列）和 8.6（最新系列）的 gd，确认头文件和 ABI 都正常。
- `phprt catalog update --dry-run libjpeg-turbo` 能查询；`catalog update jpeg`
  报 catalog 里没有这个组件。

state 与文档：

- 旧 v4 state 夹具（`deps.jpeg.package = "jpeg"`、`bindings.jpeg.package = "jpeg"`）
  加载后变成 `libjpeg-turbo`，`line` 仍是 `3.1`。
- `python3 scripts/check-docs.py check`。
- `cargo fmt --all`、`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo build --workspace --release`。

按 [tests/ci/README.md](../../tests/ci/README.md) 把这次验证落盘到
`tests/ci/history/<时间戳>-libjpeg-turbo/`，包含 `test.sh` 和 `note.md`。

## 6. 风险与处理

| 风险 | 处理 |
| --- | --- |
| 打开 JPEG7/JPEG8 破坏 v6b ABI | 不打开，不加 feature；验收检查 SONAME |
| 旧 state 仍记 `package: jpeg` | `ProjectState::load` 一次性改名；加单元测试 |
| 旧安装树方案指纹变化 | 按现有 provider 切换规则提示 `--force` 重装并备份 |
| catalog 更新找不到脚本 | upstream 脚本与 catalog 段一起改名，靠 `phprt-upstream` 自检 |
| 误把 `libjpeg-turbo` 写在 bundle key 或顶层 | 由 `reject_provider_slot` / bundle 校验报错；文档写清楚 |
| 7.4 增加默认线后多构建一个 dep | 与 8.0–8.6 的 `[deps]` 行为一致；如果不需要默认构建，改为只在选中 gd 时解析 |

## 7. 不做的内容

- 不新增 IJG libjpeg 源码线，也不保留同名兼容包。
- 不升级到 3.2 线；版本升级仍按 catalog 正常流程单独做。
- 不改 `simd` 默认值，不引入 `WITH_12BIT` / `WITH_16BIT`。
- 不改 gd 的 feature 名或 `dep:jpeg` 写法。

## 8. 落地后的文档同步

实现并验收通过后：

1. 按第 4 节更新现行文档，删除文中「方案 / 未实现」的表述。
2. 把本文移到 `docs/history/completed/LIBJPEG-TURBO.md`，文首改成完成状态，
   写清日期和 commit，并指向 `manual/USER.md`、`design/PROVIDER.md`。
3. 更新 `docs/history/completed/README.md` 的归档表。
