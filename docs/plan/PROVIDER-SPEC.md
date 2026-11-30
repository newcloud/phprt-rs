# provider 依赖规格与 feature 传递

状态：方案，未实现。本文件只描述目标形状和验收方式，不代表当前代码行为；实现前
以 [PROVIDER.md](../PROVIDER.md)、[CONTRACT.md](../CONTRACT.md)、[STATE.md](../STATE.md)
的现行内容为准。

> 本文先固定问题和目标；第 2 节以下是上一版形状，尚未按本目标重写，冲突时以顶部
> 的目标和术语为准。

## 当前问题

问题不是 provider 机制不存在，而是 provider 的 feature 没有完整入口，四层对同一组
概念用了不同形状：

1. `--dep` 只能给版本线；feature 只能由组件的 `dep:NAME[...]` 转授，provider 包没有
   自己的 CLI / bundle / state 入口。
2. CLI 用 `包@线`，bundle 用 `包@线` 字符串，state 用扁平 `package / line / version /
   features`，scheme 又导出 `包@线`。同一条规则在四层各写各的，无法统一校验。
3. state 的 `bindings` 混放组件线和依赖槽，`deps` 没有 `provider` 层；分不清“用户显式
   请求”和“解析结果”。
4. feature 只增不减，重编判断也不看 feature：加 feature 可能不重编，去 feature 可能
   去不掉。
5. 没有一个可验证的样例证明 feature 能从 `--dep` / bundle 传到 provider 的 configure。

## 修改目标

1. 一条 provider 规则贯穿 CLI、bundle、state、scheme：
   - 显式 provider 必须写 `provider` 键；
   - 同名简写没有 `provider` 层；
   - state 的 `bindings` / `deps` 强制 `provider`。
2. `--dep` 能直接选 provider 包、线或精确补丁，并携带 feature，不要求组件存在。
3. feature 叠加：

   ```text
   provider feature = bundle 默认 ∪ --dep 显式 ∪ 组件 dep:NAME[...] 转授
   ```

   `features: []` 表示这个来源没有 feature，不清空其他来源。
4. state 分层：`bindings` 只记归一化后的显式依赖请求（`provider` 必填、不写
   `version`）；`deps` 记解析结果（`provider` 必填、写 `version`）；组件版本线不再
   放进 `bindings`。
5. scheme 能完整重放：provider 即使没有 feature 也导出完整 `provider:{...}`，不能
   退化成 `--dep zlib=2.3`；`--lock` 只额外加精确版本。
6. 重编以归一化请求为准：方案指纹包含 provider feature；`deps` 里的解析结果不作为
   下一次输入。
7. 测试只验 DSL 传递：用 `plan` / `scheme` 确认 `-march=native` 进入 provider 的
   configure，不做完整构建。

## 不是目标

- 不是让 `-march=native` 真正生效；
- 不是改 dep 的构建流程；
- 不是新增 provider 机制，机制已经存在；
- 不是把所有依赖都改成 provider。

## 统一术语

| 词 | 含义 | 出现位置 |
| --- | --- | --- |
| 依赖槽（slot） | 组件 `needs` 里的逻辑名，如 `zlib` | `--dep` 左边、state key、recipe `needs` |
| 包（package） | 实际 recipe / 构建目录 / 安装前缀名，如 `zlib-ng-compat` | `provider.package` |
| 源码段（catalog section） | catalog 里的段名，如 `zlib-ng`；版本和下载地址的来源 | recipe 的 `CATALOG` |
| 线（line） | 包的兼容线，如 `2.3` | `provider.line`、bundle 字符串 |
| 补丁（version） | 具体版本，如 `2.3.3` | `catalog` 数组、`state.deps.provider.version` |
| feature | 传给最终包的编译能力，如 `native-instructions` | `features` |

语义约定：

- **provider 不是第四层，也不是新的依赖类型**。它只是“这个槽由哪个包来填”的显式
  写法；槽、包、源码段是三个不同身份。
- 只有需要换包（`package != slot`）或直接带 feature 时，才写 `provider`；同名同线用
  简写。
- `bindings` 是请求，`deps` 是结果；请求里不写解析结果，结果不作为下一次输入。

## 1. 方案范围

本方案同时改 CLI `--dep`、bundle `[deps]`、state `bindings` / `deps` 和 scheme 导出；
recipe 的 dep / feature 机制不变。验收到 `plan` / `scheme` 为止，不做完整构建。

