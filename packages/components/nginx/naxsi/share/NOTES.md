# 使用边界与常见坑

- **规则文件 phprt 不装**。`naxsi_core.rules`、站点白名单、`naxsi_rules/` 里的
  现成规则集（`blocking`、`crs`、`whitelists`）都由使用者维护；`naxsi_core.rules`
  从 naxsi 源码包的 `naxsi_rules/` 目录取出，放到 `include` 指向的路径。
- **不加载规则会被全拦**。location 里 `SecRulesEnabled` 但一个 `MainRule` 都没有时，
  naxsi 按内部规则 `id:19`（no generic rules）拦掉所有请求。
- **白名单别碰 1–20**。`id:1..20` 是内部规则（17 = `libinjection_sql`、
  18 = `libinjection_xss`、19 = no generic rules）；把它们写进 `wl:` 会关掉内置检测。
- **`BLOCK` 在 `LearningMode` 下不拦**。学习模式只记录不拦截，日志里是
  `NAXSI_FMT ... config=learning ...`；上线前用 `nxapi` / `nxtool` 把日志转成白名单。
- **日志在 error_log**。`NAXSI_FMT` 写到 `error_log`（不是 access_log），
  `error_log ... info;` 才能看到。
- **libinjection 是可选的**。`LibInjectionSql` / `LibInjectionXss` 默认关，开了之后
  命中会加 `$LIBINJECTION_SQL` / `$LIBINJECTION_XSS` 分数，要配对应的 `CheckRule`；
  不做 `CheckRule` 的话分数不会触发动作。
- **上游 1.29 / 1.30 没实测**。接入只在 nginx 1.31.11 上做了真实编译和烟测；
  1.29 / 1.30 只跑过 `plan`。
- **phprt 的边界**。只负责把模块编进安装树（`modules/ngx_http_naxsi_module.so`
  或 `--add-module`）；规则、配置、更新都由使用者维护。
