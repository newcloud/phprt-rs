# nginx 组件 mode 改名：builtin → static

一次性记录，不作实施依据；现行行为见
[NGINX.md](../../../docs/manual/NGINX.md) §2/§3、
[USER.md](../../../docs/manual/USER.md) 的 `mode` 说明、
[CONTRACT.md](../../../docs/design/CONTRACT.md) 的组件规则。

## 背景

`--static` 的展开逻辑按 mode 名字找 `static`（`src/main.rs` 的
`expand_static_modes`），而 nginx 的 profile 把编进本体的方式叫 `builtin`，
于是 `install nginx --static --component lua-nginx-module` 不会折叠模块，模块保持
`dynamic`；随后 pcre2 按 `--static` 变 static，触发 `parent_forbid_static`
报错（`dep:pcre2 只支持 shared 变体`）。

改法是把 nginx 的 mode 名改成上游自己用的词：

- `builtin` → `static`（`--add-module`，编进 nginx 本体）
- `dynamic` 不变（`--add-dynamic-module`，产出 `modules/*.so`）

没有新增核心字段，也没有自动推断：`--static` 找 `static` 是既有语义，改名后
nginx 也落在同一条规则里。

## 改动

- `recipes/products/nginx/_profile.star`：`modes` 的 key、`defaults.bundled`。
- `recipes/components/nginx/lua-nginx-module.star`、`ngx-brotli.star`：`modes`。
- `src/manage.rs`：`mode_for_add` 把 `default_static` 判断提到 source 判断之前，
  这样 `install --static` 之后 `add` 的 external 组件也不会退回 dynamic。
- 文档：`NGINX.md`、`USER.md`、`GLOSSARY.md`、`DESIGN.md`、`PRODUCT.md`、
  `CONTRACT.md`、`PLAYBOOK.md`、`plan/STATIC-LTO.md`。
- 测试：`tests/static_plan.rs` 新增 `static_intent_folds_nginx_component_into_product`，
  约束相关用例改成显式 `mode:dynamic`；`src/manage.rs` 新增 external 的 add 用例。

## 验证

```bash
bash tests/ci/history/20261209-1610-nginx-static-mode/test.sh
```

结果：

- `nginx@1.31 --static --component lua-nginx-module`：`component:lua-nginx-module`
  是 `static`，`dep:pcre2` 是 `static`，没有 `constraints`；
- 默认安装：模块 `dynamic`，`constraints` 为
  `{"dep":"pcre2","only":["shared"],...}`，pcre2 只有 `shared`；
- 显式 `mode:dynamic` + `--static`：仍报“只支持 shared 变体”，提示 `mode:static`；
- `ngx-brotli` + `--static`：模块 `static`，`dep:brotli` static；
- `cargo test --workspace` 全绿。

## 说明

- mode 名会进 `scheme_digest`、marker（`component=X mode=Y`）和 state，改名后
  旧安装树里若有 `mode=builtin` 会报“不受契约支持”。当前本地 `.phprt` 没有
  `builtin` 记录，未加迁移；需要兼容旧树时再按 `state.rs` 已有迁移函数加别名。
- `tests/ci/history/20261209-1459-*` 和 `20261209-1538-*` 保留当时的 `mode:builtin`，
  仅加了一行改名说明。
