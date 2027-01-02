# lua-resty-core（dep share）

`lua-resty-core` 是纯 Lua 库，没有 `.so` / `.a`，供 `lua-nginx-module` 在运行期
`require "resty.core"` / `require "ngx.re"` 等。

## 安装位置

- 自己的 opt 前缀：`<opt>/lua-resty-core-0.1.32-<build_id>/share/lua/5.1/{resty,ngx}/...`；
  recipe 声明 `artifacts = ["share/lua/5.1"]`，`build.json` 的 artifacts 是
  `{prefix}/share/lua/5.1`。
- 产品树：安装 nginx 带 `lua-nginx-module` 时，`deploy_runtime_data()` 按
  `runtime_dirs = ["share/lua/5.1"]` 复制到 `<tree>/share/lua/5.1`，清单写在
  `<tree>/.phprt-files.json`。`share/lua/5.1` 由 phprt 管理，不要手改。
- LuaJIT 的 `share/lua/5.1` 不再由本包写入；本包不改写 luajit 的 opt 前缀。

## 运行

nginx 的默认 `package.path` 已由 `lua-nginx-module` 在创建 Lua VM 时按
`cycle->prefix` 加上 `<nginx 安装目录>/share/lua/5.1/?.lua`，直接启动 `sbin/nginx`
即可 `require "resty.core"`，不需要 `LUA_PATH`。用户配置 `lua_package_path` 时用
`;;` 回落默认路径；写死路径且不用 `;;` 时按用户配置覆盖。

```bash
phprt install --type=runtime-lib lua-resty-core@0.1   # 只装 opt，检查 37 个文件
```

## 边界

- 版本必须和 `lua-nginx-module` 配对：`0.1.32` 只接受 `0.10.29`（`resty.core` 启动时
  校验 `ngx_lua_version`）；升级两条线一起改。
- 不区分 shared / static 变体；`--deps-variant static` 时仍按无变体依赖部署。
- 本次只在 nginx 1.31.11 + lua-nginx-module 0.10.29 上实测。
