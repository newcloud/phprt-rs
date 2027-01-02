# nginx + ModSecurity 使用配置包（share）

本目录是 phprt 的 `nginx` 产品里 `modsecurity` 组件附带的使用材料。
phprt 只把连接器（`ModSecurity-nginx` 1.0.6）和 `libmodsecurity` 3.0.19 编进安装树；
`modsecurity.conf`、OWASP CRS 规则、配置调优、日志与更新都由使用者维护。

目录内容：

```text
share/
├── NOTES.md                  本文件：依据表、用法、场景、实测结果、边界
├── config.env.example        可配置项模板（复制为 config.env 使用）
├── install-crs.sh            安装/升级 CRS 与 modsecurity.conf（官方 Extended Install 流程）
├── deploy.sh                 使用方式示例：渲染指定场景到 $DEST/<场景>/，不自动部署
├── demo.sh                   本地自测：/tmp 下逐场景起 nginx + curl 断言
├── security-regression.sh    CRS 4.32 / 4.25.3 安全回归（X-Filename 尾部字符 / Unicode / PL2 SQLi）
├── php-demo.sh               nginx + ModSecurity + 真实 PHP 后端联合测试（JSON 策略 / 上传 / PHP2Shell 缓解）
├── lua-demo.sh               ModSecurity lua feature + lua-nginx-module 联合自测
├── lua-rule.lua              SecRuleScript 示例脚本（检查 X-Api-Version）
├── nginx-proxy.conf.example  php-demo 用的反代模板
├── modsec-api-json.conf.example   API JSON 策略 + depth/args/body 限制模板
├── modsec-upload-php.conf.example 上传 / PHP2Shell 缓解模板
└── scenarios/
    ├── minimal/              自写规则（不依赖 CRS）
    ├── crs-baseline/         生产基线：反代 + CRS + 静态/healthz 排除 + JSON 审计
    ├── crs-observe/          DetectionOnly 灰度观察
    ├── crs-tuning/           BEFORE 运行时排除 + AFTER 配置时排除
    ├── crs-threshold/        900110 高阈值起步
    ├── crs-pl/               900000 blocking PL + 900001 detection PL 灰度
    ├── crs-sampling/         900400 采样（0/100）
    ├── crs-response/         响应体检查（SecResponseBodyAccess + 900500）
    ├── api-rest/             900200 放宽方法 + 900220 JSON API 策略
    └── crs-plugin/           CRS 4 插件 config/before/after 加载顺序
```

## 1. 强制阅读记录与教程依据表

写任何场景配置前按要求先读官方文档、再读实战教程、最后读本地实际文件；
每一类配置都对应到上表来源，并在场景文件头注释写明来源。以下链接与文件在
2026-12-29 实际打开/读取（CRS 4.32.0、libmodsecurity 3.0.19、ModSecurity-nginx 1.0.6）。

### 1.1 已读来源

**官方文档**

- ModSecurity-nginx README（本地包 `ModSecurity-nginx-1.0.6/README.md`，上游
  <https://github.com/owasp-modsecurity/ModSecurity-nginx>）：指令、`modsecurity off`
  作用域、Range、压缩响应、error_page/内部重定向说明。
- ModSecurity-nginx Security Advisories：
  <https://github.com/owasp-modsecurity/ModSecurity-nginx/security/advisories>
  （2026-12 批：error_page 到 backend、内部重定向、压缩/Range/sendfile、临时文件、SSI 等）。
- modsecurity.org《libModSecurity v3 with NGINX》：
  <https://modsecurity.org/docs/2-installation/2-2-libmodsecurity-v3-nginx/>
- ModSecurity v3 Reference Manual：
  <https://github.com/owasp-modsecurity/ModSecurity/wiki/Reference-Manual-(v3.x)>
