# 依赖变体的 bundle 默认值与 libxcrypt shared

状态：已完成（2026-12-14）。仅作历史；现行行为见
[manual/USER.md](../../manual/USER.md)、[manual/RECIPES.md](../../manual/RECIPES.md)、
[manual/NGINX.md](../../manual/NGINX.md)、[design/CONTRACT.md](../../design/CONTRACT.md)
和 [manual/OCI.md](../../manual/OCI.md)。

## 1. 目标

解决两个问题：

1. `recipes/dep/libxcrypt.star` 不再把 static 写死在基础 `configure` 里，而是同时
   声明 `shared` 和 `static` 两种构建能力。
2. bundle 增加依赖变体默认值，把 nginx 对 libxcrypt 的静态链接声明从 recipe 的
   “只提供 static” 改成 bundle 里的显式配置：

```toml
# recipes/bundles/nginx/defaults.toml
[dep_variants]
libxcrypt = "static"
```

最终效果：

- 默认安装 nginx（不带 `--static`）时，openssl / pcre2 / zlib 仍按 shared 构建，
  只有 libxcrypt 按 bundle 默认值构建 static 并静态链进 nginx。
- 开启 `xcrypt` feature 时仍然由 feature 的 `needs` 引入 libxcrypt、由
  `configure_options` 追加 `-L{dep:libxcrypt}/lib`。
- 关掉 `xcrypt` feature 时 libxcrypt 不在依赖闭包里，bundle 的 `[dep_variants]`
  不产生任何构建节点。
- 显式 `--dep 'libxcrypt=variant:shared'` 可以覆盖 bundle 默认值，用来构建和验证
  shared 变体。

## 2. 非目标

- 不新增 CLI 参数；`--dep <槽>=variant:shared|static` 已经存在，继续沿用。
- 不增加全局层 `bundles/defaults.toml` 的 `[dep_variants]`，也不增加
  `[target...]` 平台表达式里的 `dep_variants`。本方案只支持产品默认层和系列层。
- 不支持按 link unit 单独覆盖同一个 dep 的变体。`[dep_variants]` 和现有
  `--dep variant:` 一样按依赖槽生效，覆盖该槽的所有消费者。
- 不恢复 `static+shared` 双产物前缀、静态链接视图或全局 `dep_build_type`。
- 不改变 `xcrypt` feature 的默认启用集合和 `needs` 语义。

## 3. 现状核对

| 现状 | 位置 |
| --- | --- |
| `libxcrypt.star` 的基础 `configure` 写死 `--disable-shared --enable-static`，只声明 `static` | `recipes/dep/libxcrypt.star` |
| 依赖变体已经按 link unit 推导，显式 `--dep variant:` 覆盖自动推导 | `src/build.rs::variant_requests`、`src/recipe.rs::Selection.apply_dep_specs` |
| bundle 已有 `[deps]`、`[dep_sources]`、`[dep_features]`，没有变体默认值表 | `src/bundle.rs` |
| nginx / PHP 7.4～8.1 的 bundle 默认启用 `xcrypt`，依赖 `libxcrypt` 当前被迫 static | `recipes/bundles/nginx/defaults.toml`、`recipes/bundles/php/{7.4,8.0,8.1}.toml` |
| 变体解析结果用于构建、plan 渲染、state 的实际变体记录；state 的 `deps.<名>.variant` 记录显式意图 | `src/build.rs::plan`、`src/render.rs::build`、`src/state.rs::set_deps` |
| 组件 `constraints` 测试用 libxcrypt 作为“只声明 static 的 dep” fixture | `tests/static_plan.rs::conflicts_fire_for_static_only_dep` |

关键影响：libxcrypt 声明 shared 之后，它不再自动满足“所有消费者都静态链接”。
现在依赖“libxcrypt 只 static”默认行为的 nginx 和 PHP 7.4 / 8.0 / 8.1 都必须在
bundle 里显式写 `[dep_variants] libxcrypt = "static"`，否则默认会改为链接 phprt
编译的 shared libcrypt。

## 4. 设计

### 4.1 libxcrypt recipe

`recipes/dep/libxcrypt.star` 改成声明两种能力，基础 `configure` 只保留两种形态
共用的参数，不依赖重复参数的后写覆盖：

```python
return dep(
    name = "libxcrypt",
    ...
    build = autoconf(
        configure = [
            "--prefix={prefix}",
            "--enable-obsolete-api=no",
        ],
        shared = {
            "on": ["--enable-shared"],
            "off": ["--disable-shared"],
            "artifacts": [
                "lib/libcrypt.so.2.0.0",
                "lib/libcrypt.so.2",
                "lib/libcrypt.so",
            ],
        },
        static = {
            "on": ["--enable-static"],
            "off": ["--disable-static"],
            "artifacts": ["lib/libcrypt.a"],
        },
    ),
    ...
)
```

