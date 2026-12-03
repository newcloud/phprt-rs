# libjpeg-turbo 替换 jpeg 槽（PHP 7.4–8.6）

状态：已完成（2026-12-03，未提交）。仅作历史；现行行为见
[USER.md](../../manual/USER.md) §3.6 / §5.2、[PROVIDER.md](../../design/PROVIDER.md)、
[CONTRACT.md](../../design/CONTRACT.md) §4.1 和 [SOLVER.md](../../design/SOLVER.md)。
代码与本文冲突时以代码实际行为为准。

## 1. 目标与范围

把 PHP 7.4–8.6 bundle 的默认 JPEG 依赖，从「包名和槽名都叫 `jpeg`」改成 provider 写法：

```toml
[deps]
jpeg = "libjpeg-turbo@3.1"
```

- 逻辑依赖槽仍是 `jpeg`，`gd` 的 `needs = ["jpeg"]`、`IMAGE_LINES` /
  `PRODUCT_DEP_LINES`、`dep:jpeg` 写法和 feature 都不变。
- 具体包和 catalog 源码段都改成上游项目名 `libjpeg-turbo`。
- 不新增 IJG libjpeg 源码线；当前 catalog 的 `jpeg` 源本来就是 libjpeg-turbo，
  本方案只是把包身份写清楚。
- 不新增 3.2 线，不升补丁；版本仍由 catalog 的 `3.1` 线决定（当前 3.1.4.1）。
- 不改构建参数、优化开关和默认 feature；`simd` 仍是显式 feature。

| PHP 系列 | 现在 | 本次 |
| --- | --- | --- |
| 7.4 | `[deps]` 没有 jpeg | 增 `jpeg = "libjpeg-turbo@3.1"` |
| 8.0 / 8.1 / 8.2 / 8.3 / 8.4 / 8.5 / 8.6 | `jpeg = "3.1"` | `jpeg = "libjpeg-turbo@3.1"` |

7.4 的默认组件里没有 `gd`，所以新增的 jpeg 默认线只有在选中 `gd`（或其它
`needs` 里带 `jpeg` 的组件）时才会进入构建闭包。

## 2. 现状

- `recipes/catalog.toml` 的 `[jpeg]` 段只有 `"3.1"` 一条线，URL 和 sha256 指向
  libjpeg-turbo 3.1.4.1；段名、包名、依赖槽名三者混用。
- `recipes/dep/jpeg.star` 实际执行的是 libjpeg-turbo 的 CMake 构建：
  `ENABLE_SHARED=ON`、`ENABLE_STATIC=OFF`、`WITH_TURBOJPEG=OFF`，产物
  `lib/libjpeg.so`；唯一的 feature 是 `simd`（需要 `nasm`）。
- `recipes/bundles/php/7.4.toml` 没有 jpeg 默认线；8.0–8.6 都写 `jpeg = "3.1"`。
- `recipes/components/php/gd.star` 的 `IMAGE_LINES` 对 7.4–8.6 都允许 jpeg `3.1`，
  并由 `PRODUCT_DEP_LINES` 逐系列展开；所以改包身份不需要动消费者 recipe。
- `recipes/upstream/jpeg.star` 已按 libjpeg-turbo 的 GitHub release 查询版本；
  catalog 自检要求每个源码段有同名 upstream 脚本。
- 解析器把 catalog 的**段名**当作依赖槽的初始集合：`bind::resolve` 只遍历
  `catalog.components` 来建立 `choices`。`jpeg` 现在既是段名又是槽名，所以能工作；
  一旦把段改名为 `libjpeg-turbo`，`jpeg` 就不再出现在这个集合里。

## 3. 设计决定

### 3.1 三个身份

按 [PROVIDER.md](../../design/PROVIDER.md) 的模型拆开：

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
- `nasm` 不写进 `needs`：`needs` 只放依赖槽，`nasm` 是构建命令。它继续写在
  `features.simd.requires.commands = ["nasm"]`，只有选中 `simd` 时才检查宿主 PATH；
  缺失时报 `dep:jpeg 的 feature simd 需要命令 nasm` 并给出安装提示。默认不选
  `simd` 的构建不需要 `nasm`。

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

### 3.6 解析器支持「只由 provider 填充的槽」

这是本方案的前置改动。只把 catalog 段和 recipe 改名会直接失败，实测加载期报：

```text
error: gd 的 PRODUCT_DEP_LINES.7.4.jpeg 不是 dep recipe
```

原因是 `jpeg` 不再是 catalog 段，也不再是同名 dep recipe，但下面几处仍假定
「槽名 = 同名包 = catalog 段名」：