- OWASP CRS 官方文档（4.32.0 相关）：
  - Installation：<https://coreruleset.org/docs/1-getting-started/1-1-crs-installation/>
  - Extended Install：<https://coreruleset.org/docs/1-getting-started/1-2-extended_install/>
  - Anomaly Scoring：<https://coreruleset.org/docs/2-how-crs-works/2-1-anomaly_scoring/>
  - Paranoia Levels：<https://coreruleset.org/docs/2-how-crs-works/2-2-paranoia_levels/>
  - False Positives and Tuning：<https://coreruleset.org/docs/2-how-crs-works/2-3-false-positives-and-tuning/>
  - Sampling Mode：<https://coreruleset.org/docs/2-how-crs-works/2-4-sampling_mode/>
  - Plugins：<https://coreruleset.org/docs/4-about-plugins/4-1-plugins/>
  - Engine Integration Options：<https://coreruleset.org/docs/1-getting-started/1-4-engine_integration_options/>

**实战教程（流程参考；与官方冲突以官方和本地实测为准）**

- Netnea Tutorial 8（Christian Folini）：
  <https://www.netnea.com/cms/apache-tutorial-8_handling-false-positives-modsecurity-core-rule-set/>
  （页首注明 CRS3→4 过渡）；Netnea nginx 教程 6 嵌入 ModSecurity：
  <https://www.netnea.com/cms/nginx-tutorial-6_embedding-modsecurity/>
- IDC.Net《Nginx 接入 ModSecurity 与 OWASP CRS：部署、调优与误报处理》：
  <http://idc.net/blog/nginx-modsecurity-crs>
- ShadowPanel：<https://shadowpanel.de/blog/modsecurity-waf-nginx-owasp-crs>
- mkyong：<https://mkyong.com/nginx/nginx-modsecurity-and-owasp-crs>（旧版本，只取踩坑部分）
- WAFWiki：<https://wafwiki.com/tutorials/modsecurity-nginx-crs/>（验收矩阵思路）
- go-ftw：<https://github.com/coreruleset/go-ftw>（`status` / `expect_ids` / `no_expect_ids` 断言思路）
- PlumePHP：<https://plumephp.com/nginx-waf-modsecurity>（有 CRS 3 残留和包名错误，只参考流程）
- 玖的运维手册：<https://ops.jiunotes.top/network/nginx-waf-modsecurity.md>
  （有多处错误，不照抄，见 §1.3）

**本地实际读取的文件**

- CRS 4.32.0（tarball `coreruleset-4.32.0`）：`INSTALL.md`、`crs-setup.conf.example`、
  `rules/*.conf`、`rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf.example`、
  `rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf.example`、`plugins/README.md`、
  `plugins/empty-{config,before,after}.conf`；确认 `rules/*.data` 被规则引用。
- libmodsecurity 3.0.19（tarball `modsecurity-v3.0.19`）：`modsecurity.conf-recommended`
  （`SecRuleEngine DetectionOnly`、`SecRequestBodyAccess On`、`SecResponseBodyAccess On`、
  `SecResponseBodyMimeType`、`SecResponseBodyLimit`、`SecResponseBodyLimitAction`、
  `SecAuditEngine RelevantOnly`、`SecAuditLogRelevantStatus`、`SecAuditLogParts`、
  `SecUnicodeMapFile unicode.mapping 20127` 等默认值）、`unicode.mapping`、
  `src/actions/log.cc` / `src/actions/no_audit_log.cc`（901450 日志行为，见 §4）。
- ModSecurity-nginx 1.0.6：`README.md`、`src/ngx_http_modsecurity_log.c`、
  `src/ngx_http_modsecurity_body_filter.c`。
- 本地编好的 nginx 1.31.11 + ModSecurity 模块树（dynamic）与 `nginx -V`。

### 1.2 依据表（来源 → 指令/变量 → 场景 → 本地验证）

