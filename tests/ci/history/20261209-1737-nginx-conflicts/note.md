# 组件约束：`conflicts()` 取代 `parent_forbid_static`

一次性记录，不作实施依据；现行行为见
[USER.md](../../../../docs/manual/USER.md) 的 `--static` 一节、
[NGINX.md](../../../../docs/manual/NGINX.md) §2、
[CONTRACT.md](../../../../docs/design/CONTRACT.md) 的「依赖变体」和组件规则。
方案见
[history/completed/PARENT-CONSTRAINTS.md](../../../../docs/history/completed/PARENT-CONSTRAINTS.md)。

## 背景

上一版用 `parent_forbid_static = {"dynamic": ["pcre2"]}` 表达“父产品不得以 static
构建 pcre2”。字段名把 `static` 焊死，方向只能靠注释猜，报错也没有稳定句柄。

现在改成一条组合冲突声明：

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

## 现在的行为

```text
$ phprt plan nginx@1.30 --static --component 'lua-nginx-module=mode:dynamic'
error[pcre2-dynamic-module]: dep:pcre2 只支持 shared 变体（父产品主 unit；component:lua-nginx-module 的 dynamic 约束）
  本次请求：static（主 unit）
  原因：Nginx 使用 --static 时会将 PCRE2 静态链接到主程序，可能导致动态 lua_nginx_module 缺少所需符号。请移除 --static，或单独将 PCRE2 配置为 shared。
  改用 mode:static，或去掉 --static
```

- 只有 `--static` + 显式 `mode:dynamic` 才命中；`--static` 不写 mode 时组件被推导成
  `static`，规则不出现；
- 默认安装请求 shared，规则只出现在 `plan` 的 `constraints` 段，不报错；
- `plan --json` 的 `constraints[0]` 带 `id` / `dep` / `unit` / `linkage` / `only` /
  `by` / `mode` / `reason`；
- 多条规则命中时只报按 `(dep, id)` 排序的第一条；
- `reason` 为空时改为打印 `规则：<recipe>（<id>）`，不打印「原因」；
- 约束只做校验，不改请求、不换变体，也不进 `scheme_digest` / `inputs_digest` /
  state。

## 验证

```bash
bash tests/ci/history/20261209-1737-nginx-conflicts/test.sh
cargo test --test static_plan
cargo test --workspace
```

结果：

- `--static` + dynamic：退出码非 0，报错含 `error[pcre2-dynamic-module]` /
  `只支持 shared 变体` / `父产品主 unit` / `原因：` / `mode:static`；
- `--static` + 不写 mode：没有 `constraints`，模块与 pcre2 都是 static；
- 默认安装：`constraints` 字段完整，`dep:pcre2` 只有 shared 一份；
- `--static` + `mode:static`：没有 `constraints`，pcre2 仍是 static；
- 去掉 `reason`：报错含 `规则：…/lua-nginx-module.star（pcre2-dynamic-module）`，
  没有「原因」行；
- `tests/static_plan.rs` 15 条全绿，`cargo test --workspace` 全绿。