规则：

- 选 shared 时实际参数为 `--enable-shared --disable-static`；选 static 时为
  `--enable-static --disable-shared`。
- `--enable-obsolete-api=no` 保留在基础 `configure`，它的 SONAME 是
  `libcrypt.so.2`。shared 变体不是宿主 `libcrypt.so.1` 的替代品，只供 phprt 编译
  且带 rpath 的消费者使用。
- shared 的 `artifacts` 必须覆盖安装出来的实际运行时文件、SONAME 软链和
  `libxcrypt.so` 别名；实施时以 `make install` 的实际输出核对版本号文件名。
- 一个变体前缀仍只保留一种库形态；`static` 前缀只有 `.a`，`shared` 前缀只有
  `.so` 及软链。默认不预构建两种形态，只构建本次请求求并集得到的变体。

### 4.2 bundle `[dep_variants]`

只给产品默认 bundle 和系列 bundle 增加顶层表：

```toml
[dep_variants]
<依赖槽> = "shared" | "static"
```

- 键是依赖槽名，和 `[dep_features]` 在产品 / 系列层的 key 语义一致；校验它是已
  声明的依赖槽，不要求本次 feature 一定把它带进依赖闭包。
- 值只接受 `shared` / `static`，其他值加载 bundle 时报错并指出来源文件和键。
- 合并顺序沿用现有层：系列层 > 产品默认层。
- 只在依赖实际进入本次 managed 依赖闭包时生效；不在闭包（如 `--feature=-xcrypt`）
  或来源是 `system` / `bundled` 时忽略。

实际配置：

```toml
# recipes/bundles/nginx/defaults.toml
[dep_variants]
libxcrypt = "static"

# recipes/bundles/php/7.4.toml、8.0.toml、8.1.toml
[dep_variants]
libxcrypt = "static"
```

`recipes/bundles/nginx/defaults.toml` 被三个 nginx 系列共用，因此只写一次。

### 4.3 变体解析优先级

`variant_requests` 在当前自动推导和显式 `--dep variant:` 的基础上加入 bundle 默认值，
优先级从高到低：

```text
本次 CLI --dep <槽>=variant:...
  > state 中用户显式记住的 deps.<槽>.variant
  > CLI --static / state.default_static 的静态意向
  > bundle [dep_variants]
  > 按 link unit 自动推导（主 unit 默认 shared，独立 shared 组件恒为 shared）
```

实现语义：

- 显式 per-dep variant（CLI 或 state）保持现有行为：直接替换该 dep 的所有自动请求。
- 主 unit 因 `--static` 请求 static 时，bundle 的 `shared` 不能把它降级；static
  意向高于 bundle 默认值。
- bundle 的 `static` 可以把原本由主 unit 或 shared 组件产生的 shared 请求改成
  static。
- bundle 的 `shared` 只表示默认值；自然请求已经是 shared 时保持 shared，遇到
  static 意向时保持 static。
- bundle 指定的变体在目标 dep recipe 里没有声明时，在构建前报错并说明来自哪个
  bundle 文件、dep 支持哪些变体；不静默 fallback。现有报错写死了 `--dep ...`，需要
  同时覆盖 CLI / state / bundle 来源。
- 冲突检查 `constraints` 在最终变体求并集后照常执行。

### 4.4 state / scheme / plan / marker

- bundle 的 `[dep_variants]` 是默认值，**不写进 state**。`state.deps.<名>.variant`
  继续只记录用户显式的 variant（CLI 或旧 state）；默认值每次从 bundle 重新计算。
- 因此不要把 bundle variant 并进 `Selection.dep_intents` 后交给 `set_deps`；应作为
  单独输入传给 `variant_requests`，让显式选择与 bundle 默认值保持可区分。否则将来
  修改 bundle 默认值会被旧 state 中的值永久覆盖。
- `scheme` 不新增参数：只导出 state 里的显式 variant，不导出 bundle 默认值。
- `plan` / `plan --json` 的 dep 节点继续显示最终生效的 `variant shared/static`。
- `state.deps.<名>.variants` 仍记录本次实际构建的变体集合。
- 把最终生效的 bundle 变体（或对应的有效变体声明）纳入安装标记的 inputs 指纹，
  保证只改 bundle 的 `[dep_variants]` 也会让已安装树识别方案变化并重建；build_id /
  build.json 已经按变体区分，不受影响。

### 4.5 错误与校验

- `src/bundle.rs`：
  - 产品 / 系列层接受 `[dep_variants]`；全局层出现时报“不是全局 Bundle 允许的
    字段”，允许字段列表保持准确。
  - 解析时检查表、字符串值、空名字、重复键和值只能是 `shared` / `static`。
  - key 校验复用产品 / 系列 `[dep_features]` 的依赖槽校验逻辑。
