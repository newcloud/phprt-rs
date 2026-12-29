# nginx + Coraza 使用示例与 demo（share）

本目录是 phprt 的 `nginx` 产品里 `coraza` 组件附带的使用材料。
phprt 只把连接器（`coraza-nginx` 0.23.0）和 `libcoraza` 1.9.0 编进安装树；
`coraza.conf-recommended`、OWASP CRS 规则、`crs-setup.conf`、审计/数据目录和配置都由
使用者维护。

目录内容：

```text
share/
├── NOTES.md                  本文件：依据表、用法、场景、实测结果、边界
├── nginx.conf.example        最小 nginx + Coraza 配置模板（@...@ 占位符）
├── coraza.conf.example       最小自写规则（coraza_rules_file 用）
├── coraza-crs.conf.example   coraza.conf-recommended + CRS 加载顺序模板
└── demo.sh                   本地 /tmp 自测：渲染模板、起真实 nginx、curl 断言
```

## 1. 阅读记录与依据表

写本目录的配置前先读了官方文档、实战教程和本地实际文件；每个配置点都对应到下表来源，
并在示例文件头注释写明依据（2026-12-29 实际打开/读取，Coraza 3.9.0 / libcoraza 1.9.0 /
coraza-nginx 0.23.0 / OWASP CRS 4.32.0）。

### 1.1 已读来源

**官方文档与官方示例**

- `corazawaf/coraza-nginx` README（连接器 0.23.0）：
  <https://github.com/corazawaf/coraza-nginx>
  - 指令 `coraza on|off`（http/server/location）、`coraza_rules_file`、
    `coraza_rules`、`coraza_transaction_id`、`coraza_delay_response_headers`；
  - 规则继承：父级规则在前、子级规则追加；`coraza off` 的 location 不处理请求；
  - `rewrite ... last` 之后按最终 location 的 `coraza` / 规则 / transaction id 生效；
  - `SecRemoteRules` 在 `nginx -t` 阶段被拒绝；
  - 响应头在 gzip / range 等 filter 之后才交给 phase 3/4 规则；
  - `coraza-nginx` 只链接 `-ldl`，运行期 worker 在 `init_process`（fork 之后）
    `dlopen("libcoraza.so")`。
- `corazawaf/coraza-nginx` 仓库根目录的官方 demo 配置 `coraza.conf`：
  <https://github.com/corazawaf/coraza-nginx/blob/main/coraza.conf>
  - `coraza on;` + `coraza_rules` 内联 `SecRule ARGS "@streq whee" "id:10,phase:2"` 等；
  - 该 demo 规则没有拒绝动作，只用于演示规则加载；`coraza.conf.example` 沿用其
    `SecRule` 写法并改成 `deny,status:403` 便于验收。
- `coraza-nginx` README 的最小规则示例：
  `SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log"`。
- coraza.io 官方文档（Coraza 3.9.0）：
  - Quick Start：<https://www.coraza.io/docs/tutorials/quick-start/>
  - OWASP Core Ruleset 教程：<https://www.coraza.io/docs/tutorials/coreruleset/>
  - Directives：<https://www.coraza.io/docs/seclang/directives/>
    （`Include` 使用 Go Glob；`SecRuleEngine On|Off|DetectionOnly`；
    `SecAuditEngine RelevantOnly` / `SecAuditLog` / `SecAuditLogFormat JSON` /
    `SecAuditLogParts`；`SecRequestBodyNoFilesLimit` 标注 Not implemented yet；
    `SecTmpDir` 被接受但忽略；`SecRemoteRules` 被拒绝；`SecRuleRemoveById` 等配置时
    排除必须放在规则 Include 之后；`SecRuleUpdateTargetById` 只接受追加形式）
  - Actions：<https://www.coraza.io/docs/seclang/actions/>
    （`deny` 默认 403；`pass` / `log` / `nolog` / `auditlog` / `noauditlog` /
    `ctl` 等；`ctl:ruleRemoveTargetById` 的运行期语义）
  - Execution flow：<https://www.coraza.io/docs/seclang/execution-flow/>
    （phase 1–5，规则按 phase 与加载顺序执行，不按 ID 排序）
