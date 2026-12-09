# 组件对父产品的链接约束：conflicts()

状态：已完成（2026-12-09）。仅作历史；现行行为见
[manual/USER.md](../../manual/USER.md) 的 `--static` 一节、
[manual/NGINX.md](../../manual/NGINX.md) §2、
[design/CONTRACT.md](../../design/CONTRACT.md) 的组件规则。

## 1. 目标

把 `parent_forbid_static` 从「按 mode 禁止某个 dep 用 static」升级为一条可读的
**组合冲突**声明：

```python
constraints = [
    conflicts(
        id = "pcre2-dynamic-module",
        when = {"mode": "dynamic"},
        fact = {"unit": "parent", "dep": "pcre2", "linkage": "static"},
        reason = "Nginx 使用 --static 时会将 PCRE2 静态链接到主程序，可能导致动态 lua_nginx_module 缺少所需符号。请移除 --static，或单独将 PCRE2 配置为 shared。",
    ),
]
```

要解决的问题：

- 现在的字段名把 `static` 焊死，语义只剩「禁止 static 变体」，读不出「约束的是父产品的链接决策」；
- 报错只有中文片段可断言，测试脆弱；
- 上游原因只能写在 recipe 注释里，用户看不到。

改完的判据：`plan nginx@1.31 --static --component 'lua-nginx-module=mode:dynamic'`
报 `error[pcre2-dynamic-module]`，首行仍是「只支持 shared 变体」并给出 `mode:static`
的出路；不违反时该错误不出现，`plan` 的 `constraints` 段保留 `only shared` 预览。

## 2. 边界

| 对象 | 本方案的处理 |
| --- | --- |
| 声明方 | 只有 component；dep / tool / product 写了报错 |
| 约束对象 | 只实现 `unit = "parent"`：父产品主 unit（产品本体 + fold 组件）对 dep 的选择 |
| `unit = "self"` | 目前只支持 `parent`；其他值（含 `self`）加载期报错，有需求再开发 |
| 极性 | 只否定：命中事实就报错，不要求某个变体必须存在 |
| 改写 | 不改 `--static` 意向、不改请求、不换变体 |
| 作用域 | `when.mode` 单值；只对当前选中的 mode 生效 |
| 传递 | 只约束点名的 dep 自己，不约束它的依赖，也不约束别的 dep |
| 严重程度 | 只有 error，不引入 warning |
| 身份 | 只做校验，不进 `scheme_digest` / `inputs_digest` / state |

## 3. 现状与缺口

| 机制 | 现在 | 需要补的 |
| --- | --- | --- |
| 声明 | `parent_forbid_static = {"<mode>": ["<dep>"]}` | `constraints` 列表 + `conflicts()` |
| 方向 | 只在字段名和注释里 | `fact.unit` 显式声明，进报错和 plan |
| 身份 | 无 id | `id` 必填，进报错和 plan，测试断言它 |
| 原因 | recipe 注释 | `reason` 进报错；为空时改打印声明规则的 recipe 与 id |
| 校验 | mode ∈ modes、dep 能解析 | 增加 id 唯一、事实键封闭、unit/linkage 值域、dep 命名空间 |
| 报错 | 中文片段可断言 | `error[<id>]` 开头 |
| `plan` | `dep/only/by/mode` | 增加 `id/unit/linkage/reason`，`only` 保留 |

## 4. DSL

### 4.1 `component()` 字段

去掉 `parent_forbid_static`，增加：

```python
constraints = [],   # conflicts() 的列表
```

### 4.2 `conflicts()`

名字沿用 Spack 的 `conflicts()`；一次调用返回一条规则。`recipes/defs.star` 新增：

```python
def conflicts(id, fact, when, reason = ""):
    """组件对父产品的链接冲突。

    id     规则标识；进报错首行和 plan，测试按它断言。
    when   规则何时生效。目前只支持 {"mode": "<mode>"}，必须是该组件的 modes 之一。
    fact   不允许成立的事实：
             unit    "parent"（父产品主 unit）；其他值暂不支持。
             dep     依赖槽名；unit=parent 时必须在产品的依赖槽里。
             linkage "shared" / "static"，dep 的链接方式。
    reason 可选，只解释原因，不覆盖报错的首行、上下文和出路。
           为空时报错改为打印声明这条规则的 recipe 与 id。
    """
    return {"id": id, "when": when, "fact": fact, "reason": reason}
```

