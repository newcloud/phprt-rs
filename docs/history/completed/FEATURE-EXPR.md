# feature 集合表达式（`...`）的易用性

状态：已实现（2026-12-29）。现行规则见 `docs/design/FEATURES.md` §2.3。

## 1. 问题

feature 列表的语法（[FEATURES.md](../../design/FEATURES.md) §2.3）：

```text
FeatureList := Item ("," Item)*
Item        := "..." | NAME | "-" NAME
```

- 有 `...`：在 base（bundle / state 的默认集合）上加减。
- 没有 `...`：结果就是列出的集合（替换）。
- `[]`：显式空集合；不写：沿用 base。

规则本身一致，但用起来容易错：

1. **`-x` 在没有 `...` 时不起作用。** `feature:[-libidn2]` 的结果是 `[]`，不是「默认去掉
   libidn2」。实测 `--dep 'libcurl=feature:[-libidn2]'`：nghttp2、zlib 一起被关，不报错。
   2026-12-29 测 libvips 时写 `--feature=-png,-webp,...`，14 次构建全是空集合。
2. **写 `x` 也是替换。** `--component 'gd=feature:[avif]'` 想「再开 avif」，实际只剩 avif，
   jpeg / webp / freetype 都关了。要写 `feature:[...,avif]`。
3. **同一个意思，不同位置写法不同。** 组件的 `dep:NAME[...]` 是 delta（不写 `...` 也是加减），
   `--dep 'NAME=feature:[...]'` 是替换（[FEATURES.md](../../design/FEATURES.md) 第 72～73、
   178～180 行）。`dep:jpeg[-simd]` 和 `--dep 'jpeg=feature:[-simd]'` 结果不同。
4. **`...` 和 shell 的关系。** `--feature '...,rocksdb'` 要加引号；`--feature -x` 被 clap
   当成参数，要写 `--feature=-x`。
5. **`--feature=` 和 `--feature '[]'` 不同**：前者清掉表达式回到 bundle 默认，后者是空集合。

## 2. 现状数据

- 文档里 `feature:[...` 出现 26 次，`feature:[名字` 16 次，`feature:[-` 2 次，`feature:[]` 6 次；
  测试里分别是 8 / 18 / 4 / 5 次。
- 本机 9 个 state 文件里没有显式 feature 表达式。
- State schema v8 及更早的列表迁移时前补 `...`（`src/state.rs` 第 369～372 行），说明旧语义
  是「追加」，v9 起改成「替换」。
- `scheme` 导出 state 里的原样表达式（含 `...`、`[]`）。

## 3. 用户想表达的几种意思

| 意思 | 现在的写法 | 常见程度 |
|---|---|---|
| 在默认上再开 x | `[...,x]` | 最常见 |
| 在默认上关掉 x | `[...,-x]` | 常见 |
| 只要 x、y（精确） | `[x,y]` | 测试、最小构建 |
| 全关 | `[]` | 少 |
| 回到默认 | 不写，或 `--feature=` | 少 |

最常见的两种都要写 `...`；不写 `...` 的默认行为（替换）对应的是较少用的意思。

## 4. 可选方向

### 4.1 只加报错和提示，不改语义

- 只有 `-x`、没有 `...` 和开启项时报错（原计划 B）。
- `plan` 输出求值后的集合，并标出和默认值相比加了 / 去了哪些。
- 好处：不破坏已有命令、state、scheme。
- 不足：问题 2（`[x]` 是替换）仍然静默；问题 3 不变。

### 4.2 默认改成 delta，替换要显式写

- `[x,-y]` 表示在默认上加减；精确集合写成 `[=x,y]`（或 `only:[x,y]` 之类的新写法）。
- `...` 不再需要（可以继续接受，等价于不写）。
- 和组件的 `dep:NAME[...]` 统一成一种语义。
- 代价：
  - 已有 state 里的「替换」表达式要迁移（加 schema 版本，旧的无 `...` 列表转成精确写法）；
  - `scheme` 导出格式变化，旧导出的命令在新版本里含义不同；
  - 文档、测试里约 50 处写法要改。

### 4.3 用不同参数区分

- `--feature +x,-y` 只做加减（`+` 必写），`--features x,y` 才是精确集合；值上的
  `feature:[...]` 同样分成两个属性。
- 好处：看参数名就知道语义，不靠 `...`。
- 代价：参数变多；值上的属性也要两套；和 4.2 一样要迁移 state / scheme。

### 4.4 混合：有 `-x` 或 `+x` 就是 delta