1. **bundle `[deps]` 校验**：`bind::resolve` 用
   `metas.any(|m| m.kind == Dep && m.name == key)` 判断 key 是不是依赖库；
   `jpeg` 不是包名，会被判成「不是依赖库」。要改成「依赖槽」判断：同名 dep
   或任一 dep 的 `PROVIDES` 里有这个槽。provider 包本身（`libjpeg-turbo`）
   仍要拒绝。
2. **初始 `choices` 集合**：目前只遍历 `catalog.components`，`jpeg` 不在里面，
   于是 bundle 默认和 CLI/state 的 `--dep jpeg=...` 都不会进入 `choices`：
   - 只有一条线时，第 5 步会走 `Source::Auto`，打印「jpeg 自动使用唯一可用线」，
     而不是使用 bundle 默认；
   - 有多条 provider 线时，会错误地要求 `--dep`；
   - 显式 pin 被忽略；
   - 只通过 `needs` 引入、又没有 `PRODUCT_DEP_LINES` 约束时（如 imagick 的
     jpeg），槽完全不会进入 bindings。
   要把槽集合改成：catalog 段 ∪ 所有 `PROVIDES` 声明的槽；每个槽仍按
   「pins > bundle 默认 > 唯一候选」选线，provider 包名本身不作为槽。
3. **约束检查**：产品 `LINES.deps`、组件 `LINES.deps` 和 `PRODUCT_DEP_LINES`
   都用 `catalog.components.contains_key(dep)` 判断依赖是否存在；`jpeg` 不在
   catalog 段里，会被判成「catalog 没有这个组件」。要接受「有同名 dep 或
   有 provider 能填这个槽」的依赖。
4. **`validate_meta_catalog` 的 `PRODUCT_DEP_LINES`**：现在要求 key 必须是
   `metas` 里的同名 dep，并且 `catalog.lines(key)` 存在；要改成按槽校验：
   - 同名 dep 或至少一个 provider 声明了这个槽；
   - allowed 逻辑线必须出现在「同名包的 catalog 线 ∪ 所有 provider 的
     `PROVIDES[包线][槽]`」里。
   建议把这套「槽 -> 可用线」逻辑提取成 `bind` 里的公共函数（`slot_lines`
   目前是私有），`recipe.rs` 校验和 `bind::resolve` 共用。
5. **state 解析**：`state.deps.jpeg.package` 是 `libjpeg-turbo` 时，
   `effective_pins` 生成 `SlotChoice::named("libjpeg-turbo", "3.1")`，依赖上面的
   `choices` 集合才能生效；state 迁移见 3.7。

必须补的单元测试：

- provider-only 槽使用 bundle 默认，且不打印「自动使用唯一可用线」；
- `--dep jpeg=3.1` / `--dep jpeg=libjpeg-turbo@3.1` 生效；
- `--dep libjpeg-turbo=3.1` 仍报 provider 错误；
- provider-only 槽有多条线时，bundle 默认优先，缺默认时报错并提示 `--dep`；
- `PRODUCT_DEP_LINES` 引用 provider-only 槽能通过加载；
- 只通过 `needs = ["jpeg"]` 引入、没有 jpeg 的 `PRODUCT_DEP_LINES` 约束的
  依赖（如 `imagemagick`）也能绑定 jpeg。

这组改动是通用能力，不只服务 jpeg；`zlib-ng-compat` 现在能工作是因为
`[zlib]` 段仍然存在，不能拿它当 provider-only 槽的验证。

### 3.7 state 迁移

旧 state（v4）里 `deps.jpeg.package` 和 `bindings.jpeg.package` 可能是 `jpeg`
或空。包改名后：

- `deps.jpeg.package == "jpeg"` 或空 → `libjpeg-turbo`；
- `bindings.jpeg.package == "jpeg"` → `libjpeg-turbo`；
- `bindings.jpeg.package` 为空保持为空（省略包名 = 默认提供者，仍然有效）。

只改 `package`，`line` / `version` / `features` 不动。旧包和新包一直是同一份
libjpeg-turbo 源码，迁移不改变实际产物。

迁移要放在 `ProjectState::load` 的 v3 迁移之后、反序列化之前。不迁移的后果：

- `deps` 的 pin 会变成 `SlotChoice::named("jpeg", ...)`，解析时报
  「「jpeg」不是 recipe」；
- `bindings` 的旧 package 会被 `usable_choice` 过滤掉，用户显式指定的线丢失。

安装树的行为：