- `src/build.rs::variant_requests`：
  - 显式 variant 不合法时保留现有错误形状，但把来源从写死的 `--dep` 改成实际来源
    说明。
  - bundle 指定了 recipe 未声明的变体时报错，并指出 bundle 层文件。
- 非 managed 且不在 `order` 里的槽不报错（与依赖版本线忽略规则一致）。

## 5. 改动清单

| 文件 | 改动 |
| --- | --- |
| `recipes/dep/libxcrypt.star` | 基础 configure 移出 shared/static 互斥参数；声明 shared / static 的 on / off / artifacts |
| `recipes/bundles/nginx/defaults.toml` | 新增 `[dep_variants] libxcrypt = "static"`，更新注释 |
| `recipes/bundles/php/{7.4,8.0,8.1}.toml` | 新增同样配置，保持这三个系列默认静态链接 libxcrypt |
| `src/bundle.rs` | `ProductBundle` / `Bundle` 增加 `dep_variants`；解析、合并、key 和值校验；全局层拒绝该字段 |
| `src/build.rs` | `variant_requests` 接收 bundle 变体默认值并按优先级应用；报错来源泛化；单测辅助签名同步 |
| `src/main.rs` | 把 effective bundle 的 dep_variants 传给 render / build plan / add 等所有调用 `variant_requests` 的位置 |
| `src/render.rs` | `build()` 传递 dep_variants 给 `variant_requests`，plan 输出保持显示实际变体 |
| `src/marker.rs` | 有效 bundle 变体进入 inputs 指纹 |
| `tests/static_plan.rs` | 新增 plan/覆盖/优先级用例；`conflicts_fire_for_static_only_dep` 改用真正的单变体 fixture，不再假设 libxcrypt 只 static |
| `tests/product_feature.rs` | 确认 `xcrypt` 默认/关闭行为和组织方式不被破坏 |

## 6. 验收

计划输出：

```bash
# 默认安装：libxcrypt 只有 static 节点，其余依赖仍 shared
phprt plan nginx@1.31 --json
# 期望 dep:libxcrypt 节点 variant = "static"；
# dep:openssl / dep:pcre2 / dep:zlib 仍是 shared

# --static 下行为不变
phprt plan nginx@1.31 --static --json

# 显式 CLI 覆盖 bundle 默认值
phprt plan nginx@1.31 --dep 'libxcrypt=variant:shared' --json
# 期望 dep:libxcrypt 节点 variant = "shared"

# 关掉 feature 后 libxcrypt 不进入闭包
phprt plan nginx@1.31 --feature=-xcrypt --json

# PHP 7.4 / 8.0 / 8.1 默认仍静态
phprt plan php@7.4 --json
```

实际构建验收：

```bash
phprt install nginx@1.31 --offline
readelf -d .phprt/nginx-1.31.10/sbin/nginx | grep NEEDED
# 期望 NEEDED 里没有 libcrypt.so.2 / libcrypt.so.1；openssl / pcre2 / zlib 仍动态

phprt install nginx@1.31 --dep 'libxcrypt=variant:shared' --reinstall --offline
readelf -d .phprt/nginx-1.31.10/sbin/nginx | grep NEEDED
# 期望出现 libcrypt.so.2，运行时库在安装树里且 rpath 可解析
```

测试覆盖：

- bundle 解析：合法 static/shared、非法值、空名字、未知依赖槽、全局层禁止。
- 优先级：bundle static 生效；CLI/state 显式 shared 覆盖；`--static` 意向不被
  bundle shared 降级；关闭 feature 后忽略默认值。
- state：bundle 默认值不写入 `deps.<名>.variant`；修改 bundle 后重新计算。
- libxcrypt recipe：两种变体各自的 configure 参数和 artifacts 通过加载校验；
  plan 中同一时刻只出现请求的变体。

## 7. 落地后同步的现行文档

- `docs/design/CONTRACT.md`：bundle 字段、依赖变体优先级、shared/static 单变体说明。
- `docs/manual/USER.md`：`[dep_variants]` 用法、优先级、`--dep variant:` 覆盖说明；
  替换“libxcrypt 只提供 .a”的例子。
- `docs/manual/NGINX.md`：xcrypt 默认由 bundle 指定 libxcrypt static 的说明。
- `docs/manual/OCI.md`：libxcrypt 默认静态链入的机制描述；shared 变体的 SONAME 与
  适用范围。
- `docs/manual/RECIPES.md`：bundle 文件表增加 `[dep_variants]`。
- `docs/design/FEATURES.md` / `docs/design/DEP-STORE.md`：涉及“libxcrypt 只 static”
  的例子改为 bundle 指定 static，或改用其他单变体例子。
- `docs/README.md`：实现完成后把本文从“未实现方案”移到历史并更新索引。