- 列表里出现带符号的项（`+x` / `-x`）时按 delta；全是裸名字时按精确集合；`...` 保留兼容。
- 好处：`[-libidn2]` 直接变成「默认去掉 libidn2」，`[x,y]` 仍是精确集合，已有的精确写法不变。
- 不足：`[avif]` 想「再开 avif」仍会被当成精确集合（问题 2 不解决），要写 `[+avif]`；
  规则多一层，要解释「为什么加个 `+` 意思就变了」。
- state / scheme：带 `-x` 无 `...` 的旧表达式语义改变（现在是空集合），需要迁移判断。

## 5. 要先定的问题

1. 最常见的「在默认上加减」要不要成为不写任何符号时的默认语义（4.2），还是保留替换为默认、
   只补报错（4.1）？
2. 组件 `dep:NAME[...]`（delta）和 `--dep 'NAME=feature:[...]'`（替换）要不要统一？
3. 改语义时，已有 state 和 `scheme` 导出的旧命令怎么处理：自动迁移，还是遇到旧写法报错并给出新写法？
4. 产品、组件、依赖三层是否必须同一种语义（现在是同一套语法，组件 `dep:` 例外）。

## 6. 参考

- Spack：variant 用 `+x` / `~x` 表示开关，spec 里只写要改的项，没写的取包默认值（相当于
  delta）；没有「替换整个集合」的写法，多值 variant 用 `x=a,b` 指定完整值。
- Cargo：`--features a,b` 是在默认 feature 上追加；要替换写 `--no-default-features --features a,b`。

两者都是「默认追加，替换要显式」。参考的具体文档出处和更多工具（Gentoo USE、vcpkg）未查，
讨论时补。

## 7. 已定：默认追加，`-*` 清空

| 意思 | 写法 |
|---|---|
| 在默认上再开 x | `[x]` |
| 在默认上关掉 x | `[-x]` |
| 清空 | `[-*]` |
| 精确集合 | `[-*,x,y]` |
| 回到默认 | 不写，或 `--feature=` |

- 每一项都在 base 上加减；`-*` 先去掉 base 的全部项，和它在列表里的位置无关。
- 只保留这一种写法：`...` 和 `[]` 报错，提示改写（`[...,x]` → `[x]`，`[]` → `[-*]`）。

### 7.1 bundle 的写法

bundle 的每一层以前一层的结果为 base（`src/options.rs` `apply_features`）：

| 层 | base |
|---|---|
| Platform `[dep_options]` | 空 |
| Platform `[target.'cfg(…)'.dep_options]` | 同作用域的 Platform 结果 |
| Product Bundle `[dep_options]` | Platform 结果 |
| Product Bundle `[component_options]` | 空（recipe 不带默认 feature） |
| Product Bundle `[product] features` | 空 |

现有 bundle 文件**不用改**：

- 所有 `features = [...]` 都是裸名字列表，没有 `...`、`-x` 或 `[]`（2026-12-29 grep）。
- 它们要么在 base 为空的层，要么覆盖的作用域在下层没有同名块（Product Bundle 覆盖 Platform
  `[dep_options]` 的同作用域块：0 处），所以「追加」和「替换」结果一样。

语义的变化只在「上层覆盖下层同作用域」时出现：

```toml
# Platform：[dep_options.libcurl."libcurl@8.24"] features = ["ssl", "nghttp2", "zlib", "libidn2"]

# Product Bundle 现在的写法（替换）在新语义下是追加，结果不变时可以不写：
[dep_options.libcurl."libcurl@8.24"]
features = ["brotli"]            # 新：在 Platform 默认上加 brotli
features = ["-libidn2"]          # 新：在 Platform 默认上去掉 libidn2
features = ["-*", "ssl"]         # 新：只要 ssl（替换 Platform 默认）
```

- `features = []` 在新语义下报错（不再表示清空），写 `["-*"]`。
- 现有 bundle 没有这种写法；`src/bundle.rs` 的单元测试里有带 `...` 的用例（第 4807、4890、
  5384 行附近），要改成新写法。

### 7.2 已定：旧 state 自动迁移，旧写法在命令行报错

- **state**：schema v17 → v18 自动迁移，不报错（用户没做错事，不该让 `install` 失败）：
  - 带 `...` 的列表：去掉 `...`，其余不变（`["...","x","-y"]` → `["x","-y"]`）；
  - 不带 `...` 的非空列表（替换）：前补 `-*`（`["x"]` → `["-*","x"]`）；
  - `["[]"]`（显式空集合）→ `["-*"]`；
  - 空列表（没写）不动。
  组件 state 的 `features` 和产品 / 依赖一样迁移（v8→v9 时组件没补 `...`，本来就是替换语义）。
  组件 state 的 `deps`（`dep:NAME[...]` 的请求）本来就是 delta，只把 `[]` 改成 `-*`。
