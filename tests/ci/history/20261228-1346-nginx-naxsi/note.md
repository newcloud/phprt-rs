一次性记录，不作实施依据；现行行为见 `docs/manual/NGINX.md` 第 5 节，
方案见 `docs/plan/NGINX-MODULES.md`。

# naxsi 1.8 接入

`tests/ci/history/20261228-1346-nginx-naxsi/test.sh` 在临时根里跑完整个流程并通过
（`ALL PASS`）：

- plan：nginx `1.29` / `1.30` / `1.31` 都解析出 `component:naxsi` 和
  `dep:libinjection 4.0.3`。
- dynamic 安装（`install nginx@1.31 --component naxsi --offline`）：
  `nginx -V` 有 `--add-dynamic-module=.../naxsi/1.8`；
  `modules/ngx_http_naxsi_module.so` 存在；`ldd` 无 `not found`，
  `libinjection.so` 解析到树内 `lib/phprt`，rpath 是 `$ORIGIN/../lib/phprt`；
  nginx configure 日志有 `Using system libinjection`（走 pkg-config，没走子模块）。
- 运行期烟测：`load_module` + 源码包里的 `naxsi_rules/naxsi_core.rules`，
  `SecRulesEnabled` / `DeniedUrl "/RequestDenied"` / `CheckRule "$SQL >= 4" BLOCK`；
  `GET /` 返回 200，`GET /?id=1 union select 1` 返回 403。
- 切 static（`add nginx@1.31 'naxsi=mode:static' --force`）：
  `nginx -V` 有 `--add-module=.../naxsi/1.8`，`sbin/nginx` 的 `ldd` 有
  `libinjection.so` 并解析到树内；不写 `load_module` 的配置同样烟测通过。

版本选择：`nbs-system/naxsi` 已归档，README 指向 `wargio/naxsi`；后者有正式
tag（1.5～1.8）。用 1.8 的 release tarball，不依赖子模块，而是新增 dep
`libinjection` 4.0.3（script 构建，装头文件、`.a`/`.so` 和 `libinjection.pc`）。

## 功能补充测试（`func-test.sh`，用上面装好的 static 树）

| 场景 | 配置 | 结果 |
| --- | --- | --- |
| `LibInjectionSql` | core rules + `wl:<核心规则id, 不含内部 1–20>` 放行 ARGS + `LibInjectionSql` + `CheckRule "$LIBINJECTION_SQL >= 1" BLOCK` | `?q=hello` 200；`?q=1' or '1'='1` 403 |
| `LibInjectionXss` | 同上，换 `LibInjectionXss` / `$LIBINJECTION_XSS` | `?q=hello` 200；`?q=<script>alert(1)</script>` 403 |
| 白名单 `wl:1000` | core rules + `CheckRule "$SQL >= 4" BLOCK` + `BasicRule wl:1000 "mz:ARGS"` | `?id=1 union select 1` 200（被放行）；`?id=/*x*/` 403（其他规则仍拦） |
| `LearningMode` | core rules + `LearningMode` + `CheckRule "$SQL >= 4" BLOCK` | `?id=1 union select 1` 200（不拦）；`error.log` 有 `NAXSI_FMT ... config=learning ... cscore0=$SQL&score0=8&id0=1000` |

注意：`naxsi_core.rules` 里的 `#@MainRule ... id:1..20` 注释行也会被
`grep id:` 抓到；做「只留 libinjection 打分」的隔离测试时白名单要排除 1–20
（内部规则），否则会把 `libinjection_sql`(17) / `libinjection_xss`(18) 一起放行。
不加载任何 `MainRule` 时 naxsi 会按内部规则 `id:19`（no generic rules）拦掉所有请求。

## 未测项

- 1.29 / 1.30 只跑了 `plan`，没有真实编译。
- 没有测试随包 `naxsi_rules/whitelists`、`naxsi_rules/blocking`、`crs` 和
  `nxapi`/`nxtool`。
- 没有测 `libinjection` 的 static 变体（默认 shared）。
- `func-test.sh` 是硬编码 `/tmp/opencode/ngx-naxsi` 树的一次性脚本，依赖
  `test.sh` 先装好并切到 static。

## 发现的问题

- 和 `ngx-geoip2` 一样：同一个安装树里从 dynamic 切到 static 后，旧产物
  `modules/ngx_http_naxsi_module.so` 仍留在 `modules/` 下，没有被清掉。
