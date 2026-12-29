# nginx + ModSecurity 使用配置包（share）方案

状态：已完成（2026-12-29，落地 commit `b5478e9`）。现行行为见 `packages/components/nginx/modsecurity/share/NOTES.md` 与 `docs/manual/NGINX.md` §6。

本文把 `packages/components/nginx/modsecurity/share/` 从零散示例改成按教程编写的
可配置、多场景、经过本地真实 nginx 测试的配置包。实施前必须完成第 0 步强制阅读。

## 1. 目标与边界

- `share/` 只放使用材料：`NOTES.md`、`config.env.example`、`install-crs.sh`、
  `deploy.sh`、`demo.sh`、`scenarios/`。
- 每个场景都可配置：模板写 `@KEY@` 占位符，由 `config.env` 渲染。
- `deploy.sh` 是**使用方式示例**：读配置、渲染模板、打印标准命令；不做自动部署，
  不 reload、不管理服务、不覆盖已有排除文件。
- 测试只在 `/tmp` 下跑，结果写入 `NOTES.md`；不在 `tests/ci/history/` 留记录。
- 旧 `share/nginx.conf.example`、`share/crs.conf.example`、
  `share/modsecurity-rules.example.conf` 删除，内容拆进场景。
- 改完后同步 `docs/manual/NGINX.md` §6 对 `share/` 的说明；plan 落地后本文移到
  `docs/history/completed/`。

## 2. 第 0 步：强制阅读（未完成不得写场景文件）

写任何场景配置前必须按顺序完成以下阅读，并在 `share/NOTES.md` 开头产出
「教程依据表」：

```
来源（URL/章节） → 指令/变量 → 用到的场景 → 本地验证方式
```

### A. 官方文档（最高优先）