## 2. 强制规则

### 2.1 `provider` 键

| 层 | 形状 | `provider` 键 |
| --- | --- | --- |
| CLI 完整形式 | `SLOT=provider:{...}` | 强制 |
| CLI 简写 | `SLOT=LINE` / `SLOT=PATCH` | 不出现 |
| bundle 同名额 | `name = "line"` 或扁平表 | 不出现 |
| bundle 显式 provider | `name = { provider = {...} }` | 强制 |
| state `bindings` | `{ "provider": {...} }` | 强制 |
| state `deps` | `{ "provider": {...} }` | 强制 |

规则：

- 只要右侧是显式 provider 对象，`provider` 键不能省略。
- state 里每个依赖都必须有 `provider`；缺键直接报错，不做隐式补全。
- bundle 的同名额可以是字符串或扁平表，不写 `provider`；显式 provider 必须写
  `provider`。
- CLI 的 `provider:` 是判别标签，因为右侧还允许 `1.3` 这种标量简写。

### 2.2 `version`

- bundle 禁止写 `version`，补丁号只来自 catalog。
- CLI 的 `version` 是一次性精确 pin，不写进 `bindings`。
- state `deps.provider.version` 记录实际解析到的补丁。
- `scheme --lock` 用 `version` 导出精确重放命令。

### 2.3 feature

- `--dep` 可以带 `features`，不要求组件存在。
- 组件 `dep:NAME[...]` 和 `--dep` 的 feature 叠加，取并集。
- `features: []` 表示这个来源没有 feature，不清空其他来源。
- feature 名必须在绑定到的 dep recipe 的 `features` 里存在。
- feature 的 `needs` 引入的依赖必须已有绑定，否则求解报错。

## 3. CLI：`--dep`

### 3.1 完整形式

```bash
--dep 'zlib=provider:{package:zlib-ng-compat,line:2.3,features:[native-instructions]}'
```

精确补丁：

```bash
--dep 'zlib=provider:{package:zlib-ng-compat,version:2.3.3,features:[native-instructions]}'
```

只有 feature、使用默认包：

```bash
--dep 'openssl=provider:{line:3.5,features:[argon2]}'
```

### 3.2 简写

```bash
--dep zlib=1.3
--dep zlib=1.3.3
```

语义：

```text
zlib=1.3    -> { package: "zlib", line: "1.3",    features: [] }
zlib=1.3.3  -> { package: "zlib", version: "1.3.3", features: [] }
```

简写只用于默认包，即包名等于槽名或唯一默认候选。包名不同、需要 provider 或需要
feature 时，必须写完整 `provider:{...}`。

删除 `包@线` 简写：

```text
--dep zlib=zlib-ng-compat@2.3
--dep zlib=zlib-ng-compat@2.3.3
```

这两条不再支持，改为完整 provider 形式。

### 3.3 解析规则

- 左边必须是依赖槽，不是包名。
- `provider:` 后必须是 `{...}`，键用 `:`，逗号分隔。
- 允许的键：`package`、`line`、`version`、`features`。
- `package` 可省略，省略时走默认包解析。
- `line` / `version` 至少一个；两个都写时校验版本属于该线。
- `features` 可省略，按 `[]` 处理。
- feature 列表用 `[a,b]`，不带引号；整段参数用单引号包住。
- 未知键、重复键、空 feature、重复槽都报错。
- `zlib=1.3.3` 的简写仍按“先线名、后补丁”解析；有歧义时用 `line:` /
  `version:` 明确。

## 4. bundle：`[deps]`

### 4.1 同名额

```toml
[deps]
openssl = "3.5"
```

等价于：

```toml
openssl = { package = "openssl", line = "3.5", features = [] }
```

这里没有 `provider` 层。

同名额也可以写扁平表来带 feature：

```toml
openssl = { package = "openssl", line = "3.5", features = ["some-feature"] }
```

### 4.2 显式 provider

```toml
[deps]
zlib = { provider = { package = "zlib-ng-compat", line = "2.3", features = ["native-instructions"] } }
```

规则：