- OWASP CRS 官方文档：
  - Extended Install：<https://coreruleset.org/docs/1-getting-started/1-2-extended_install/>
    （Include 顺序：`crs-setup.conf` → `plugins/*-config.conf` →
    `plugins/*-before.conf` → `rules/*.conf` → `plugins/*-after.conf`）
  - Engine Integration Options：<https://coreruleset.org/docs/1-getting-started/1-4-engine_integration_options/>
    （Coraza 通过 100% 的 CRS v4 测试套件，完全兼容 CRS）
- 官方容器示例 `coreruleset/coraza-crs-docker`（`src/templates/`）：
  <https://github.com/coreruleset/coraza-crs-docker>
  - `nginx.conf`：`coraza on; coraza_rules_file /opt/coraza/config/coraza-rules.conf;`
  - `coraza-rules.conf`：`coraza.conf` → 用户 `config.d/*.conf` → `crs-setup.conf` →
    CRS plugins config/before → 用户 plugins config/before → CRS rules →
    CRS plugins after → 用户 plugins after → 其他规则 → overrides
  - `coraza.conf`：`SecRuleEngine` / `SecRequestBodyAccess` / `SecResponseBodyAccess` /
    `SecAuditEngine` / `SecAuditLog*` / JSON body processor 200001 等
- 社区实战教程（只参考流程，不作为规则正确性依据）：
  Esli《From WAF to API contract: Coraza, nginx and CRS in a testable lab》：
  <https://esli.blog/posts/coraza-waf-api-contract-lab/>
  - 规则加载顺序、DetectionOnly → 调优 → On 流程；
  - `nginx -t` 不校验 Coraza 规则（worker fork 后才编译规则，坏规则会让 worker 起不来）；
  - 相对路径 `Include` + glob 匹配不到文件时不报错；
  - Coraza 使用 RE2（无 lookahead/backreference）、无持久集合 / Lua；
  - 审计日志含请求头（可能有 Authorization），要按敏感数据保护。

**本地实际读取的文件**

- `coraza-nginx` 0.23.0：`README.md`、`config`、`coraza.conf`、
  `src/ngx_http_coraza_dl.c`、`src/dynlib.h`、`src/ngx_http_coraza_module.c`。
- `libcoraza` 1.9.0：`go.mod`、`Makefile.am`、`libcoraza/coraza.go`（构建产物和
  Go 版本要求）。
- `coraza` v3.9.0 的 `coraza.conf-recommended`（`SecRuleEngine DetectionOnly`、
  `SecRequestBodyAccess On`、`SecResponseBodyAccess On`、`SecResponseBodyMimeType`、
  `SecResponseBodyLimit`、`SecAuditEngine RelevantOnly`、`SecAuditLogFormat Native`、
  `SecRequestBodyNoFilesLimit` / `SecUploadFileMode` 注释标注不支持）。
- OWASP CRS 4.32.0：`crs-setup.conf.example`、`rules/`、`plugins/`、
  `REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf.example`、
  `RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf.example`。
- 本地 phprt 编出的 nginx 1.31.11 + coraza 树（dynamic 与 `--static`）与 `nginx -V`。

### 1.2 依据表（来源 → 指令/变量 → 场景 → 本地验证）