| 来源 | 指令 / 变量 / 要点 | 用到的场景 | 本地验证方式 |
| --- | --- | --- | --- |
| ModSecurity-nginx README | `load_module`、`modsecurity on/off`（http/server/location）、`modsecurity_rules_file` | 全部场景 | 每个场景 `nginx -t` 通过并实际启动 |
| ModSecurity-nginx README | `modsecurity off` 用于静态/健康检查 | crs-baseline 等 CRS 场景 | `/static/app.js`、`/healthz` 带 XSS 参数仍 200 |
| ModSecurity-nginx README | 压缩响应不解压；反代需 `proxy_set_header Accept-Encoding ""` | 所有 CRS 场景 nginx.conf | crs-response 能读到 `RESPONSE_BODY` 并命中 951230 |
| ModSecurity-nginx README | `modsecurity on` 移除 Range；检查响应的上游不转发 Range | CRS 场景 nginx.conf（`Range`/`If-Range` 置空） | 配置模板已写入；未做 Range 行为断言（见 §5） |
| ModSecurity-nginx README / Advisories | error_page、内部重定向、SSI/sendfile 的规则作用域与绕过风险 | NOTES 边界；场景不写自定义 `error_page` | 未逐项复现，仅遵循建议不在 `modsecurity off` 位置做 `error_page` |
| OWASP CRS Extended Install | Include 顺序：`modsecurity.conf` → `crs-setup.conf` → `plugins/*-config.conf` → `plugins/*-before.conf` → `rules/*.conf` → `plugins/*-after.conf`；`rules/` 整体复制（含 `.data`）；`plugins/` 含 `empty-*.conf`；900/999 排除文件去 `.example` | 所有 CRS 场景 main.conf；`install-crs.sh` | demo 检查安装文件齐全、升级保留 900/999 文件、场景 `nginx -t` 通过 |
| OWASP CRS Anomaly Scoring | 949110 入站 / 959100 出站阻塞评估；默认阈值入站 5 / 出站 4；900110 改阈值；阈值 >5 只适合调优期 | crs-baseline、crs-threshold、crs-response | 阈值 100 时 SQLi 200 且有 942100 无 949110；阈值 5 时 403 且含 949110 |
| OWASP CRS Paranoia Levels | 900000 `tx.blocking_paranoia_level`、900001 `tx.detection_paranoia_level`；检测 PL 高于阻塞 PL 只记不计分；CRS 4 不要用 CRS 3 的 `tx.paranoia_level` | crs-pl、所有 setup.conf | `<a href=x>` 在 PL1+detect PL2 下 200 且日志有 941150/941320 无 949110；PL2 下 403 |
| OWASP CRS False Positives and Tuning | 运行时 `ctl:ruleRemoveTargetByTag` 等放 CRS **前**；`SecRuleRemoveById` 等放 CRS **后**；自定义 ID 1–99999；`t:none`；ctl 不支持正则；libmodsecurity v3 的 `RemoveTargetById` 不支持范围 | crs-tuning、minimal、所有 main.conf 位置 | `/editor/save` 的 `content` 放行 200、`/comment` 仍 403；Host=IP 的 920350 消失；自定义规则 1001 生效 |
| OWASP CRS Sampling Mode | 900400 `tx.sampling_percentage`（默认 100；0 全部跳过）；901450 日志 | crs-sampling | sampling=0 时 SQLi 200 且无 942100/949110；100 时 403 且日志含 942100/949110 |
| OWASP CRS Plugins | 插件分 config/before/after 三类；按顺序加载；`empty-*.conf` 占位；可用 `WebAppID`/`Host` 限定 | crs-plugin | 插件 trace 日志为 `config-before-after`，顺序错误规则 10013 不触发 |
| CRS `crs-setup.conf.example` 4.32.0 | 900000/900001/900110/900200/900220/900400/900500/900990 变量名与默认值 | crs-baseline、crs-threshold、crs-pl、crs-sampling、crs-response、api-rest | 各场景实际加载并断言结果（见 §3） |
| `modsecurity.conf-recommended` 3.0.19 | `SecRuleEngine DetectionOnly`、`SecRequestBodyAccess On`、`SecResponseBodyAccess On`、MimeType/Limit/LimitAction、`SecAuditEngine RelevantOnly`、`SecAuditLogRelevantStatus "^(?:5\|4(?!04))"`、`SecAuditLogParts ABIJDEFHZ`、`SecUnicodeMapFile`、`SecTmpDir`/`SecDataDir` | 全部 CRS 场景、minimal（不用 unicode.mapping） | `install-crs.sh` 按 MODE 改 `SecRuleEngine` 并把 unicode.mapping 改绝对路径；场景 main.conf 覆盖 `SecAuditLogFormat JSON`、日志/临时目录 |
| ModSecurity Reference Manual | `SecAuditLogFormat JSON`、`SecAuditEngine/RelevantStatus/Parts/Log`、`SecTmpDir/SecDataDir`、`ctl:*` | 所有 CRS 场景 | 审计日志按 JSON lines 解析并取到 `ruleId`（942100/951230） |
| CRS Engine Integration Options | ModSecurity v3 对 CRS 单测有 2–4% 不通过，能力/性能弱于 Apache+ModSecurity v2 | NOTES 边界 | 未跑 go-ftw 全量单测（见 §5） |
| Netnea Tutorial 8 | 高阈值起步 → 按异常分数定位 → 逐步降阈值；`modsec-rulereport.rb` | crs-threshold | 阈值 100/5 两档行为对比 |
| IDC.Net 中文教程 | CRS 4 Include 顺序、BEFORE/AFTER 放置、JSON 审计聚合、上线流程 | crs-baseline、crs-tuning | 同对应官方条目；demo 用 python3 解析 JSON lines |
| ShadowPanel | DetectionOnly → 调优 → On；请求体限制与 nginx 对齐；审计日志轮转 | crs-observe、NOTES | DetectionOnly 下攻击 200 但日志有规则 ID；MODE 可配置 |
| mkyong | `unicode.mapping` 找不到、`load_module` 必须在 `events` 前 | minimal / 全部 nginx.conf、install-crs.sh | unicode.mapping 用绝对路径；模板 `load_module` 在顶层 |
| WAFWiki / go-ftw | 验收矩阵（干净请求 200、攻击 403）、`expect_ids` / `no_expect_ids` | crs-baseline 等全部场景 | demo.sh 逐项断言状态码与 error.log 中规则 ID 有无 |