| 要读的 | 重点 | 结论用途 |
| --- | --- | --- |
| ModSecurity-nginx README | Usage 全部指令：`modsecurity_rules_file` / `modsecurity_rules` / `modsecurity_rules_remote` / `modsecurity_transaction_id`；`modsecurity off` 与 subrequest/SSI；`error_page`、内部重定向、`try_files` 规则作用域；Range 移除；压缩响应不解压 | 指令放置层级；反代必须 `proxy_set_header Accept-Encoding ""`；静态/healthz `modsecurity off` |
| ModSecurity-nginx Security Advisories | 2026-12 公告：`error_page` 到 backend、内部重定向、压缩响应、Range、临时文件、SSI/sendfile | NOTES 已知坑/边界；`crs-baseline` 不留可见绕过写法 |
| modsecurity.org `libModSecurity v3 with NGINX` | 安装编译、指令、phase 运行时机、`Include` 不支持 `IncludeOptional` | nginx 侧骨架 |
| ModSecurity Reference Manual（用到哪条查哪条） | `SecRuleEngine`、`SecRequestBodyAccess/Limit/LimitAction`、`SecResponseBodyAccess/MimeType/Limit/LimitAction`、`SecAuditEngine/RelevantStatus/Parts/Format/Log`、`SecTmpDir/SecDataDir`、`SecUnicodeMapFile`、`SecCollectionTimeout`、`SecRuleRemoveById`、`SecRuleUpdateTargetById`、`ctl:ruleRemoveTargetById`、`SecWebAppId` | 每个指令的语义与默认值 |
| OWASP CRS Installation / Extended Install | Include 顺序：modsecurity.conf → crs-setup.conf → plugins/*-config.conf → plugins/*-before.conf → rules/*.conf → plugins/*-after.conf；去 `.example`；plugins 的 `empty-*.conf`；nginx 用 `modsecurity_rules_file` | `install-crs.sh` 与各场景 `main.conf` |
| CRS Anomaly Scoring | 949110 入站、959 出站；默认阈值 5/4；900100 严重度、900110 阈值、900120 early blocking、阈值 >5 仅临时 | `crs-baseline`、`crs-threshold`、`crs-response` |
| CRS Paranoia Levels | 900000 `blocking_paranoia_level`、900001 `detection_paranoia_level`、900115 reporting_level；检测 PL 高于阻塞 PL 只记不计分 | `crs-pl` |
| CRS False Positives and Tuning | 运行时 `ctl:` 放 CRS 前；配置时 `SecRuleRemoveById`/`SecRuleUpdateTargetById` 放 CRS 后；自定义 ID 1–99999；`t:none`；ctl 不支持正则；不改 CRS 原文件 | `crs-tuning` |
| CRS Sampling Mode | 900400 `sampling_percentage`；绕过请求 901450 日志；0 = 全绕过回滚 | `crs-sampling` |
| CRS Plugins | config/before/after 加载顺序、`empty-*.conf`、按 `WebAppID`/`Host` 限定 | `crs-plugin` |
| CRS Engine Integration Options | ModSecurity v3 对 CRS 单测 2–4% 不通过 | NOTES 已知限制 |
| CRS `crs-setup.conf.example`（4.32.0 实读） | 900000/900001/900100/900110/900115/900120/900130/900200–900350/900400/900950/900500/900990 | 场景覆盖项只来自实际文件；900990 保留 |

### B. 实战教程（官方之后，作流程参考）

| 要读的 | 要点 |
| --- | --- |
| Netnea Tutorial 8 | 高阈值起步 → 按分数定位 → 逐轮降阈值；`modsec-rulereport.rb`；页首 CRS3→4 提示 |
| IDC.Net 中文教程 | CRS 4 Include 顺序、排除放置、JSON 审计 `jq` 聚合、上线清单 |
| ShadowPanel | DetectionOnly → 调优 → On；body limit 对齐、审计日志轮转 |
| mkyong | `unicode.mapping`、`load_module` 位置、binary incompatible；只取踩坑部分 |
| WAFWiki + lab 矩阵 | 验收清单：干净请求 200、受控攻击 403 |
| go-ftw README | 断言设计：`status`、`expect_ids`、`no_expect_ids` |

### C. 本地实读

- CRS 4.32.0：`crs-setup.conf.example`、`rules/REQUEST-949-BLOCKING-EVALUATION.conf`、
  `rules/RESPONSE-959-BLOCKING-EVALUATION.conf`、`rules/RESPONSE-950..954`、
  `rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf.example`、
  `rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf.example`、`plugins/` 全部。
- libmodsecurity 3.0.19：`modsecurity.conf-recommended`、`unicode.mapping`、JSON 审计结构。
- 本地 nginx 1.31.11 + 连接器 1.0.6：`nginx -V`、可用指令、error.log 实际格式。

### D. 已本地核实的教程错误（不照抄）

- `modsecurity_config` 是未知指令（`nginx -t` 报 `unknown directive`）。
- `SecRuleUpdateTargetById 941100 "!ARGS:/admin/post/content"` 无效（regex 匹配变量名）；
  应使用 `ctl:ruleRemoveTargetById=941100;ARGS:content`。
- 玖的运维手册文章上述两处均错；PlumePHP 有 CRS 3 的 `tx.paranoia_level` 与错误包名。

## 3. 场景（9 个 + 1 个插件示例）

每个场景一个目录，含完整独立 `nginx.conf.example`（带本机后端 server）与 `main.conf.example`
（或场景专属排除/覆盖文件）；文件头注释写依据来源。

1. **minimal**：自写规则最小可用，不依赖 CRS / `unicode.mapping`。
   断言 `/` 200、`/?q=attack` 403。
2. **crs-baseline**：生产基线。反代后端、`SecRuleEngine On`、完整 Include 顺序、
   静态资源/healthz `modsecurity off`、`Accept-Encoding ""`、JSON 审计
   （`RelevantOnly`、`RelevantStatus "^(?:5|4(?!04))"`、`Parts ABIJDEFHZ`）。
   断言：正常 200；SQLi/XSS/LFI/POST SQLi/sqlmap UA 403；静态与 healthz 200；
   error.log 含 949110；审计日志是合法 JSON 且含规则 ID。
3. **crs-observe**：DetectionOnly 灰度。同样攻击 200，但日志/审计有规则 ID。
4. **crs-tuning**：BEFORE 运行时排除（`ctl:ruleRemoveTargetByTag=attack-xss` 限定
   ARGS:content 与路径）+ AFTER 配置时排除（`SecRuleRemoveById 920350`）。
   断言：`/editor/save` 放行 200，`/comment` 仍 403，920350 消失。
5. **crs-threshold**：900110 高阈值起步。阈值 100 时攻击 200 但日志有检测规则；
   阈值 5 时 403 且 949110。
6. **crs-pl**：900000 blocking PL1 + 900001 detection PL2 灰度；PL2 专属 payload
   在阻塞 PL1 下 200 但日志有 PL2 规则，改 blocking PL2 后 403。
7. **crs-sampling**：900400 `sampling_percentage=0` → 攻击 200 且日志 901450；
   100 → 403。
8. **crs-response**：`SecResponseBodyAccess On` + MIME/Limit/LimitAction +
   响应体泄露规则；命中 403。另展示 900500 `crs_skip_response_analysis=1`。
9. **api-rest**：900200 放开 PUT/PATCH/DELETE；JSON body 注入 403；Content-Type 策略。
10. **crs-plugin**：本地插件 `demo-{config,before,after}.conf` 验证 config → before →
    rules → after 顺序与 `empty-*.conf` 占位；NOTES 说明换官方排除插件。

## 4. 可配置方式

`config.env.example`：

```
DEST, PORT, BACKEND_PORT, SERVER_NAME, UPSTREAM, ROOT, MODE, PL, DETECTION_PL,
INBOUND_THRESHOLD, OUTBOUND_THRESHOLD, SAMPLING_PERCENTAGE, AUDIT_LOG, ERROR_LOG,
TMP_DIR, CRS_DIR
```

- `deploy.sh <scenario> [config.env]`：`sed` 渲染 `@KEY@` 到 `$DEST/<scenario>/`；
  打印/执行标准命令（`install-crs.sh`、`nginx -t`、`nginx -s reload` 提示），不自动 reload。
- `install-crs.sh` 按 Extended Install：`crs-setup.conf.example` → `crs-setup.conf`；
  整个 `rules/`、`plugins/`（含 `empty-*.conf`）；900/999 排除文件去 `.example`
  （已存在保留）；拷 `modsecurity.conf-recommended` 与 `unicode.mapping`；`MODE` 控制
  `SecRuleEngine`。
- 生产使用：复制 `config.env.example` 为 `config.env`，改路径/端口/上游，跑 `deploy.sh`，
  按打印命令并入 `/etc/nginx/nginx.conf`。

## 5. 文件改动

- 删除：`share/nginx.conf.example`、`share/crs.conf.example`、
  `share/modsecurity-rules.example.conf`。
- 重写：`share/NOTES.md`（教程依据表、场景索引、实测结果、未测项）、
  `share/install-crs.sh`。
- 新增：`share/config.env.example`、`share/deploy.sh`、`share/demo.sh`、
  `share/scenarios/*`。

## 6. 测试

- 只在 `/tmp`：准备 CRS 4.32.0、libmodsecurity 3.0.19 源码、已编好的 nginx 1.31.11 +
  ModSecurity 模块树，`demo.sh` 逐场景渲染、启动 nginx + 本机后端、curl 断言、
  检查 error.log/审计日志、停 nginx。
- 额外验证可配置：换 `PORT`、`MODE=DetectionOnly`、`INBOUND_THRESHOLD`。
- 结果写进 `share/NOTES.md`，不写 `tests/ci/history/`。