- 包名和槽名不同时必须写 `provider`。
- `provider` 里允许 `package`、`line`、`features`；禁止 `version`。
- `package` 可省略，省略时走默认包；显式 provider 通常写清楚。
- `features` 是该槽的默认 provider feature。
- `[component_presets].deps` 和产品 recipe 的 `deps` 继续只用于普通依赖的组件转授；
  provider feature 走 `[deps]`。

## 5. state.json

schema 版本升到 v5。

### 5.1 `bindings`

只记录 CLI 显式输入，不记录 `version`。

```json
"bindings": {
  "zlib": {
    "provider": {
      "package": "zlib-ng-compat",
      "line": "2.3",
      "features": ["native-instructions"]
    }
  }
}
```

简单 `--dep zlib=1.3`：

```json
"bindings": {
  "zlib": {
    "provider": {
      "package": "zlib",
      "line": "1.3",
      "features": []
    }
  }
}
```

### 5.2 `deps`

记录解析后的实际构建。

```json
"deps": {
  "zlib": {
    "provider": {
      "package": "zlib-ng-compat",
      "line": "2.3",
      "version": "2.3.3",
      "features": ["native-instructions"]
    }
  },
  "openssl": {
    "provider": {
      "package": "openssl",
      "line": "3.5",
      "version": "3.5.9",
      "features": []
    }
  }
}
```

规则：

- `provider` 强制存在。
- `package`、`line`、`version` 是解析后的值。
- `features` 是有效并集，排序去重。
- `deps.provider.features` 不作为下一次输入；下一次从 bundle、`bindings` 和
  `components.*.deps` 重新计算。

### 5.3 `components`

组件转授仍记录在组件自己的 `deps` 里：

```json
"components": {
  "zlib": {
    "line": "",
    "version": "8.5.13",
    "mode": "static",
    "installed": true,
    "deps": {
      "zlib": ["other-feature"]
    },
    "features": []
  }
}
```

有效 feature：

```text
deps.zlib.provider.features =
    bundle [deps].zlib 的 features
  ∪ bindings.zlib.provider.features
  ∪ components.*.deps["zlib"]
```

同样的槽在多个组件里请求 feature 时取并集。

## 6. scheme 导出

### 6.1 普通 `scheme`

同名默认包：

```bash
--dep openssl=3.5
```

`--dep` 带 feature：

```bash
--dep 'zlib=provider:{package:zlib-ng-compat,line:2.3,features:[native-instructions]}'
```

组件转授的 feature 仍留在组件 spec：

```bash
'zlib=mode:static,dep:zlib[other-feature]'
```

同一个 feature 同时来自 `--dep` 和组件时，两处都导出，重放时取并集；不在
`--dep` 里重复组件的部分。

### 6.2 `scheme --lock`

provider 精确版本：

```bash
--dep 'zlib=provider:{package:zlib-ng-compat,version:2.3.3,features:[native-instructions]}'
```

同名默认包：

```bash
--dep openssl=3.5.9
```

规则：

- 完整 provider 形式必须用单引号包住。
- 普通 `scheme` 只导出显式 `bindings`；bundle 默认不导出，bundle 会提供。
- `scheme --lock` 导出当前闭包的精确版本；`--dep` 的 feature 来自 `bindings`，
  组件 feature 仍在组件 spec 里。
- 不再导出 `--dep zlib=zlib-ng-compat@2.3` 这种形式。

## 7. 测试 feature

在 `recipes/dep/zlib-ng-compat.star` 声明：

```python
features = {
    "native-instructions": feature(
        configure = ["-march=native"],
    ),
},
```

目的只验证 feature 能沿新 DSL 传到 provider 的 configure 参数。

### 7.1 传递链路验收

CLI：

```bash
phprt plan php@8.5 \
  --dep 'zlib=provider:{package:zlib-ng-compat,line:2.3,features:[native-instructions]}'
```

检查 `dep:zlib` 的 configure 列表出现 `-march=native`。

bundle：

```toml
[deps]
zlib = { provider = { package = "zlib-ng-compat", line = "2.3", features = ["native-instructions"] } }
```

同样用 `plan` 检查 configure 参数。

叠加：

```bash
phprt plan php@8.5 \
  --dep 'zlib=provider:{package:zlib-ng-compat,line:2.3,features:[native-instructions]}' \
  --component 'zlib=mode:static,dep:zlib[other-feature]'
```

预期两个 feature 的 configure 参数都出现。

### 7.2 state / scheme 验收

