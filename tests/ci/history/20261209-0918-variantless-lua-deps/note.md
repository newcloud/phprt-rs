# 2026-12-09 不区分变体的 dep（nginx + lua-nginx-module）

## 测了什么

`lua-resty-core` / `lua-resty-lrucache` 是纯 Lua 包：`make` 是空目标，`make install`
只复制 `.lua`，没有 `.a` / `.so`。这次让“声明了 Build Flow 但 shared / static 都不写”
的 dep 变成**不区分变体**：只建一次、`build.json` 的 `variant` 为空、state 不写
`variants`、不做库形态清理、不加 `-fPIC`。

跑了：

```bash
phprt add nginx@1.29 lua-nginx-module
phprt install nginx@1.29
phprt install nginx@1.29        # 第二次应该是“方案一致，没有改动”
```

## 结果

- 修之前：`plan` / `add` / `install` 都报
  `dep:lua-resty-core 没有声明 shared / static，无法确定变体（主 unit请求 shared）`。
- 修之后：plan 里两个节点都没有 `variant`；安装成功。
- `.phprt/nginx-1.29.8/modules/ngx_http_lua_module.so` 存在。
- `nginx -V` 里有 `--add-dynamic-module=.../lua-nginx-module/v0.10.31`。
- `.phprt/opt/lua-resty-core-*/build.json` 的 `variant` 是 `""`，自身前缀里只有
  `build.json`（产物按 recipe 装进 LuaJIT 前缀）。
- `.phprt/opt/luajit-*/share/lua/5.1/{ngx,resty}` 有 37 个 `.lua`。
- `.phprt-deps.json` 里两个包的键是空字符串，state 里没有 `variants` 字段。
- 第二次 `install` 输出“方案与本次一致，没有改动”。

## 没测 / 可能的问题

- 只测了默认（非 `--static`）nginx。`--static` 下这两个包仍然只建一次，plan 已覆盖，
  没跑完整安装。
- `lua-resty-core` 的产物装进 LuaJIT 前缀，自己的 opt 前缀没有可校验的 artifacts；
  LuaJIT 前缀被删/重建时，`opt_entry_ready()` 只比对 `build.json`，看不到 payload
  丢失。这是既有的“装进别人前缀”问题，和变体模型无关。
- 需要 `ngx` 全局的 `require("resty.core")` 只能在 nginx 进程里验证；单独用
  `luajit -e` 会报 `attempt to index global 'ngx'`，`package.path` 能找到文件本身。