### 1.3 教程/文档里已核实不能照抄的写法

- `modsecurity_config` 指令不存在：本地 `nginx -t` 报
  `unknown directive "modsecurity_config"`（玖的运维手册有误；连接器只有
  `modsecurity_rules_file` / `modsecurity_rules` / `modsecurity_rules_remote` /
  `modsecurity_transaction_id` / `modsecurity_use_error_log` /
  `modsecurity_early_hints`）。
- `SecRuleUpdateTargetById 941100 "!ARGS:/admin/post/content"` 无效：
  `!ARGS:/regex/` 匹配的是**参数名**不是 URI 或参数值；按 URI 排除应用运行时
  `ctl:ruleRemoveTargetById=941100;ARGS:content`（crs-tuning 的 before.conf 用
  `ctl:ruleRemoveTargetByTag=attack-xss;ARGS:content` 并实测生效）。
- 把 CRS 的 `include rules/*.conf` 直接写进 nginx 配置无效：CRS 是 SecLang，要经
  `modsecurity_rules_file` 加载。
- libmodsecurity 不支持 `IncludeOptional`，必须用 `Include`（官方 nginx 示例是
  Apache 语法 `IncludeOptional`，不能照抄）。
- PlumePHP 的 `tx.paranoia_level` 是 CRS 3 写法，CRS 4 用
  `tx.blocking_paranoia_level` / `tx.detection_paranoia_level`；
  `nginx-module-modsecurity` 包名也不对（Debian 实际是 `libnginx-mod-http-modsecurity`）。

## 2. 使用方式

`config.env.example` 是全部可配置项（`DEST`、`PORT`、`BACKEND_PORT`、`SERVER_NAME`、
`UPSTREAM`、`ROOT`、`MODE`、`PL`、`DETECTION_PL`、`INBOUND_THRESHOLD`、
`OUTBOUND_THRESHOLD`、`SAMPLING_PERCENTAGE`、`SKIP_RESPONSE_ANALYSIS`、`AUDIT_LOG`、
`ERROR_LOG`、`TMP_DIR`、`CRS_DIR`）。模板里用 `@KEY@` 占位。

```sh
cd share
cp config.env.example config.env
$EDITOR config.env

# 1) 首次安装/升级 CRS 与 modsecurity.conf（MS_SRC 指向解压后的 libmodsecurity 源码；
#    离线环境用 CRS_SRC 指向解压后的 CRS 目录）
DEST=/etc/nginx/modsecurity MODE=DetectionOnly \
  MS_SRC=/path/to/modsecurity-v3.0.19 CRS_SRC=/path/to/coreruleset-4.32.0 \
  sh ./install-crs.sh

# 2) 按 config.env 渲染一个场景到 $DEST/<场景>/
sh ./deploy.sh crs-baseline config.env

# 3) 手动检查、再按自己的发布流程 reload（deploy.sh 不自动 reload）
nginx -t -c "$DEST/crs-baseline/nginx.conf"
nginx -s reload
```