- 构建目录、安装前缀和构建签名按包名，改名后会从 `deps/jpeg-3.1.4.1` 变成
  `deps/libjpeg-turbo-3.1.4.1`；`Target.package != name` 会进入构建签名。
- 已装标记里有 `inputs` 的项目会走 `Plan::Rebuild`，按新签名增量重编，不需要
  `--reinstall`；标记里没有 `inputs` 的旧树无法判断，会落回 `UpToDate`，需要
  `--reinstall` 重装一次。
- 显式 `state.bindings` 迁移后，方案指纹里的 binding 会从 `3.1` 变成
  `libjpeg-turbo@3.1`（包名等于槽名时省略包名），这类项目会提示方案不同，
  按提示 `--reinstall` 重装。
- 旧 `deps/jpeg-*` 目录不会自动删除；按现有规则保留，确认无用后手工清理。

## 4. 改动清单

| 文件 | 改动 |
| --- | --- |
| `recipes/catalog.toml` | `[jpeg]` 改名 `[libjpeg-turbo]`，保留 `3.1` 补丁数组，加 ABI 注释 |
| `recipes/upstream/jpeg.star` | 改名为 `libjpeg-turbo.star`，更新注释 |
| `recipes/dep/jpeg.star` | 改名为 `libjpeg-turbo.star`，`name` 改包名，加 `PROVIDES` 和 ABI 注释 |
| `recipes/bundles/php/7.4.toml` | `[deps]` 新增 `jpeg = "libjpeg-turbo@3.1"` |
| `recipes/bundles/php/8.0.toml` … `8.6.toml` | `jpeg = "3.1"` 改成 `jpeg = "libjpeg-turbo@3.1"` |
| `src/bind.rs` | `[deps]` 按槽校验；`choices` 纳入 `PROVIDES` 槽；约束检查接受 provider 槽；新增测试 |
| `src/recipe.rs` | `PRODUCT_DEP_LINES` 按槽校验；测试里的 `catalog.components["jpeg"]` 改用 `libjpeg-turbo` |
| `src/state.rs` | 加载时迁移 `deps` / `bindings` 里的 `jpeg` 包名；加单元测试 |
| `docs/manual/USER.md` | `--dep` 左边是依赖槽；补 jpeg 例子；state 迁移说明 |
| `docs/design/PROVIDER.md` | 补 provider-only 槽（没有同名 catalog 段）的模型、state 迁移、验收 |
| `docs/design/CONTRACT.md` | `[deps]` / `PRODUCT_DEP_LINES` 的 key 是依赖槽；补不带 `CATALOG` 的 provider 例子 |
| `docs/design/ADD-RECIPE.md` | PHP 8.5 / 8.6 当前默认快照改成新写法 |
| `docs/design/SOLVER.md` | 说明 `PRODUCT_DEP_LINES` 的 key 是槽，可以是 provider 槽 |

消费者 `recipes/components/php/gd.star`、`gd` 的 preset、`IMAGE_LINES`、
`PRODUCT_DEP_LINES` 都不改。`docs/design/CATALOG-UPDATE.md` 里的 jpeg 是历史记录，
不改写；不要为了改名去动已完成章节和夹具说明。

## 5. 验证

解析层（不需要编译）：

```bash
# 8.5 默认包含 gd，应看到 dep:jpeg；7.4 要显式选 gd
cargo run -- plan php@8.5 | grep dep:jpeg
cargo run -- plan php@7.4 --component gd | grep dep:jpeg
# 只通过 needs 引入 jpeg 的组件也要能绑定（imagick -> imagemagick -> jpeg）
cargo run -- plan php@8.5 --component imagick | grep dep:jpeg

cargo run -- plan php@8.5 --component 'gd=feature:[jpeg]' --dep jpeg=3.1
cargo run -- plan php@8.5 --component 'gd=feature:[jpeg]' --dep jpeg=libjpeg-turbo@3.1
cargo run -- plan php@8.5 --component 'gd=feature:[jpeg]' --dep libjpeg-turbo=3.1   # 必须报错
cargo run -- plan php@8.5 --component 'gd=feature:[jpeg]' --dep jpeg=libjpeg-turbo@3.2 # 必须报错
cargo run -- plan php@8.5 --json | grep 'deps/libjpeg-turbo'
cargo run -- audit php@8.5
```

- `plan` 里不能出现「jpeg 自动使用唯一可用线」；出现说明 bundle 默认没有进入
  `choices`。
- `plan --json` 的 jpeg 节点 `prefix` 应是 `deps/libjpeg-turbo-3.1.4.1`，
  不是 `deps/jpeg-*`。

构建层：