- **命令行 / bundle**：旧写法 `...`、`[]` 报错并给出新写法，不静默接受：

  ```text
  error: feature:[...,avif] 里的 ... 已不再使用：feature 默认在已有集合上加减
    改成: feature:[avif]
  error: feature:[] 不再表示清空
    清空写: feature:[-*]
  ```

- **scheme**：按新语法导出（`--feature 'x,-y'`、`feature:[-*,x]`）；旧版本导出的命令里带
  `...` 的在新版本报错并给出改法，用户照改即可。

## 8. 实现

### 8.1 代码

| 位置 | 改动 |
|---|---|
| `src/spec.rs` `FeatureExpr` | 去掉 `extend` 字段；`empty` 改成 `clear`（来自 `-*`）。`parse`：`...` / `[]` 报错（见 7.2）；`-*` 只能出现一次。`eval`：`clear` 时 base 视为空，再加 `on`、去 `off`。`to_tokens`：`-*` 在最前，正项、负项各自排序 |
| `src/spec.rs` `compose` / `merge_delta` / `merge_request` | 三者合成统一的「后层在前层上加减」：CLI 有 `-*` 时替换 state，否则把加减合到 state 上；`merge_request` 保留「`-名字` 优先」 |
| `src/options.rs` `apply_features` | 去掉 `extend` 分支，按新 `eval` 求值并记来源 |
| `src/bundle.rs` 第 1740 行附近 | `features = []` 报错（提示 `["-*"]`），不再生成 `empty` |
| `src/state.rs` | `state_version()` 升到 18；加 v17 → v18 迁移（7.2）；迁移前后的单元测试 |
| `src/lock.rs`、`src/libinstall.rs` | `--dep`、`--runtime-lib` 值上的 `feature:[...]` 报错文案改成新写法 |
| `src/main.rs` | `--feature=`（清空表达式回到默认）保留；`--feature '[]'` 的说明改成 `-*` |

### 8.2 文档

- `docs/design/FEATURES.md` §2、§2.3、§6：语法、三层表、`dep:` 不再是例外、state 迁移说明（v17→v18）。
- `docs/manual/USER.md`：`--feature`、`--component ...=feature:`、`--dep ...=feature:`、
  `--runtime-lib ...=feature:` 的说明和全部示例（`[...,x]` → `[x]`，`[]` → `[-*]`）。
- `docs/manual/RECIPES.md`、`docs/manual/PHP.md`、`docs/design/CONTRACT.md`、`docs/agents/*`、
  `AGENTS.md` 示例命令里的旧写法。
- 改完 grep 确认 `docs/manual docs/design docs/agents AGENTS.md` 里没有 `feature:[...`、
  `feature:[]`、`--feature '...`。`docs/history/` 不改（只记录当时的做法）。

### 8.3 测试

- `src/spec.rs`：parse（`-*`、`...` 报错、`[]` 报错、`-*` 重复报错、`x` / `-x` 冲突）、eval、
  to_tokens、compose / merge 的组合。
- `src/state.rs`：v17 → v18 的四种列表迁移，组件 `features` / `deps`。
- `src/bundle.rs`：已有带 `...` 的用例（第 4807、4890、5384 行附近）改写；新增 `[]` 报错。
- 集成：`cargo test --bin phprt`，`plan_lock`、`platform_bundle`、`runtime_lib`、`static_plan`
  里涉及 feature 的用例；文档里改过的命令挑几条实跑 `plan`。
- 实测 libcurl：`--dep 'libcurl=feature:[-libidn2]'` 只关 libidn2；`[-*,ssl]` 只剩 ssl；
  `[...,x]` 报错并给出 `[x]`。

## 9. 实现记录（2026-12-29）

- `src/spec.rs` `FeatureExpr`：`clear`（`-*`）/ `on` / `off`；`...`、`[]` 报错；`compose` /
  `merge_delta` 统一成后层在前层上加减。
- `src/state.rs`：schema v18，`migrate_features_v18`。
- `src/marker.rs`：方案指纹里的表达式按 v17 写法记（`legacy_tokens` / `legacy_request`），
  已装的树迁到 v18 后指纹不变。实测 `gcc-lto-static` 实例 v17 → v18：0 个编译、39 个复用。
- `src/bundle.rs`：`features = []` 报错。
- 实测 libcurl：`[-libidn2]` 只关 libidn2；`[-*,ssl]` 只剩 ssl；`[...,x]`、`[]` 报错。