`deploy.sh` 是使用方式示例：只替换占位符、复制到 `$DEST/<场景>/`、打印上面这些标准
命令。它不执行 `install-crs.sh`、不测试配置、不 reload/管理服务，也不覆盖已有排除文件。

生产注意：

- 场景 `nginx.conf` 含本机测试后端 server，生产只保留前端 `server` 块，把
  `proxy_pass http://@UPSTREAM@:@BACKEND_PORT@` 换成真实上游并删除测试后端。
- `load_module modules/ngx_http_modsecurity_module.so;` 相对 nginx prefix；按你的安装
  位置调整，`static` 编译进 nginx 本体时删掉该行。
- `TMP_DIR`、`AUDIT_LOG`/`ERROR_LOG` 所在目录、`ROOT` 需要预先存在且可写/可读。
- `install-crs.sh` 按官方 Extended Install 复制 `rules/`（含 `.data`）、`plugins/`
  （含 `empty-*.conf`）、首次生成 `crs-setup.conf`、把 900/999 排除文件从 `.example`
  改名为 `.conf`；升级时保留已有 900/999 排除文件、`crs/plugins/` 下非 CRS 自带插件
  文件和已有 `crs-setup.conf`（新版本默认值需手动合并 `crs-setup.conf.example`）。
  `MODE` 决定 `modsecurity.conf` 的 `SecRuleEngine`，并把 `SecUnicodeMapFile` 改成绝对路径。

## 3. 场景索引

| 场景 | 内容 | 断言（demo.sh 实测） |
| --- | --- | --- |
| minimal | 自写规则，不依赖 CRS / unicode.mapping；`SecRule ARGS "@rx attack"` → 403 | `/` 200；`/?q=attack` 403；日志含 `[id "1001"]` |
| crs-baseline | 生产基线：完整 CRS Include 顺序、静态与 `/healthz` `modsecurity off`、`Accept-Encoding ""`、JSON 审计（RelevantOnly / RelevantStatus / Parts / Format）；`MODE`/`PL`/阈值均来自 `config.env`（默认 `MODE=DetectionOnly`，demo 以 `MODE=On` 验证拦截） | 正常 200；SQLi/XSS/LFI/POST SQLi/sqlmap UA 403；默认 PUT 403(911100)；静态与 healthz 带攻击参数仍 200；Host=IP 命中 920350；error.log 有 942100/949110；审计日志是合法 JSON lines 且含 ruleId 942100 |
| crs-observe | `MODE=DetectionOnly` 灰度观察 | 正常请求 200 且无 942100/949110；SQLi 200 但日志有 942100/949110 |
| crs-tuning | BEFORE 运行时排除（`ctl:ruleRemoveTargetByTag=attack-xss;ARGS:content` 限定 `/editor/save`）+ AFTER 配置时排除（`SecRuleRemoveById 920350`） | `/editor/save` 的 XSS 载荷 200；`/comment` 同载荷 403；Host=IP 无 920350；SQLi 仍 403 |
| crs-threshold | 900110 阈值可配（100 起步 / 5 正式） | 100：SQLi 200、日志有 942100 无 949110；5：403、有 949110 |
| crs-pl | 900000 blocking PL + 900001 detection PL | PL1+detect PL2：`/?q=%3Ca%20href%3Dx%3E` 200、日志有 941150/941320 无 949110；PL2：403、有 949110 |
| crs-sampling | 900400 sampling=0/100 | 0：SQLi 200 且无 942100/949110；100：403 且有 942100/949110（901450 日志行为见 §4） |
| crs-response | `SecResponseBodyAccess On` + MimeType/Limit/LimitAction；900500 可配 | skip=0：`/leak` 被出站规则 951230/959100 命中，响应被截断（curl rc=52，客户端收不到泄露体），审计有 951230；skip=1：`/leak` 200 且含 SQL 报错文本，无 951230 |
| api-rest | 900200 放开 PUT/PATCH/DELETE；900220 只允许 `application/json`；JSON body 检查 | 合法 PUT/PATCH/DELETE/GET 200；JSON 内 SQLi 403 且有 942100；`text/plain` 403 且有 920420 |
| crs-plugin | 场景插件 `plugins/demo-{config,before,after}.conf` 与 CRS 自带 `empty-*.conf` 按 config→before→rules→after 加载 | 正常 200；error.log 含 `plugin order ok: config-before-after`，无 `plugin order broken` |

