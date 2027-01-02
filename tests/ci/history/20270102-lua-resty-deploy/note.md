# lua-resty 部署到产品树（2027-01-02）

- 两个 dep recipe 改为装进自己的前缀，声明 `artifacts = ["share/lua/5.1"]`、
  `runtime_dirs = ["share/lua/5.1"]`，不再写 `{dep:luajit}` 前缀。
- `src/build.rs` 新增 `deploy_runtime_data()`：安装阶段按 runtime 闭包复制
  `runtime_dirs` 到 `{tree}/<目录>`，合并多个包、冲突报错、写 `.phprt-files.json`、
  清理旧清单里不再需要的目录；不区分变体的 dep 参与，static 跳过，`self_managed` 跳过。
  `runtime_dirs` 不进 `build.json` / `build_id`。
- `lua-nginx-module` 的 `prepare` 给 `src/ngx_http_lua_util.c` 打补丁：主 Lua VM
  初始化时把 `<cycle->prefix>/share/lua/5.1/?.lua` 加到默认 `package.path` 最前面。

验证（`/home/z/testphp/build/lua-nginx-verify`，`phprt-lua` 为本提交构建的二进制）：

1. `add nginx@1.31 lua-nginx-module` + `install nginx@1.31` 成功；
   产品树 `share/lua/5.1` 下 37 个 `.lua`，两个 dep 自己的 opt 前缀也各有 37 个，
   `build.json` 的 `artifacts` 是 `["{prefix}/share/lua/5.1"]`，`.phprt-files.json`
   内容为 `["share/lua/5.1"]`。
2. 把 `.phprt/opt/luajit-2.1-20261117-2d7473f8` 临时改名，直接运行
   `<tree>/sbin/nginx -p <tree> -c <conf>`，`/lua` 返回 `lua-ok`；恢复后把整个安装树
   复制到新目录并用 `-p <新目录>` 启动，`/lua` 仍返回 `lua-ok`（路径跟随 `cycle->prefix`）。
3. `remove nginx@1.31 lua-nginx-module --force` 成功：`share/lua/5.1` 与
   `.phprt-files.json` 都消失，重编 nginx 后其余产物正常。
4. 单元测试：`deploy_runtime_data_copies_merges_and_cleans`（合并、重装清理、闭包清空）、
   `deploy_runtime_data_reports_conflicting_files_with_both_packages`（冲突信息含两个包名）。
5. `cargo fmt`、`cargo clippy --workspace --all-targets -- -D warnings`、
   `cargo test --workspace` 全过；`scripts/check-bundles.py` 通过。

## 与 ModSecurity（含 LuaJIT）联合（2027-01-02）

独立根目录 `/home/z/testphp/build/lua-waf-verify2`：
`install nginx@1.31 --component lua-nginx-module --component
'modsecurity=dep:libmodsecurity[maxmind,ssdeep,lmdb,lua,curl,libxml2]'`，19 个节点，rc=0。

- `ldd`：`ngx_http_lua_module.so`、`ngx_http_modsecurity_module.so`、`libmodsecurity.so.3`
  都解析到产品树 `lib/phprt/libluajit-5.1.so.2`。
- 配置同时 `load_module` 两个模块、`modsecurity on`，规则：`SecRule ARGS "@rx attack"`
  拒绝 + `SecRuleScript` 的 Lua 脚本检查 `X-Api-Version`（<2 返回字符串拒绝）。
- 隐藏 `.phprt/opt/luajit-*` 后启动 `sbin/nginx`：
  - `/ping` → 200
  - `/lua`（`require("ngx.re")` + `re.split`，再调 `ngx.re.match`）→ 200，输出
    `lua-ok-3-a+b+c` 和 `match-table: ...`，证明确实加载了产品树 `share/lua/5.1` 的
    resty.core/ngx 模块
  - `/lua?q=attack` → 403（ModSecurity phase 2 阻断）
  - `/lua` 带 `X-Api-Version: 1` → 403（ModSecurity 的 `SecRuleScript` Lua 脚本命中）
  - `/lua` 带 `X-Api-Version: 2` → 200，Lua 仍正常输出
- 走 `remove` 之外没有残留异常；`share/lua/5.1`、`lib/phprt` 的库解析路径都在产品树内。


## 追加验收（2027-01-02）

- nginx 1.31.11 `--static` + lua-nginx-module + modsecurity（libmodsecurity lua feature）：
  19 节点 rc=0；两个模块均 `--add-module` 编进本体、无 `modules/`；`ldd sbin/nginx`
  只有 libm / libstdc++ / libgcc_s / libc；隐藏 `opt/luajit-*` 后 `/lua` 200 输出
  `lua-ok-3-a+b+c`，`/lua?q=attack` 403，`SecRuleScript` v1 403 / v2 200。
- nginx 1.29.8、1.30.9 各装 lua-nginx-module：产品树各 37 个 `.lua`、清单
  `["share/lua/5.1"]`，`share/lua-demo.sh` 均 PASS。
- `lua_package_path "$prefix/share/lua/5.1/?.lua;;"`：`/lua` 200；写死
  `"/nonexistent/?.lua"`（不用 `;;`）时 nginx 启动失败（找不到 `resty.core`），确认
  显式路径覆盖默认路径。