### 4.3 nginx 的写法

```python
    return component(
        name = "lua-nginx-module",
        product = "nginx",
        source = "external",
        modes = ["static", "dynamic"],
        ...
        constraints = [
            conflicts(
                id = "pcre2-dynamic-module",
                when = {"mode": "dynamic"},
                fact = {"unit": "parent", "dep": "pcre2", "linkage": "static"},
                reason = "Nginx 使用 --static 时会将 PCRE2 静态链接到主程序，可能导致动态 lua_nginx_module 缺少所需符号。请移除 --static，或单独将 PCRE2 配置为 shared。",
            ),
        ],
    )
```

`ngx-brotli` 不写：它的 brotli 是自己链的，不从主程序借符号。

## 5. 语义

一条规则 = 一个 `when` + 一个 `fact`：

- **生效**：本次选择里该组件的 mount mode 等于 `when.mode`；
- **违规**：生效期间，`fact` 描述的状态在最终计划里成立——即 `dep` 以
  `fact.linkage` 被构建，且请求方包含 `unit` 指定的 link unit；
- **结果**：报错，不产出构建计划；
- **不强制存在**：规则不要求 `dep` 被选中，也不要求 `dep` 提供某个变体；
  不成立就不报错；
- **不传播**：`dep` 的依赖不受影响；
- **多条规则**：只报第一条。按 `(dep, id)` 排序取第一条，其余不输出；规则不合并、
  不互相覆盖。

### 5.1 mode 从哪来

`--static` 是构建意图，不是某个组件的 mode。它先展开成 CLI 层的 mode，再参与
选择合并。最终 mode 的优先级：

1. 本次 CLI 显式写 `name=mode:...`；
2. `--static` 展开：组件 `modes` 里有 `static` 且 strategy 是 fold 时选 `static`
   （`expand_static_modes`，写在 CLI 层，覆盖下面的默认值）；
3. state 记住的上次 mode；
4. bundle 的 preset / `default_components`；
5. 组件自己的 `default_mode` 和产品 profile 的 defaults。

bundle 里的 mode 只是默认值，用户显式指定或 `--static` 展开时都会被覆盖。
`when.mode` 比较的是走完这五步之后的**最终 mode**，不看它来自哪一层。

所以在 nginx 上：`install nginx@1.30 --static` 不写 mode 时，lua-nginx-module 被
展开成 `static`，规则不命中；只有显式 `mode:dynamic` 才会让最终 mode 是 dynamic。
反过来，如果某个组件不能 fold（`modes` 里没有 `static`，或 strategy 不是 fold），
`--static` 不会把它推成 static，规则会按它实际的 dynamic mode 判断。

`unit = "parent"` 的含义是「产品主 unit 请求了这个变体」。fold 组件共享主 unit，
所以它们拉进来的 dep 也算父产品的请求。

实现时依赖一条现有不变式：static 变体只可能由主 unit 请求（独立组件恒为 shared），
且 `unit = "parent"` 的 `dep` 必须在产品依赖槽里。因此「请求里出现该变体」等价于
「父产品主 unit 请求该变体」，不需要给请求记录加 unit 维度。将来支持 `unit = "self"`
或跨产品共享 dep 时，才需要把请求记录改成带类型的 unit 集合，届时另开方案。

## 6. 校验

| 字段 | 规则 | 失败时机 |
| --- | --- | --- |
| `id` | 非空；所有已加载组件之间唯一 | registry 组装期 |
| `when` | 只允许 `mode` 一个键，值必须是该组件 `modes` 之一 | 加载期 |
| `fact` | 必须有 `unit` / `dep` / `linkage`，不接受别的键 | 加载期 |
| `fact.unit` | 只允许 `"parent"`；`"self"` 明确报「暂不支持」 | 加载期 |
| `fact.linkage` | `"shared"` / `"static"` | 加载期 |
| `fact.dep` | unit=parent 时必须能在产品的依赖槽里解析（不是「registry 里恰好有同名 dep」） | registry 组装期 |
| `reason` | 可选字符串；不做内容校验 | 加载期 |
| 声明方 | dep / tool / product 写了 `constraints` 报错 | 加载期 |

组装期指所有 target 已加载、产品上下文可用、尚未解析版本的时机；这里能判断
「是不是产品的依赖槽」，加载单文件时不能。

## 7. 执行点