可配置性已在 demo 中实测：不同场景/运行使用不同 `PORT`（后端为 `PORT+200`）、同一
`crs-baseline` 场景覆盖 `MODE=DetectionOnly` 后 SQLi 由 403 变 200 且仍有日志、
`INBOUND_THRESHOLD=100/5`、`PL`/`DETECTION_PL`、`SAMPLING_PERCENTAGE`、`SKIP_RESPONSE_ANALYSIS`
逐个切换生效。

## 4. 本地实测结果与已知行为

**测试环境（2026-12-29，全部在 `/tmp/opencode` 下）**：

- nginx 1.31.11 + `ngx_http_modsecurity_module.so`（ModSecurity-nginx 1.0.6，
  libmodsecurity 3.0.19 dynamic 模块）
- OWASP CRS 4.32.0（`crs-setup.conf.example`、`rules/`、`plugins/`）
- libmodsecurity 3.0.19 的 `modsecurity.conf-recommended` 与 `unicode.mapping`

**结果**：`demo.sh` 共 94 项断言全部 PASS（0 FAIL），覆盖 §3 全部场景、`install-crs.sh`
安装检查与升级保留排除文件/自定义插件/crs-setup.conf、以及可配置项切换。场景配置全部通过真实 `nginx -t` 并
实际启动后用 curl 验证。没有写 `tests/ci/history/` 记录。

复现：

```sh
NGINX_TREE=/tmp/opencode/nginx-modsec-test/.phprt/nginx-1.31.11 \
MS_SRC=/tmp/opencode/ms-intro/modsecurity-v3.0.19 \
CRS_SRC=/tmp/opencode/crs/coreruleset-4.32.0 \
bash demo.sh
```

**实测发现但与 CRS 文档/直觉不同的行为（不弱化）**：

1. **crs-sampling 在 libmodsecurity 3.0.19 下看不到 901450 日志**。
   CRS `REQUEST-901-INITIALIZATION.conf` 的 901450 规则带
   `pass,log,noauditlog`；libmodsecurity 3.0.19 的 `no_audit_log.cc:29-32` 会设置
   `ruleMessage.m_saveMessage=false`（`log.cc:31-33` 再置 true，按规则动作顺序被
   `noauditlog` 覆盖），导致 901450 的 msg 既不写 error.log 也不写 audit log
   （实测 `sampling_percentage=0` 时 error.log/audit.log 均无 901450）。
   因此 `demo.sh` 对 crs-sampling 的断言改为可观察行为：0% 时 SQLi 返回 200 且无
   CRS 检测日志/949110；100% 时 403 且有 942100/949110。该差异原因已从源码核对。
2. **crs-response 出站拦截表现为截断连接，不是返回 403 页面**。
   phase 4 规则命中时响应头已发出（ModSecurity-nginx README 明确 phase 4 只能截断
   响应）；实测客户端 curl 退出码 52（Empty reply）、HTTP 状态 000，泄露响应体没有
   到达客户端；error.log 有 951230/959100，JSON 审计记录里 `response.http_code` 为 403
   且含 951230。crs-response 场景按此实际行为断言。
3. **Host 为 IP 会命中 920350**：crs-baseline 用 Host=IP 请求时日志出现 920350（正常
   分数不足仍 200）；crs-tuning 的 AFTER `SecRuleRemoveById 920350` 后该 ID 消失。
4. **`ctl:ruleRemoveTargetByTag` 只对指定路径+参数生效**：crs-tuning 放行
   `/editor/save` 的 `content` 后，`/comment` 同一 `<script>` 载荷仍 403；不要改成
   `!ARGS:/path/` 那种无效写法。

