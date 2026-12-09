# 组件禁止父产品以 static 构建某依赖

状态：已完成（2026-12-09）。仅作历史；现行行为见
[manual/USER.md](../../manual/USER.md) 的 `--static` 一节、
[manual/NGINX.md](../../manual/NGINX.md) §2、
[design/CONTRACT.md](../../design/CONTRACT.md) 的「依赖变体」和组件规则。
验证记录见
[tests/ci/history/20261209-1459-nginx-forbid-static/](../../../tests/ci/history/20261209-1459-nginx-forbid-static/note.md)。

> 2026-12-09 起由 [PARENT-CONSTRAINTS.md](PARENT-CONSTRAINTS.md) 的
> `constraints = [conflicts(...)]` 取代；本文的 `parent_forbid_static` 只作历史。

> 2026-12-09 起 nginx 的 `builtin` mode 改名为 `static`（`dynamic` 不变）；本文保留
> 当时的名字。现行名字见 [manual/NGINX.md](../../manual/NGINX.md)。

## 1. 要解决的问题

`nginx@1.30 --static` 安装后 `add nginx@1.30 lua-nginx-module`，模块能编译出来，
但加载失败：

```text
nginx: [emerg] dlopen() ".../modules/ngx_http_lua_module.so" failed
(...: undefined symbol: pcre2_dfa_match_8)
```

原因不是 phprt 的链接错误，是 nginx 的规定：dynamic module 只能从主程序的动态
符号表里解析外部符号，而 `lua-nginx-module` 直接调用 pcre2 的 DFA 接口，
自己的链接行里没有 `-lpcre2-8`。`--static` 时 pcre2 静态编进 nginx，静态链接
只抽入 nginx 自己用到的目标文件，`pcre2_dfa_match_8` 不在二进制里，
`-Wl,-E` 也导不出来。

上游结论（`lua-nginx-module` issue #715，维护者 agentzh）：有 dynamic module 用
到 PCRE 时，nginx 必须**动态链接** PCRE；同时静态一份、动态一份是“asking for
troubles”。

`--static` 本身没有错：它描述主 unit 的意向。错的是把只对主 unit 成立的意向
套到一个从主程序借符号的产物上。

## 2. 语义

组件（某个 mode）向父产品声明：**这个 dep 不能以 static 变体构建**。

- 方向是组件 → 父产品的依赖，不是组件自己的构建；
- 只否定 static 一种变体，不建立依赖边、不凭空要求某些变体；
- 声明只做校验：本次选择让该 dep 变成 static 时直接报错，不改写请求、不自动
  换成别的变体；
- 默认（无 `--static`）安装本来就请求 shared，天然满足这条声明；
- `builtin` 模式（模块编进 nginx 本体）不需要这条约束，所以声明挂在 mode 上。

## 3. recipe 写法

### 3.1 `component()` 新字段

`recipes/defs.star` 的 `component()` 增加：

```python
parent_forbid_static = {"<mode>": ["<dep>", ...]}
```

- key 必须是该组件 `modes` 里的 mode，否则加载失败；
- value 是父产品依赖集合里的 dep 槽名，不能为空；
- 只有 component 能写，dep / tool / product 写了报错。

### 3.2 `lua-nginx-module`

```python
    return component(
        name = "lua-nginx-module",
        ...
        needs = ["luajit", "lua-resty-core", "lua-resty-lrucache"],
        # dynamic 模块直接调用 pcre2 的 DFA 接口，符号从 nginx 本体解析。
        # nginx 静态链 pcre2 时只抽入自己用到的对象，模块加载会缺
        # pcre2_dfa_match_8；所以禁止本体以 static 建 pcre2。
        parent_forbid_static = {"dynamic": ["pcre2"]},
        ...
    )
```

`ngx-brotli` 不写这条：它的 brotli 是自己链的（`LIBRARY_PATH` + `-lbrotli…`），
不从主程序借符号。

## 4. 解析规则

```text
forbidden = union(选中组件在当前 mode 下声明的 parent_forbid_static)

按 link unit 求变体并集、按 dep 归一化        # 与没有声明时完全相同
校验 forbidden：
    dep 的请求里出现 static -> 报错（声明方、当前请求、可改法），不产出构建计划
加载时：
    dep 没有 shared 变体 -> 报错
```