`src/build.rs` 的 `variant_requests` 在按 link unit 求完变体并集、按 dep 归一化
之后、返回 `Requests` 之前：

1. 收集生效规则：选中组件 × `sel.mode_of(component) == when.mode`；
2. 对每条规则查 `requests[dep]` 是否含 `fact.linkage`；
3. 命中就拼错误并 `bail!`，不产出计划。

`src/variant.rs` 的 `forbid_static` 改名为 `active_conflicts`，返回
`Vec<Rule>`（不再按 dep 合并），每条带 `id` / `unit` / `linkage` / `by` / `mode` /
`reason`。`allowed_variants` 保持原样，用于 plan 的 `only`。

## 8. 输出

### 8.1 `plan` 文本

```text
constraints
  dep:pcre2  (父产品主 unit)  only shared  ← lua-nginx-module(dynamic)  [pcre2-dynamic-module]
```

一行一条规则；`only` 由 `declared(dep) − {fact.linkage}` 算，保持现在的预览能力。

### 8.2 `plan --json`

```json
"constraints": [
  {
    "id": "pcre2-dynamic-module",
    "dep": "pcre2",
    "unit": "parent",
    "linkage": "static",
    "only": ["shared"],
    "by": "lua-nginx-module",
    "mode": "dynamic",
    "reason": "Nginx 使用 --static 时会将 PCRE2 静态链接到主程序，可能导致动态 lua_nginx_module 缺少所需符号。请移除 --static，或单独将 PCRE2 配置为 shared。"
  }
]
```

没有生效规则时省略该字段（与现在一致）。

### 8.3 报错

```text
error[pcre2-dynamic-module]: dep:pcre2 只支持 shared 变体（父产品主 unit；component:lua-nginx-module 的 dynamic 约束）
  本次请求：static（主 unit）
  原因：Nginx 使用 --static 时会将 PCRE2 静态链接到主程序，可能导致动态 lua_nginx_module 缺少所需符号。请移除 --static，或单独将 PCRE2 配置为 shared。
  改用 mode:static，或去掉 --static
```

- 首行由核心拼：可变体集合、方向、声明方、mode；
- `本次请求` 由运行时拼；
- `原因` 只在 `reason` 非空时出现；
- `reason` 为空时，改为一行 `规则：<recipe 文件路径>（<id>）`，指向声明这条规则的
  recipe：

  ```text
  error[pcre2-dynamic-module]: dep:pcre2 只支持 shared 变体（父产品主 unit；component:lua-nginx-module 的 dynamic 约束）
    本次请求：static（主 unit）
    规则：recipes/components/nginx/lua-nginx-module.star（pcre2-dynamic-module）
    改用 mode:static，或去掉 --static
  ```

  recipe 路径来自 `Target.recipe`（加载时记录，`#[serde(skip)]`，不进 JSON / digest）；
- `reason` 非空时按原文输出，不截断、不改写；随后的出路行保留，它给出具体的
  `mode:static`（保留 `--static`、把模块编进本体），与 `reason` 里的建议互补；
- 出路从组件的其它 mode 生成，只列实际可用的；
- 多条规则命中时只输出第一条（按 `(dep, id)` 排序）。

## 9. 身份与状态

- 规则内容不进 `scheme_digest` / `inputs_digest` / state；
- 改 `reason`、改 `id`、加删规则都不触发重编；
- 没有 state 迁移：旧字段只被一个 recipe 使用，且不落盘。

## 10. 迁移

- `recipes/components/nginx/lua-nginx-module.star` 直接换成新写法；不保留旧字段别名
  （全仓只有这一处使用）。
- `tests/ci/history/` 里的旧记录保留原样，只在 `note.md` 末尾加一行
  「2026-12-09 起由 `conflicts()` 取代」；不重跑、不改断言。
- `docs/history/completed/PARENT-FORBID-STATIC.md` 加一行指向本文，不改正文。

## 11. 改动清单