| 来源 | 指令 / 变量 / 要点 | 用到的示例 / 场景 | 本地验证方式 |
| --- | --- | --- | --- |
| coraza-nginx README | `load_module`、`coraza on/off`、`coraza_rules_file`、`coraza_rules` | `nginx.conf.example`、`coraza.conf.example` | dynamic / static 树分别 `nginx -t` 并实际启动 |
| coraza-nginx README / 官方 `coraza.conf` | `coraza_rules` 内联 `SecRule`；`deny,status:403` | minimal 场景 | `/?q=attack` 403、`/` 200；日志有 `libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)` |
| coraza.io Directives | `Include` 使用 Go Glob；`SecRuleEngine`、`SecRequestBodyAccess`、`SecAuditEngine`、`SecAuditLog`、`SecAuditLogFormat JSON`、`SecAuditLogParts` | `coraza-crs.conf.example`、detection 场景 | DetectionOnly 攻击返回 200，JSON 审计日志含 `[id "1001"]`；CRS 审计含 `942100` / `949110` |
| CRS Extended Install / coraza-crs-docker `coraza-rules.conf` | `coraza.conf` → `crs-setup.conf` → plugins config/before → rules → plugins after | crs 场景 | 687 条 CRS 规则加载；正常 200；SQLi/XSS/LFI/POST SQLi/sqlmap UA 403 |
| CRS Engine Integration Options | Coraza 通过 100% CRS v4 测试套件 | crs 场景 | 同上，实测 CRS 4.32.0 规则生效 |
| coraza-nginx README / `src/ngx_http_coraza_dl.c` | 连接器只链接 `-ldl`，worker `init_process` 里 `dlopen("libcoraza.so")` | 全部场景 | worker 日志确认 `dynlib_open`；`libcoraza.so` 来自安装树 `lib/phprt/` |
| 本地 `coraza.conf-recommended` 3.9.0 | `SecRequestBodyNoFilesLimit` / `SecUploadFileMode` 不支持；`SecRuleEngine DetectionOnly` 默认 | NOTES 边界、`coraza-crs.conf.example` | 不在示例中使用不支持指令；`SecRuleEngine On` 放在 Include 后覆盖 |
| 社区教程（Esli） | `nginx -t` 不编译规则；相对 `Include` glob 匹配为空不报错；RE2 无 lookahead；无持久集合/Lua；审计日志敏感 | NOTES 边界 | 示例统一用绝对路径；`nginx -t` 通过后仍实际启动并请求验证 |

### 1.3 已核实不能照抄/需要注意的写法

- **`nginx -t` 不校验 Coraza 规则内容**：连接器在 worker fork 后才编译规则；规则写错
  可能 `nginx -t` 通过、worker 启动失败或请求挂起。必须实际启动并请求验证。
- **`Include` 的相对 glob 匹配不到文件时 Coraza 不报错**：示例里一律用绝对路径或
  绝对 glob（`demo.sh` 渲染绝对路径）。
- **不要把 ModSecurity 配置整份搬过来**：Coraza 的 `SecLang` 是子集；
  `SecRequestBodyNoFilesLimit` 未实现，`SecTmpDir` 被接受但忽略，`SecRemoteRules` 被
  拒绝，`SecRuleUpdateTargetById` 不接受 ModSecurity 的替换目标双参数形式；
  `SecRuleRemoveById` / `SecRuleUpdateTargetById` 等配置时排除要放在规则 Include 之后。
- **规则不是按 ID 排序**：按 phase 和加载顺序执行；`ctl:` 运行期排除要放在目标规则前。
- **审计日志含敏感数据**：JSON 审计的请求头可能包含 `Authorization`；生产要控制
  文件权限并考虑用 `ctl:auditEngine` / 规则移除敏感字段。
- **响应头检查时机**：连接器在 gzip / range 等 filter 之后才把响应头交给 phase 3/4
  规则；`coraza_delay_response_headers` 默认 `on`，phase 4 检查完成前不发响应头。
- **上游仍是 Experimental Connector**：`coraza-nginx` 0.23.0 标注 Experimental；
  已知 #173（客户端 499 中断时事务内存不释放，报告版本 0.23.0 + libcoraza 1.8.0），
  生产前按上游版本评估。

## 2. 使用方式

先按 `docs/manual/NGINX.md` §7 安装带 `coraza` 的 nginx 树（例如
`phprt install nginx@1.31 --component coraza`），然后准备运行时材料：

1. 取 Coraza 的 `coraza.conf-recommended`（来自 `corazawaf/coraza` 仓库，不是
   `libcoraza` 源码包），例如 v3.9.0：
   <https://raw.githubusercontent.com/corazawaf/coraza/v3.9.0/coraza.conf-recommended>
2. 取 OWASP CRS 4.x 源码包（`crs-setup.conf.example`、`rules/`、`plugins/`）。
3. 按 `coraza-crs.conf.example` 的 Include 顺序准备规则文件；把 `crs-setup.conf.example`
   复制为 `crs-setup.conf`（需要时在 `crs-setup.conf` 里启用 900000 / 900001 / 900110
   等设置），并确保 `SecDataDir` / `SecAuditLog` 目录可写。