## 5. 未测项与边界

- 未测 nginx 1.29 / 1.30（只在 1.31.11 上实际编译并跑本配置包）。
- 未测 `--static` 编译的模块（场景按 dynamic 写 `load_module`）。
- 未做 HTTPS/HTTP2/HTTP3、`gzip_static`/预压缩响应、`error_page` 自定义错误页、
  `try_files`/内部重定向、SSI、Range 请求行为、文件上传/大请求体、多 worker、
  日志轮转与真实生产上游的端到端测试；仅按官方文档/Advisories 在 NOTES 中提示边界。
- 未用 go-ftw 跑 CRS 官方全量回归（文档称 ModSecurity v3 对 CRS 单测有 2–4% 不通过）。
- 901450 日志问题见 §4，属于 libmodsecurity 3.0.19 行为，未改上游源码。
- `demo.sh` 的审计 JSON 断言依赖 `python3`；`/tmp` 路径可用 `WORK` 覆盖，端口基址
  `HTTP_PORT`（默认 19000，每次 +10）可用环境变量覆盖。
- `docs/manual/NGINX.md` §6：本目录用法入口就是本文件和 `config.env.example`。

## 6. 与 `docs/manual/NGINX.md` 的关系

`docs/manual/NGINX.md` §6 只说明 phprt 编出的模块产物和 feature；CRS 配置、场景模板、
自测脚本都在本目录，使用入口是 `config.env.example` + `deploy.sh`，不要改 phprt 代码。

## 7. 安全回归与 PHP 联合测试（2026-12-29 追加）

新增两份独立脚本（不改变原 `demo.sh` 的 94 项断言）：

- `security-regression.sh`：需要 `NGINX_TREE`（带 modsecurity 的树）、`MS_SRC`、
  `CRS_SRC`；脚本会调用 `install-crs.sh` 生成临时 `DEST`，检查 CRS 版本 ≥ 4.32.0
  或 4.25.3 LTS，并回归 CRS 4.32 公告中的可稳定复现项：
  - PL1：`X-Filename: shell.php\`、`X-Filename: shell.php::$DATA`、multipart
    `shell.php::$DATA` → 403 且审计含 `933110`；`/%E2%80%A8x` → 403 且含 `921290`；
  - PL2：`/?a=1'%20or%201=1--&b=a=b` → 403 且审计含 `942133/942134`；
  - 实测 dynamic 树 `PASS=10 FAIL=0`。
  - 注意：CRS 4.32 的 8 个 PCRE match-limit/ReDoS 回归影响 libmodsecurity3；脚本
    没有构造超大 padding 负载，生产配置应在 CRS 之后加兜底规则
    `SecRule TX:MSC_PCRE_LIMITS_EXCEEDED "!@streq 0" "id:9999005,phase:2,t:none,log,deny,status:403"`。
