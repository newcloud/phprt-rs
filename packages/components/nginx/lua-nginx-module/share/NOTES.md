# nginx + lua-nginx-module（component share）

本目录是 `nginx` 产品里 `lua-nginx-module`（0.10.29）组件的使用材料。

## 安装

```bash
phprt add nginx@1.31 lua-nginx-module
phprt install nginx@1.31
# 或
phprt install nginx@1.31 --component lua-nginx-module
```

- 默认 `dynamic`：产物 `<tree>/modules/ngx_http_lua_module.so`，nignx 配置要
  `load_module modules/ngx_http_lua_module.so;`。
- `--static`：`--add-module` 编进 nginx 本体，不生成 `.so`，配置里不要写 `load_module`。
- 依赖自动带入：`luajit` 2.1、`lua-resty-core` 0.1（0.1.32 配本组件的 0.10.29）、
  `lua-resty-lrucache` 0.15。
- `pcre2` 约束：dynamic 模块加 `--static` 同时 pcre2 static 会在 `plan` 报错，改
  `lua-nginx-module=mode:static` 或让 pcre2 shared。

## 文件位置

- `<tree>/share/lua/5.1/{resty,ngx}/...`：两个纯 Lua dep 按 `runtime_dirs` 由安装
  阶段复制进来；`<tree>/.phprt-files.json` 记录本树部署的目录。目录由 phprt 管理，
  不要手改。
- 对应 opt 条目自己也有 `share/lua/5.1`，删产品树不影响 opt，删 opt 不影响产品树。

## 默认 Lua 搜索路径

`lua-nginx-module` 的 `prepare` 在 `src/ngx_http_lua_util.c` 的
`ngx_http_lua_new_state()` 里插了一段代码：主 Lua VM 初始化时用 `cycle->prefix`
拼出 `<nginx 安装目录>/share/lua/5.1/?.lua;`，放到默认 `package.path` 最前面。
因此直接运行 `<tree>/sbin/nginx` 就能 `require "resty.core"`，不需要 `LUA_PATH`，也
不需要包装脚本。

- `cycle->prefix` 来自 nginx 的 `--prefix={tree}`，运行期跟 `-p` 走；换目录用 `-p`
  启动也能找到新目录的产品树文件。
- 用户配置 `lua_package_path "$prefix/share/lua/5.1/?.lua;;";` 时 `;;` 回落到含产品树
  路径的默认值；写死路径且不用 `;;` 时按用户配置覆盖。
- 该补丁只加在产品树路径；LuaJIT 默认仍带 `/usr/local/share/lua/5.1` 回退项，
  要彻底禁止宿主模块需另行处理 LuaJIT 默认路径。

## 示例与自测

- `nginx-lua.conf.example`：最小 dynamic 配置模板（`@PORT@`、`@LOAD_MODULE@` 等）。
- `lua-demo.sh`：传入 `NGINX_TREE` 运行，检查 `share/lua/5.1/resty/core.lua`、清单文件和
  真实 Lua 端点：

```bash
NGINX_TREE=.phprt/nginx-1.31.11 bash lua-demo.sh
```

输出应包含 `lua-ok-3-a+b+c` 和 `match-table: ...`。

## 实测（2027-01-02）

- `phprt install nginx@1.31 --component lua-nginx-module` 成功，产品树 37 个 `.lua`，
  两个 dep 的 opt 条目也各有 37 个且 `build.json` artifacts 为 `{prefix}/share/lua/5.1`。
- 隐藏 `.phprt/opt/luajit-*` 后 `sbin/nginx` 启动成功，`/lua` 调用 `require("ngx.re")`
  + `ngx.re.match` 正常；复制安装树到新目录并用 `-p` 启动也正常。
- `remove lua-nginx-module --force` 后 `share/lua/5.1` 和 `.phprt-files.json` 消失。
- 与 `modsecurity=dep:libmodsecurity[...,lua,...]` 同装时两个模块共用产品树
  `lib/phprt/libluajit-5.1.so.2`，Lua 端点和 ModSecurity 的 `SecRuleScript` 同时工作；
  见 `packages/components/nginx/modsecurity/share/lua-demo.sh`。
- **`--static` 模式（nginx 1.31.11）**：`install nginx@1.31 --static` 同时带
  lua-nginx-module 和 modsecurity(lua feature)，19 个节点 rc=0；`nginx -V` 有
  `--add-module=.../lua-nginx-module/...` 与 `--add-module=.../modsecurity/...`，无
  `modules/` 目录；`ldd sbin/nginx` 只有 libm / libstdc++ / libgcc_s / libc；产品树
  `share/lua/5.1` 37 个 `.lua`，清单 `["share/lua/5.1"]`；挪走 `opt/luajit-*` 后
  `/lua` 200 输出 `lua-ok-3-a+b+c`，WAF 规则 403，`SecRuleScript` v1 403 / v2 200。
- **nginx 1.29.8 / 1.30.9**：分别 `install nginx@<系列> --component lua-nginx-module`
  成功，产品树各 37 个 `.lua`、清单 `["share/lua/5.1"]`，`share/lua-demo.sh` 均 PASS。
- **`lua_package_path` 行为**：写 `"$prefix/share/lua/5.1/?.lua;;"` 时 `;;` 回落到
  含产品树路径的默认值，`/lua` 200；写死 `"/nonexistent/?.lua"`（不用 `;;`）时 nginx
  启动失败，报找不到 `resty.core`，确认用户显式路径会整体覆盖默认路径。

## 边界

- `--static` 只在 nginx 1.31.11 上实测；1.29/1.30 只测了 dynamic。
- `resty.core` 与 `ngx_lua_version` 强绑定，升级 lua-nginx-module 要同时升级
  lua-resty-core。
- LuaJIT 默认 `package.path` 末尾仍带 `/usr/local/share/lua/5.1` 回退项；要彻底禁止
  宿主模块需另行处理 LuaJIT 默认路径。
