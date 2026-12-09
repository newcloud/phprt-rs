# lua-nginx-module 的 builtin 模式（nginx@1.31 --static）

一次性记录，不作实施依据；现行行为见
[NGINX.md](../../../docs/manual/NGINX.md) §2 和
`recipes/components/nginx/lua-nginx-module.star`。

## 目的

确认 `lua-nginx-module` 能像 OpenResty 那样编进 nginx 本体（`--add-module`），
而不是只能做 `--add-dynamic-module` 的 `.so`；并确认 builtin + `--static` 时
pcre2 静态链接不会缺 `pcre2_dfa_match_8`。

## 改动

- `recipes/components/nginx/lua-nginx-module.star`：`modes` 从 `["dynamic"]`
  改成 `["builtin", "dynamic"]`，`desc` 同步。默认方式仍是 `dynamic`（external 的
  profile 默认），builtin 需要显式写 `mode:builtin`。
- 测试脚本：`tests/ci/history/20261209-1538-nginx-builtin-lua/test.sh`。

## 验证

```bash
phprt plan nginx@1.31 --static --component 'lua-nginx-module=mode:builtin' --json
phprt install nginx@1.31 --static \
  --component 'lua-nginx-module=mode:builtin,version:0.10.29' --reinstall
bash tests/ci/history/20261209-1538-nginx-builtin-lua/test.sh
```

结果：

- plan：`component:lua-nginx-module` 是 `builtin` / `fold`；没有 `constraints`；
  `dep:pcre2`、`dep:luajit`、`dep:openssl` 都是 `static`。
- `nginx -V` 有 `--add-module=.../lua-nginx-module/v0.10.29`，没有
  `--add-dynamic-module`；安装树里没有 `modules/ngx_http_lua_module.so`。
- `nm sbin/nginx` 里能找到 `pcre2_dfa_match_8`：静态 pcre2 的对象被链接器抽进来了。
- `ldd sbin/nginx` 没有 `libpcre2`，pcre2 完全静态。
- `nginx -t` 通过；`content_by_lua_block { ngx.say("lua-ok") }` 返回 `lua-ok`。

对照：同一棵树改用 `mode:dynamic` 时，`--static` 违反 `parent_forbid_static`，
plan 直接报错（`dep:pcre2 只支持 shared 变体`），不再自动把 pcre2 改成 shared。

## 说明

- 验证时把模块钉到 `0.10.29`：catalog 里的 lua-resty-core 0.1.32 只接受
  `ngx_lua_version == 10029`，默认的 0.10.31 会在 `require resty.core` 时报
  `ngx_http_lua_module 0.10.29 required`。这是版本数据问题，与 builtin 无关。
- `install --component` 是一次性选择，不写 `state.components`；要长期保留用
  `add nginx@1.31 'lua-nginx-module=mode:builtin'`。
- 脚本里 `nginx -V | grep -q` 会因 `grep -q` 提前退出触发 SIGPIPE，在 `pipefail`
  下返回 141；改成先把输出存变量再 grep。

## 未测

- `add` / `remove` 走 builtin 的增量重编提示（都是 fold，流程与 dynamic 相同）。
- `--static` 下 builtin 的 LTO 场景（属于 `docs/plan/STATIC-LTO.md`，未实现）。

> 2026-12-09 起 nginx 的 `builtin` mode 改名为 `static`；本记录保留当时的名字。
