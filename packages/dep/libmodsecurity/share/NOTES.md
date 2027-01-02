# libmodsecurity（dep share）

`libmodsecurity` 3.0.19 是 ModSecurity v3 的核心库，被 nginx 的 `modsecurity` 组件
动态链接（`libmodsecurity.so.3`）。

## feature

| feature | 依赖 | configure 开关 | 说明 |
| --- | --- | --- | --- |
| `curl` | curl | `--with-curl` | 远程规则 |
| `libxml2` | libxml2 | `--with-libxml2` | XML 解析 |
| `lmdb` | lmdb | `--with-lmdb` | 集合持久化 |
| `ssdeep` | ssdeep | `--with-ssdeep` | `@fuzzyHash` |
| `maxmind` | libmaxminddb | `--with-maxminddb` | `@geoLookup` |
| `lua` | luajit | `--with-lua={dep:luajit}` | 规则里的 Lua（`SecRuleScript` 等） |

nginx 的 Product Bundle 默认打开前五个，`lua` 保持 opt-in；显式打开写法：

```bash
phprt install nginx@1.31 --component \
  'modsecurity=dep:libmodsecurity[maxmind,ssdeep,lmdb,lua,curl,libxml2]'
```

## Lua 备注

- `lua` feature 打开时，`libmodsecurity.so.3` 和 `ngx_http_modsecurity_module.so` 的
  `DT_NEEDED` 都带 `libluajit-5.1.so.2`，并且都解析到产品树 `lib/phprt`。
- 规则里用 `SecRuleScript <脚本.lua> "id:...,phase:1,deny,status:403,log"`；`main()`
  返回非空字符串触发规则动作，返回 `nil` 放行。脚本里可用 `m.getvar()` / `m.setvar()`
  等 ModSecurity Lua API。
- 与 `lua-nginx-module` 同装在一个 nginx 里时共用产品树 `lib/phprt/libluajit` 和
  `share/lua/5.1`，2027-01-02 实测可同时执行 Lua 端点和 ModSecurity Lua 规则。
- `lua` feature 只影响 libmodsecurity 的规则 Lua；nginx 配置里的 `content_by_lua` 仍由
  `lua-nginx-module` 提供。