- `install php@8.5 --component gd`，确认 `gd_info()` 的 JPEG Support 为 yes，
  `ldd` 中 `libjpeg.so.62` 来自安装树。
- `readelf -d .phprt/php-8.5.*/deps/libjpeg-turbo-*/lib/libjpeg.so | grep SONAME`
  必须是 `libjpeg.so.62`，不能出现 `.so.7` / `.so.8`。
- 至少再编一次 7.4（最老系列）和 8.6（最新系列）的 gd，确认头文件和 ABI 都正常。
- `phprt catalog update --dry-run libjpeg-turbo` 能查询；`catalog update jpeg`
  报 catalog 里没有这个组件。
- `state.json` 的 `deps.jpeg` 应是 `package: libjpeg-turbo`、`line: 3.1`、
  `version: 3.1.4.1`。

state 与文档：

- 旧 v4 state 夹具（`deps.jpeg.package = "jpeg"`、`bindings.jpeg.package = "jpeg"`）
  加载后变成 `libjpeg-turbo`，`line` 仍是 `3.1`；
- 空 `deps.jpeg.package` 也会迁移；空 `bindings` 保持为空；
- `python3 scripts/check-docs.py check`；
- `cargo fmt --all`、`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo build --workspace --release`。

按 [tests/ci/README.md](../../../tests/ci/README.md) 把这次验证落盘到
`tests/ci/history/20261203-0055-libjpeg-turbo/`，包含 `test.sh` 和 `note.md`。

本次验证结果（2026-12-03）：

- 解析层脚本通过：8.5 / 7.4 的 gd / imagick 都绑定 `dep:jpeg` 到
  `libjpeg-turbo`，`--dep jpeg=3.1` 和 `--dep jpeg=libjpeg-turbo@3.1` 可用，
  provider 包和 3.2 线按预期报错，JSON 前缀是 `deps/libjpeg-turbo-3.1.4.1`。
- `install php@8.5 --component 'gd=feature:[jpeg,webp,freetype]' --reinstall`
  完成；`gd_info()` 的 JPEG / PNG / FreeType / WebP Support 都是 1，
  `ldd` 的 `libjpeg.so.62` 来自安装树，SONAME 是 `libjpeg.so.62`；
  `state.deps.jpeg` 是 `package: libjpeg-turbo`、`line: 3.1`、`version: 3.1.4.1`。
- `install php@7.4 --component 'gd=mode:shared,feature:[jpeg]' --reinstall`
  编出并加载了 gd，`gd_info()` 的 JPEG Support 是 1，`gd.so` 链接安装树的
  `libjpeg.so.62`。
- `install php@8.6 --component 'gd=mode:shared,feature:[jpeg]' --reinstall`
  结果相同，JPEG Support 是 1。
- `catalog update --dry-run libjpeg-turbo` 返回无更新；`catalog update --dry-run jpeg`
  报 catalog 里没有这个组件。

## 6. 风险与处理

| 风险 | 处理 |
| --- | --- |
| 只改 catalog/recipe，加载期就失败 | 3.6 的解析器和校验改动与改名同一次提交，先跑 provider-only 槽的单元测试 |
| bundle 默认 / `--dep jpeg=...` 被忽略 | `choices` 纳入 `PROVIDES` 槽；验收检查没有「自动使用唯一可用线」提示 |
| `PRODUCT_DEP_LINES` 仍按同名包校验 | 改成按槽校验，allowed 线取同名包线与 provider 线的并集 |
| 打开 JPEG7/JPEG8 破坏 v6b ABI | 不打开，不加 feature；验收检查 SONAME |
| 旧 state 仍记 `package: jpeg` | `ProjectState::load` 一次性改名；加单元测试 |
| 旧安装树前缀/签名变化 | 有 `inputs` 的标记走增量重编；没有的按提示 `--reinstall`；旧 `deps/jpeg-*` 手工清理 |
| catalog 更新找不到脚本 | upstream 脚本与 catalog 段一起改名，靠 `phprt-upstream` 自检 |
| 误把 `libjpeg-turbo` 写在 bundle key 或顶层 | 由 provider 槽校验报错；文档写清楚 |

## 7. 不做的内容

- 不新增 IJG libjpeg 源码线，也不保留同名兼容包。
- 不升级到 3.2 线；版本升级仍按 catalog 正常流程单独做。
- 不改 `simd` 默认值，不引入 `WITH_12BIT` / `WITH_16BIT`。
- 不改 gd 的 feature 名或 `dep:jpeg` 写法。
- 不改 `docs/design/CATALOG-UPDATE.md` 的历史章节。
