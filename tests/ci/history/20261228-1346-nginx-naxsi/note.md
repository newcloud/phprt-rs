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

## 未测项

- 1.29 / 1.30 只跑了 `plan`，没有真实编译。
- 没有测试 `LibInjectionSql` / `LibInjectionXss` 指令、`LearningMode`、随包
  `naxsi_rules/whitelists` 和 `nxapi`/`nxtool`。
- 没有测 `libinjection` 的 static 变体（默认 shared）。

## 发现的问题

- 和 `ngx-geoip2` 一样：同一个安装树里从 dynamic 切到 static 后，旧产物
  `modules/ngx_http_naxsi_module.so` 仍留在 `modules/` 下，没有被清掉。
