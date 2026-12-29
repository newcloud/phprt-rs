# ModSecurity 使用边界与常见坑

- **规则文件 phprt 不装**。`modsecurity.conf`、OWASP CRS 和 `unicode.mapping`
  都由使用者维护，phprt 只把连接器和 `libmodsecurity` 引擎编进安装树。
  `modsecurity.conf-recommended` 与 `unicode.mapping` 在 libmodsecurity 源码包
  （`modsecurity-v3.0.19`）根目录里；CRS 见 `install-crs.sh` 模板。
- **`unicode.mapping` 找不到会直接失败**。上游 `modsecurity.conf-recommended` 有
  `SecUnicodeMapFile unicode.mapping 20127`；不把 `unicode.mapping` 放到 nginx 启动
  目录或改成绝对路径，`nginx -t` 报
  `Failed to locate the unicode map file from: unicode.mapping`。
- **推荐配置默认不拦**。`modsecurity.conf-recommended` 的 `SecRuleEngine` 是
  `DetectionOnly`（只记日志）；要拦截改成 `SecRuleEngine On`（见 `crs.conf.example`）。
- **默认 feature**。nginx bundle 默认开 `ssdeep` / `lmdb` / `maxmind` / `curl` /
  `libxml2`，`lua` 保持 opt-in（参考 Fedora 43 打包）；要关某个写
  `--component 'modsecurity=dep:libmodsecurity[-curl,-ssdeep]'`。feature 与能力对照
  见 `docs/manual/NGINX.md` 第 6 节。
- **static 与 dynamic 的配置差别**。默认 `dynamic` 要 `load_module`；`--static`
  时模块编进 nginx 本体，不需要 `load_module`，`modules/` 下也没有 `.so`。
- **日志在 error_log**。命中拒绝规则的日志写到 `error_log`，要 `error_log ...
  info;`（或更高级别）才看得到；审计日志另由 `SecAuditEngine` / `SecAuditLog`
  控制，phprt 不配。
- **CRS 的 `rules/` 目录要整体拷**。规则 `.conf` 会引用同目录的 `.data` 文件
  （`lfi-os-files.data`、`scanners-user-agents.data` 等），只拷 `*.conf` 时
  `nginx -t` 报 `Failed to open file: 'lfi-os-files.data'`。`install-crs.sh`
  是拷整个 `rules` 目录的。
- **CRS 实测范围**。用 CRS 4.32.0 + `modsecurity.conf-recommended` 实测：正常请求
  200，SQLi / XSS / LFI / POST SQLi / `-A sqlmap` 均 403；更细的规则调优（paranoia
  level、排除规则、SecAudit 配置）由使用者按业务维护。
- **上游 1.29 / 1.30 没实测**。接入只在 nginx 1.31.11 上做了真实编译和烟测；
  1.29 / 1.30 只跑过 `plan`。
- **phprt 的边界**。它只编模块和引擎库；规则、配置、CRS 更新、审计日志目录、
  `SecRemoteRules` 远端规则源都由使用者维护。