4. 按 `nginx.conf.example` 配置 nginx：动态模块保留 `load_module`，static 编译的 nginx
   删掉这一行；`coraza on; coraza_rules_file ...;` 指向规则文件。

```bash
# 动态模块示例（路径按实际安装树修改）
load_module modules/ngx_http_coraza_module.so;
server {
    coraza on;
    coraza_rules_file /etc/nginx/coraza/coraza.conf;
    ...
}
```

static 编译时 Coraza 模块编入 nginx 本体，`nginx -V` 显示 `--add-module=.../coraza`，
不需要 `load_module`；但运行期仍需要安装树 `lib/phprt/libcoraza.so`（`dlopen`），
phprt 会在 `--static` 时照常安装它。

## 3. 本地 demo

`demo.sh` 在 `/tmp` 下渲染本目录的三个示例模板，启动真实 nginx 并断言：

1. **minimal**：`coraza.conf.example` 自写规则；`/` 200、`/?q=attack` 403，
   worker 日志有 `coraza: libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)`；
2. **detection**：`SecRuleEngine DetectionOnly` + JSON 审计；攻击返回 200，
   审计日志为合法 JSON lines 且含 `[id "1001"]`；
3. **crs**：`coraza-crs.conf.example` 加载 `coraza.conf-recommended` + CRS 4.32.0；
   正常请求 200；SQLi / XSS / LFI / POST SQLi / `sqlmap` User-Agent 均 403；
   JSON 审计日志为合法 JSON lines 且含规则 `942100` / `949110`。

用法：

```sh
NGINX_TREE=/path/to/.phprt/nginx-1.31.11 \
CRS_SRC=/path/to/coreruleset-4.32.0 \
CORAZA_CONF=/path/to/coraza.conf-recommended \
bash demo.sh
```

- `NGINX_TREE` 可以是 dynamic 树（有 `modules/ngx_http_coraza_module.so`）或 static 树
  （`nginx -V` 有 `--add-module=.../coraza`）；脚本自动选择是否写 `load_module`。
- `WORK` 默认 `/tmp/opencode/coraza-share-demo`，可用环境变量覆盖；脚本会清理该目录。
- 不写仓库状态，不修改系统 nginx，不执行 `phprt install`。

## 4. 本地实测结果（2026-12-29）

- dynamic 树（`/tmp/opencode/nginx-coraza-test/.phprt/nginx-1.31.11`）：
  `== 汇总: PASS=13 FAIL=0`。
- static 树（`/tmp/opencode/nginx-coraza-test/static/.phprt/nginx-1.31.11`）：
  `== 汇总: PASS=13 FAIL=0`。
- 实测环境：nginx 1.31.11 + `coraza-nginx` 0.23.0 + `libcoraza` 1.9.0（Go 1.27.5 构建）、
  OWASP CRS 4.32.0、`coraza.conf-recommended` v3.9.0。

## 5. 未测项与边界

- 未测 nginx 1.29 / 1.30 的真实编译（模块接入时只跑了 plan；见
  `tests/ci/history/20261229-1752-nginx-coraza/`）。
- 未测 WebSocket / HTTP2 / HTTP3、上传/大请求体、响应体检查（`SecResponseBodyAccess`）、
  `coraza_delay_response_headers off`、`coraza_transaction_id`、自定义插件。
- 未测 `coraza-nginx` #173（499 中断时事务内存不释放）；上游仍标注 Experimental。
- 未用 go-ftw 跑 CRS 官方全量回归；CRS 规则只做了示例中的 5 类攻击断言。
- 示例默认不配置 `SecRequestBodyNoFilesLimit`、`SecUploadFileMode` 等 Coraza 未实现
  指令；`SecRequestBodyLimit` / `SecResponseBodyLimit` 等 body 限制由使用者按站点调整。
- `demo.sh` 的审计 JSON 断言依赖 `python3`；示例模板里的 `@...@` 占位符只供 demo
  渲染，复制到生产时请改成实际绝对路径。
