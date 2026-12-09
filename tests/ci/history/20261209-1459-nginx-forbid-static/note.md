# 组件反向约束：`--static` 违反声明时直接报错

一次性记录，不作实施依据；现行行为见
[USER.md](../../../docs/manual/USER.md) 的 `--static` 一节、
[NGINX.md](../../../docs/manual/NGINX.md) §2、
[CONTRACT.md](../../../docs/design/CONTRACT.md) 的「依赖变体」和组件规则。
方案见
[history/completed/PARENT-FORBID-STATIC.md](../../../docs/history/completed/PARENT-FORBID-STATIC.md)。

## 背景

`--static` 安装 nginx 后加 `lua-nginx-module`（dynamic），模块能编出来但加载时报
`undefined symbol: pcre2_dfa_match_8`：pcre2 静态编进 nginx 时，链接器只抽入
nginx 自己用到的对象，模块借不到符号（lua-nginx-module issue #715）。

recipe 的声明是 `parent_forbid_static = {"dynamic": ["pcre2"]}`：**父产品不得以
static 构建 pcre2**。

中间有一版实现把它做成了“自动把 pcre2 改成 shared 继续构建”，这违反了
“recipe 只声明约束，不提供默认行为”（AGENTS.md 第 6 节）：声明被违反时应报错，
不能替用户改写选择。现已改成校验。

## 现在的行为

```text
$ phprt plan nginx@1.30 --static --component lua-nginx-module
error: dep:pcre2 只支持 shared 变体（component:lua-nginx-module 的 dynamic 约束）
  本次请求：static（主 unit）
  改用 mode:builtin，或去掉 --static
```

- 默认安装（无 `--static`）：请求本来就是 shared，声明满足，pcre2 只有 shared 一份；
- `--static` + `mode:builtin`：builtin 不声明这条约束，pcre2 照旧 static；
- 变体求解本身没有任何改写逻辑，声明只做校验。

## 验证

```bash
bash tests/ci/history/20261209-1459-nginx-forbid-static/test.sh
```

结果（`tests/ci/history/20261209-1538-nginx-builtin-lua/` 里还有 builtin 的真实构建）：

- `--static` + dynamic：退出码非 0，报错包含“只支持 shared 变体 / 本次请求：
  static（主 unit）/ mode:builtin”；
- 默认安装：`constraints` 为
  `{"dep":"pcre2","only":["shared"],"by":"lua-nginx-module","mode":"dynamic"}`，
  `dep:pcre2` 只有一个节点、`variant` 为 `shared`；
- `--static` + builtin：没有 `constraints`，`dep:pcre2` 是 `static`；
- `cargo test --test static_plan` 12 条全绿。

## 说明

- `plan` 输出里的约束段写成 `dep:pcre2  only shared  lua-nginx-module(dynamic)`：
  是“只支持 shared”，不是“你违反了”。
- 运行期验证用 `lua-nginx-module 0.10.29`：catalog 里的 lua-resty-core 0.1.32
  只接受 `ngx_lua_version == 10029`，默认的 0.10.31 会在 `require resty.core`
  时报 `0.10.29 required`，与这条约束无关。

> 2026-12-09 起 nginx 的 `builtin` mode 改名为 `static`；本记录保留当时的名字。

> 2026-12-09 起由 `conflicts()`（`constraints`）取代；现行行为见
> [PARENT-CONSTRAINTS.md](../../../../docs/history/completed/PARENT-CONSTRAINTS.md)。
> 本文的 `parent_forbid_static` 与 `mode:builtin` 只作历史，脚本不再重跑。