要点：

- 只影响被点名的 dep 的校验，不改变体、不改请求；
- 没有 `--static` 时请求本来就是 shared，声明是 no-op；
- 声明随组件选择变化：`add` / `remove` / 换 mode 后重新计算。

## 5. 输出

### 5.1 `plan` 文本

```text
constraints
  dep:pcre2                only shared  lua-nginx-module(dynamic)

build order
   1. tool:make ...
   2. dep:pcre2                 10.49  shared
   ...
  10. product:nginx@1.30.8
```

`--static` 违反声明时不会输出计划，直接报错（见 §6）。

### 5.2 `plan --json`

`Sim` 增加 `constraints`（没有声明时省略），`only` 是允许的变体：

```json
"constraints": [
  {
    "dep": "pcre2",
    "only": ["shared"],
    "by": "lua-nginx-module",
    "mode": "dynamic"
  }
]
```

节点本身照旧：`"id": "dep:pcre2", "variant": "shared"`。

### 5.3 state

默认安装：`deps.pcre2.variants = ["shared"]`，`default_static` 为 `false`。
`--static` 违反声明时不会产出安装树，也不会写 state。

## 6. 错误信息

```text
error: dep:pcre2 只支持 shared 变体（component:lua-nginx-module 的 dynamic 约束）
  本次请求：static（主 unit）
  改用 mode:builtin，或去掉 --static

error: dep:libxcrypt 只有 static 变体，但 component:lua-nginx-module（dynamic）不允许 static
error: component:lua-nginx-module 的 parent_forbid_static 里的 pcre2 没有绑定版本线；用 --dep pcre2=<线> 指定（可用：10.49）
error: component:lua-nginx-module 的 parent_forbid_static 里的 mode builtin 不在 modes 里（builtin, dynamic）
error: dep:pcre2 不允许 parent_forbid_static
```

## 7. 行为矩阵

| 场景 | pcre2 | 说明 |
| --- | --- | --- |
| 默认安装（无 `--static`） | shared | 满足声明，行为不变 |
| `--static`，不选 lua 模块 | static | 声明不生效 |
| `--static`，lua 模块 `dynamic` | **报错** | 违反声明，不产出安装树 |
| `--static`，lua 模块 `builtin` | static | 只对 `dynamic` 生效 |
| `--static`，只选 ngx-brotli `dynamic` | static | brotli 不借 pcre2 符号 |
| pcre2 只有 static 变体 | 加载报错 | 声明无法满足 |
| 去掉 lua 模块后重新构建 | 回到 static | 声明随组件选择消失 |

## 8. 实施清单

1. `src/recipe.rs`：`Target` 增加 `parent_forbid_static`，校验 mode key 和空名字，
   非 component 拒绝。
2. `recipes/defs.star`：`component()` 增加同名参数和文档。
3. `src/variant.rs`：收集禁止项的 `forbid_static()`，含 dep 存在性和 shared 变体
   校验。
4. `src/build.rs`：`variant_requests()` 汇总变体后校验 forbidden，违反时报错，
   不改写请求。
5. `src/render.rs`：`Sim` 增加 `constraints`，文本在 `build order` 前输出。
6. `recipes/components/nginx/lua-nginx-module.star`：写 `parent_forbid_static`。
7. 测试：`--static` + lua `dynamic` 报错；默认安装 pcre2 只有 shared；
   `builtin` 不受影响；只有 static 的 dep 报错；非法 mode key 报错。
8. 验收：默认安装 nginx + lua 模块后 `nginx -t` 通过；`--static` 组合在构建前
   被拒绝。

## 9. 不在本方案范围

- 给 nginx 的 `dynamic` mode 补完整 link unit 声明（`link = "shared"`）；
- 给模块单独链第二份 pcre2，或 `--whole-archive` 强导静态符号；
- 在 CLI 上按 dep 覆盖变体；
- 通用的“组件要求父产品某 dep 必须 shared”正向声明（讨论见 AGENTS.md 第 6 节）。
