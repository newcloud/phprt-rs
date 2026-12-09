2026-12-09 lua-nginx-module / lua-resty-core 版本配对

扩展：nginx 的 lua-nginx-module。
方式：改 catalog（去掉 0.10.31）+ recipe LINES 注释 + bundle 不动；用
`install nginx@1.31 --component lua-nginx-module` 重编；`plan --json` 断言版本。

原因：lua-resty-core 0.1.32 的 `resty/core/base.lua` 要求
`ngx_lua_version == 10029`，catalog 原来默认取 0.10.31，nginx 启动时
`require "resty.core"` 报 `ngx_http_lua_module 0.10.29 required`。
0.10.31 需要 lua-resty-core 0.1.34rc3（上游只有 RC），稳定版出来前不收。

结果：
- `plan` 解析为 component:lua-nginx-module 0.10.29 + dep:lua-resty-core 0.1.32；
- `nginx -V` 是 `--add-module=.../v0.10.29`；
- 启动后 `/lua` 返回 `lua-ok 10029`，resty.core 正常；
- 旧 state（nginx-1.29 里记着已装 0.10.31）`plan` 也能解析成 0.10.29，不需要改 state。

说明：
- 本地 `recipes/bundles/defaults.toml` 之前已被改成 mold（未提交），所以这次重编
  用的 mold，依赖条目也一起重编了；和版本修复无关。
- 同时在 `src/bundle.rs` 加了配对检查测试：catalog 里的
  lua-resty-core 0.1.32 必须对应 lua-nginx-module 0.10.29，单边更新会让测试失败。

没测：
- dynamic 模式（这次用默认 static 重编）；
- nginx 1.29 / 1.30 重编（1.30 之前实测 0.10.29 + 0.1.32 可运行）；
- resty.core 之外的 Lua API；
- 0.10.31 + 0.1.34rc3 组合。
