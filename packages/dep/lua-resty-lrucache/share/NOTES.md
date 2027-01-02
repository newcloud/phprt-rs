# lua-resty-lrucache（dep share）

`lua-resty-lrucache` 是纯 Lua 库，提供 `resty.lrucache` / `resty.lrucache.pureffi`，
被 `lua-resty-core` 依赖，没有原生库。

## 安装位置

- 自己的 opt 前缀：`<opt>/lua-resty-lrucache-0.15-<build_id>/share/lua/5.1/resty/lrucache.lua`
  及 `resty/lrucache/...`；recipe 声明 `artifacts = ["share/lua/5.1"]` 和
  `runtime_dirs = ["share/lua/5.1"]`。
- 产品树：安装阶段和 `lua-resty-core` 的同名目录合并到 `<tree>/share/lua/5.1`
  （两者都写 `resty/` 下不同的文件，不冲突）；清单在 `<tree>/.phprt-files.json`。

## 运行

默认 `package.path` 已包含 `<nginx 安装目录>/share/lua/5.1/?.lua`，直接 `sbin/nginx`
即可；不需要额外配置 `LUA_PATH`。用 `lua_package_path` 时 `;;` 可回落默认路径。

```bash
phprt install --type=runtime-lib lua-resty-lrucache@0.15
```

## 边界

- 与 `lua-resty-core` 一起由 `lua-nginx-module` 引入；单独装只影响 opt store，不会生成
  产品树。
- 不区分 shared / static 变体。