- `php-demo.sh`：需要 `NGINX_TREE`、`MS_SRC`、`CRS_SRC`、`PHP_BIN`；用 PHP 内置
  server 作为后端并记录到达的请求 URI，验证：
  - `modsec-api-json.conf.example`：合法 JSON → 200 且到达 PHP；JSON 内 SQLi → 403
    （`942100/949110`）；`text/plain` / 缺 Content-Type → 415；40 层嵌套 JSON →
    400（`200002`）；30 个 JSON 参数 → 400（`200002`）；16KB body → 403；
    被拒请求均未到达 PHP；
  - `modsec-upload-php.conf.example`：合法 multipart → 200 且到达 PHP；`shell.php`、
    `X-Filename: shell.php\`、`shell.php::$DATA` → 403（`933110`）；`/no-upload`
    的 multipart → 403（`30020`）；`PHPSESSID` + `PHP_SESSION_UPLOAD_PROGRESS` →
    403（`30021`）；70KB 上传 → 403；被拒请求均未到达 PHP；
  - 实测 dynamic 树 `PASS=36 FAIL=0`（PHP 8.5.14，启动时带
    `session.upload_progress.enabled=0`）。
- 实测中确认的 ModSecurity v3 与 Coraza 差异（写入相应配置注释与脚本断言）：
  1. ModSecurity v3 **不支持** `SecRequestBodyInMemoryLimit`（解析时报错）；Coraza 支持
     且要求 `InMemoryLimit <= Limit`；
  2. `SecRequestBodyLimitAction Reject`：本机 libmodsecurity 3.0.19 返回 **403**；
     Coraza 返回 **413**；
  3. JSON 参数数超限（`SecArgumentsLimit 20`）：ModSecurity 的 JSON 解析器置
     `REQBODY_ERROR`，由推荐规则 200002 返回 400；Coraza 该用例由 200005 返回 400；
  4. 审计 JSON 结构不同：ModSecurity 的消息在 `transaction.messages[].details.ruleId`，
     Coraza 在顶层 `messages[].error_message`；脚本的 `audit_has` 同时兼容两者；
  5. CRS 4.32 的 8 个 match-limit/ReDoS 绕过对 ModSecurity（PCRE2）适用、对 Coraza
     （RE2 线性时间）不适用——这是新项目优先推荐 Coraza 的主要安全原因之一。
- PHP2Shell（CVE-2026-109618 / CVE-2026-109619）说明：上传场景规则只是补丁窗口内的
  边缘缓解；完整修复必须升级 PHP（8.5.12 / 8.4.27 / 8.3.36 / 8.2.35 或更高），并配
  `session.upload_progress.enabled=0`、PHP 8.5 `fatal_error_backtraces=0`、FPM
  `pm.max_requests=1`、请求体/超时/限速。`php-demo.sh` 不用漏洞版本 PHP 执行利用代码。


## 8. Lua feature 与 lua-nginx-module 联合（2027-01-02 追加）

`libmodsecurity` 的 `lua` feature 默认关闭（见 `packages/dep/libmodsecurity/share/NOTES.md`）。
显式打开并与 `lua-nginx-module` 同装：

```bash
phprt install nginx@1.31 --component lua-nginx-module \
  --component 'modsecurity=dep:libmodsecurity[maxmind,ssdeep,lmdb,lua,curl,libxml2]'
```

- `ngx_http_modsecurity_module.so`、`libmodsecurity.so.3` 和
  `ngx_http_lua_module.so` 的 `DT_NEEDED` 都有 `libluajit-5.1.so.2`，均解析到产品树
  `lib/phprt`；两个模块共用同一个 LuaJIT 动态库。
- 规则用 `SecRuleScript <脚本.lua> "id:...,phase:1,deny,status:403,log"`：`main()`
  返回非空字符串触发规则动作，返回 `nil` 放行；脚本里可用 `m.getvar()` / `m.setvar()`。
- 实测（nginx 1.31.11，dynamic，隐藏 `.phprt/opt/luajit-*` 后运行 `sbin/nginx`）：
  `/ping` 200；`/lua`（`require("ngx.re")` + `re.split` + `ngx.re.match`）200 输出
  `lua-ok-3-a+b+c`；`/lua?q=attack` 被 `SecRule ARGS "@rx attack"` 拦成 403；
  带 `X-Api-Version: 1` 被 `SecRuleScript` Lua 脚本拦成 403；带 `X-Api-Version: 2`
  仍 200 且 Lua 输出正常。
- 自测脚本：`NGINX_TREE=<装好两个组件的树> bash lua-demo.sh`（要求 dynamic 模块）。
- **`--static` 联合（nginx 1.31.11）**：同一组组件加 `--static` 19 个节点 rc=0，两个模块
  都编进本体（`nginx -V` 有两个 `--add-module`，无 `modules/`），`ldd sbin/nginx` 只
  有 libm / libstdc++ / libgcc_s / libc；隐藏 `opt/luajit-*` 后 `/ping` 200、`/lua`
  200 输出 `lua-ok-3-a+b+c`、`/lua?q=attack` 403、`SecRuleScript` v1 403 / v2 200。
- 边界：本次只测 dynamic 的 lua-demo.sh、static 为手动同配置验证；nginx 1.29/1.30
  联测未做；Lua 脚本需要文件路径可读（`SecRuleScript` 指向 `${HERE}/lua-rule.lua`
  或部署时自己的路径）。