| 文件 | 改动 |
| --- | --- |
| `recipes/defs.star` | `component()` 去掉 `parent_forbid_static`、加 `constraints`；新增 `conflicts()` 与说明 |
| `recipes/components/nginx/lua-nginx-module.star` | 换成 `constraints = [conflicts(...)]` |
| `src/recipe.rs` | `Target.constraints`；`ConstraintDecl` / `when` / `fact` 结构（`deny_unknown_fields`）；加载期校验字段形状与 mode，组装期校验 id 唯一与「dep 属于产品依赖槽」；非 component 报错 |
| `src/variant.rs` | `Forbid` → `Rule`；`forbid_static` → `active_conflicts` |
| `src/build.rs` | `variant_requests` 用新规则；拼 `error[<id>]`、方向、`reason`、出路 |
| `src/main.rs` | 错误已带 `error[` 前缀时不再叠 `error:` |
| `src/render.rs` | `Constraint` 增加 `id` / `unit` / `linkage` / `reason`；文本段 |
| `src/audit.rs`、`src/plan.rs`、`src/manage.rs`、`src/state.rs`、`src/build.rs` 测试 fixture | 字段改名 |
| `tests/static_plan.rs` | 用例迁移 + §12 新增断言 |
| `docs/manual/USER.md` | `--static` 一节的约束措辞 |
| `docs/manual/NGINX.md` | pcre2 约束的写法与报错示例 |
| `docs/design/CONTRACT.md` | 组件规则：`constraints` 代替 `parent_forbid_static` |
| `docs/design/DESIGN.md`、`PRODUCT.md`、`DEP-STORE.md`、`GLOSSARY.md`、`agents/PLAYBOOK.md` | 名词与示例 |
| `docs/history/completed/PARENT-FORBID-STATIC.md` | 一行取代说明 |
| `tests/ci/history/<新目录>/` | plan 与报错断言脚本、`note.md` |

## 12. 验收

命令：

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

行为（`tests/static_plan.rs` 与 CI 记录都要覆盖）：

1. `--static` + 显式 `mode:dynamic`：失败，stderr 含
   `error[pcre2-dynamic-module]`、`只支持 shared 变体`、`父产品主 unit`、
   `原因：`、`mode:static`；
2. `--static` + 不写 mode：`component:lua-nginx-module` 是 `static`，
   `dep:pcre2` 是 `static`，无 `constraints`；
3. 默认安装：模块 `dynamic`，`constraints[0]` 的 `id` / `unit` / `linkage` / `only`
   / `by` / `mode` 正确；
4. `when.mode` 不命中（`mode:static`）时规则不出现、不报错；
5. 同一事实由两个组件声明（fixture）：只报一条，按 `(dep, id)` 排序的第一个；
   第二个 id 不出现在 stderr 里；
6. 未知 `fact` / `when` 键、非法 `unit` / `linkage`、空 `id`、重复 `id`：
   加载或组装期报错；
7. `unit=parent` 但 dep 不在产品依赖槽（包括只被别的组件带进来）：报错；
8. `reason` 省略时，错误里有 `规则：<recipe>（<id>）` 这一行、没有「原因」行；
9. 改 `reason` 不改变构建计划（`plan` 的 `order` 与 `constraints` 之外的字段完全
   一致）；约束不进 `scheme_digest` / `inputs_digest` / state。

## 13. 不在本方案范围

- `severity` / warning；
- `unit` 的其它取值（目前只有 `parent`，需要时再开发）；
- 全局或跨组件、跨产品的规则文件；
- 正向要求（`require` / 必须 shared）；它会改写构建，并牵动 digest 与状态迁移；
- 字符串路径写法（`"parent.dep.pcre2.linkage=static"`）；
- 多 mode 作用域、集合匹配、否定条件；
- 传递约束（约束 dep 的依赖）；
- 产品 recipe 声明约束。

## 14. 已定

- `reason` 保留原文，不截断、不改写、不做去重。
- 规则只在 `--static` + 显式 `mode:dynamic` 时命中；文案里的「移除 `--static`」
  针对的就是这个场景。生成的出路行同时给出 `mode:static`，保留 `--static`、
  把模块编进本体。
- 「单独将 PCRE2 配置为 shared」按 `reason` 原文保留；本方案不新增按 dep 指定
  链接方式的开关。

## 15. 与现有文档的关系

- 现行行为见 [../../manual/USER.md](../../manual/USER.md) 的 `--static` 一节、
  [../../manual/NGINX.md](../../manual/NGINX.md) §2、
  [../../design/CONTRACT.md](../../design/CONTRACT.md) 的组件规则。
- 上一版方案见 [PARENT-FORBID-STATIC.md](PARENT-FORBID-STATIC.md)，
  仅作历史。
- 静态链接的全局方案见 [../../plan/STATIC-LTO.md](../../plan/STATIC-LTO.md)。