安装成功后检查：

- `bindings.zlib.provider.features` 含 `--dep` 的 feature；
- `components.zlib.deps.zlib` 含组件转授的 feature；
- `deps.zlib.provider.features` 是两者并集；
- `components` 里没有 `provider` 键；
- `deps` 里每个依赖都有 `provider`。

`scheme` 应导出 `--dep` 的 provider spec 和组件的 `dep:zlib[...]`；`scheme --lock`
应导出精确 `version`。

### 7.3 构建注意

`-march=native` 不是 zlib-ng `./configure` 的合法参数，完整构建会被误解析成
`--sprefix=native`。因此：

- DSL 传递验收用 `plan` / `scheme`，不要用这个值做完整构建；
- 需要完整构建链路时，临时把 feature 的 configure 值换成 zlib-ng 接受的无害参数
  （如 `--warn`），验完再改；
- 真正的 native 构建另走 `CFLAGS=-march=native` 或 CMake 的
  `-DWITH_NATIVE_INSTRUCTIONS=ON`。

## 8. 校验与错误

必须新增的校验：

| 场景 | 结果 |
| --- | --- |
| CLI 完整形式缺 `provider:{...}` | 报错 |
| CLI 仍写 `pkg@line` 简写 | 报错，提示改用完整 provider |
| `line` / `version` 都缺 | 报错 |
| `line` 和 `version` 不一致 | 报错 |
| provider feature 不存在 | 报错，列出可用 feature |
| feature 的 `needs` 没绑定 | 报错，提示 `--dep` |
| bundle 显式 provider 缺 `provider` | 报错 |
| bundle provider 写 `version` | 报错 |
| state 依赖缺 `provider` | 报错，要求迁移或删除 state |
| state `bindings` 缺 `provider` | 报错，要求迁移或删除 state |
| 组件 feature 与 `--dep` feature 重名 | 允许，去重后取并集 |

## 9. 迁移

### 9.1 state v4 -> v5

- `deps.*` 的 `package` / `line` / `version` / `features` 包进 `provider`。
- `bindings.*` 的 `package` / `line` 包进 `provider`。
- `components.*.deps` 保留；它仍然表示组件转授。
- 旧 state 缺 `provider` 时，加载时迁移；迁移后写回 v5。

### 9.2 bundle

- 字符串保持字符串，语义为同名额 + `features: []`。
- 旧 `包@线` 字符串如果还存在，迁移为显式 provider 表。
- 所有需要 provider 的条目改成 `{ provider = {...} }`。

## 10. 实现清单（仅列文件，不是代码）

- `src/bind.rs`：provider spec 类型、默认包解析、feature 合并。
- `src/lock.rs`：`--dep` 解析、简写、精确补丁。
- `src/bundle.rs`：`[deps]` 字符串 / 扁平表 / provider 表。
- `src/state.rs`：v5 schema、迁移、provider 强制校验。
- `src/recipe.rs`：provider feature 校验、`feature.needs`。
- `src/render.rs` / `src/marker.rs`：`plan` 显示和 `scheme` 导出。
- `recipes/dep/zlib-ng-compat.star`：测试 feature。
- `docs/CLI.md`、`docs/CONTRACT.md`、`docs/STATE.md`、`docs/PROVIDER.md`、
  `docs/LOCK.md`、`docs/OUTPUT.md`、`docs/GLOSSARY.md`：同步上述形状。

## 11. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release
```

功能验收：

```bash
phprt plan php@8.5 \
  --dep 'zlib=provider:{package:zlib-ng-compat,line:2.3,features:[native-instructions]}'

phprt plan php@8.5 \
  --dep 'zlib=provider:{package:zlib-ng-compat,line:2.3,features:[native-instructions]}' \
  --component 'zlib=mode:static,dep:zlib[other-feature]'

phprt scheme php@8.5
phprt scheme php@8.5 --lock
```

必须确认：

- `--dep zlib=1.3` 仍是同名额简写，`features: []`。
- `--dep zlib=zlib-ng-compat@2.3` 报错。
- provider feature 出现在 `plan` 的 configure 参数里。
- state 的 `deps.*.provider` 和 `bindings.*.provider` 强制存在。
- `deps.provider.features` 是 `--dep`、bundle、组件三者的并集。
- `scheme` / `scheme --lock` 能重放出同样结果。
