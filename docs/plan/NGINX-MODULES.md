# nginx 第三方模块接入方案

状态：方案，未实现（按项接入；每完成一项并通过验证后立即更新 §4 进度；
全部目标完成后把已落地行为写进现行文档，并把本文件归档到 `history/completed/`）。

本文是 nginx 第三方模块接入的统一入口。方案开始时 nginx 产品只声明了 3 个上游编译
模块和 2 个第三方组件，用户要求补上 geoip2、naxsi、ModSecurity v3（WAF）等常用模块。
每接入一个模块都走 §2 的循环，完成后按 §4 更新状态，不允许整批拖到最后才记录。

当前进度：§3.1 `ngx-geoip2` 已完成（2026-12-27），§3.2 `naxsi` 已完成（2026-12-28）；
下一步 §3.3 `modsecurity`。

## 1. 现状

| 项 | 位置 | 当前内容 |
| --- | --- | --- |
| 上游编译模块（`--modules` 段） | `packages/product/nginx/nginx.star` 的 `MODULES` | `http_ssl`、`http_v2`、`http_stub_status` |
| 第三方组件 | `packages/components/nginx/` | `lua-nginx-module` 0.10、`ngx-brotli` 1.2、`ngx-geoip2` 3、`naxsi` 1.8（后两个本方案新增） |
| 折叠方式 | `packages/product/nginx/_profile.star` | `configure = ["--add-dynamic-module={component_source}"]`，组件产物是 `modules/*.so` |
| 系列 | `bundles/product/nginx/nginx@1.29.toml`、`@1.30`、`@1.31` | 三个系列共用同一份组件和模块声明 |
| 已有可复用依赖 | `packages/dep/libmaxminddb` | 1.14（1.14.1），CMake，shared / static 两种变体 |

可行性预检（一次性记录，见
`tests/ci/history/20261227-1300-nginx-module-feasibility/`）：`geoip2` 3.4 与
`naxsi` master（commit `a59462b`）在 nginx 1.31.11 上都能用
`--add-dynamic-module` 编出 `.so`。只验证了编译，运行期加载和规则未测。

本方案不做的事：补齐 nginx 上游内置模块（`http_realip`、`http_sub`、`http_dav`、
`http_mp4` 等）。这些是 `--modules` 段的条目，和第三方组件是两条路径；用户这次没有
选择，要补时单独开方案。

## 1.1 边界：phprt 只管编译，不管运行时数据

phprt 的定位和 Spack 一样：**只负责把库和模块编译、安装出来**，安装树（或 `build`
产出的 OCI 镜像）就是最终产物。运行时数据（geoip2 的 `.mmdb`、ModSecurity 的 CRS 规则、
naxsi 的 `naxsi_core.rules`）、运行时配置、数据更新调度（`geoipupdate` + cron 等）
**不纳入 phprt 的模型，由使用者维护**，与 `docs/manual/NGINX.md` 第 6 节「运行时配置
由使用者维护」一致。

原因：这些属于「使用方式」，用户意图不可知——同一份数据可以是挂载进容器、打进镜像、
由 cron 拉取、由 systemd timer 拉取，也可以什么都不配。两个候选做法都不合适：

- **复用 `feature`**：`feature` 是组件 / 依赖的编译期开关（决定编什么、链什么），
  而数据供给是运行期行为，语义不同；把它塞进 feature 会污染 `feature` / `compat` /
  `audit` 这条已经定型的契约（系列、版本线、开关都没有东西可以承载它）。
- **独立成 install 之后的步骤**：等于让 phprt 去猜用户意图（要不要数据、更新频率、
  凭据从哪来），而凭据（如 MaxMind License Key）是用户私密且会轮换的，phprt 不该持有；
  要表达这些意图就要设计一套意图 DSL，成本远超收益。

结论：本次按 A 落地（只做模块编译 + 文档）。「安装时生成更新器 / 数据打进镜像」这类
能力（下文称 C）**不做**，如未来需要，应作为独立的运行时能力方向（如 deploy / runtime
子命令）另开方案，不塞进 `feature` 或 `install`。

## 2. 每项统一步骤

1. 只读分析上游源码：`config` / `configure --help`、必需库、是否支持 dynamic、
   是否带子模块。
2. 写 `packages/components/nginx/<名字>/` 下的 `package.toml`、`source.toml`、
   `<名字>.star`；需要的库按依赖流程新增 `packages/dep/<库>/`。
3. 在三个 nginx Bundle 的 `[components]` 写默认版本线（只写线，不写补丁号）。
4. 真实构建：已装过 nginx 的树用 `phprt add nginx@1.31 <名字>`（直接增量构建，
   不需要再跑 `install`）；还没装过时 `add` 只记方案，再 `phprt install nginx@1.31`；
   也可以直接 `phprt install nginx@1.31 --component <名字>`（必要时补 1.29 / 1.30），
   检查 `nginx -V` 里的 `--add-dynamic-module`、`modules/*.so` 存在，并用
   `load_module` + 最小配置做运行期烟测。
5. 测试脚本和记录放进 `tests/ci/history/<时间>-nginx-<名字>/`。
6. 同步 `docs/manual/NGINX.md`（新增组件一节），更新本文件 §3 状态和 §4 进度。
7. 下一项继续；某系列失败就标记 `[~]` 并写清原因，不留半套声明。

状态记号：

- `[ ]`：待开始 / 待继续
- `[~]`：阻塞或失败，原因见 §4
- `[x]`：已接入并通过构建与运行期烟测，记录见 §4

## 3. 接入清单

### 3.1 `ngx-geoip2`

状态：`[x]`（2026-12-27 完成，记录见 §4）

| 项 | 内容 |
| --- | --- |
| 上游 | `leev/ngx_http_geoip2_module`，版本线 `3`，当前补丁 `3.4` |
| 兼容系列 | nginx `1.29`、`1.30`、`1.31` |
| 依赖 | `libmaxminddb = ["1.14"]`（复用现有 dep，shared / static 都有） |
| 模式 | `static` + `dynamic`（默认 dynamic，产物 `modules/ngx_http_geoip2_module.so`） |
| 构建要点 | 上游 `config` 用 `auto/feature` 检查 `-lmaxminddb`；组件 `env` 写 `CPATH={dep:libmaxminddb}/include`、`LIBRARY_PATH={dep:libmaxminddb}/lib`，不能追加 `--with-cc-opt`（产品已用该单值选项） |
| 产物 | 只声明 http 模块。nginx 未启用 stream 时上游不生成 `ngx_stream_geoip2_module.so` |
| 运行期烟测 | `load_module modules/ngx_http_geoip2_module.so` + `geoip2` 指令 + `downloads/maxminddb-fixtures` 里的 `.mmdb` 查询 |
| 风险 | 低；预检已通过 |

### 3.2 `naxsi`

状态：`[x]`（2026-12-28 完成，记录见 §4）

| 项 | 内容 |
| --- | --- |
| 上游 | `nbs-system/naxsi` 已归档并指向继任仓库 `wargio/naxsi`（有正式 tag 1.5～1.8）；不用归档仓库的 1.3 或 master 快照 |
| 版本线 | 线 `1.8`，补丁 `1.8` |
| 兼容系列 | nginx `1.29`、`1.30`、`1.31` |
| 依赖 | 新增 dep `libinjection` 4（4.0.3）：wargio/naxsi 1.8 的 release tarball 不含 `libinjection` 子模块，`naxsi_src/config` 先用 pkg-config 找系统库，找不到才报子模块缺失 |
| dep `libinjection` 构建 | 上游有 autotools 但 tarball 无 `configure`，生成它需要 automake/libtool（catalog 没有）；用 script 直接编 3 个 C 文件，装头文件、`libinjection.a/.so`、`libinjection.pc`（Version 取 artifact 版本） |
| 模式 | `static` + `dynamic`，产物 `modules/ngx_http_naxsi_module.so` |
| 构建要点 | 上游 `config` 在 `naxsi_src/config`，不在源码树根；组件 `prepare` 把 `config` 和 `*.c/*.h` 平铺到根，`$ngx_addon_dir` 才正确；pkg-config 能查到 `libinjection.pc` 靠 phprt 的产品环境 `PKG_CONFIG_PATH`，组件不写 `env` |
| 运行期烟测 | `load_module` + `naxsi_core.rules`（从源码包取，phprt 不装规则）+ `SecRulesEnabled` / `DeniedUrl` / `CheckRule "$SQL >= 4" BLOCK`；正常请求 200，`?id=1 union select 1` 返回 403。另测 `LibInjectionSql` / `LibInjectionXss`（隔离核心规则后 403）、`BasicRule wl:1000` 白名单放行、`LearningMode` 不拦且 `NAXSI_FMT` 有 learning 日志，见 `func-test.sh` |
| 风险 | 低；libinjection 版本线 `4` 只声明了 4.0.3 |

### 3.3 `modsecurity`（ModSecurity v3 WAF）

状态：`[ ]` 待开始

拆成三个包，按依赖顺序落地：

| 包 | 内容 |
| --- | --- |
| dep `yajl` | 2.1.0（CMake）；`include/yajl/*.h`、`lib/libyajl.so`、`lib/pkgconfig/yajl.pc`；libmodsecurity 强制依赖 |
| dep `libmodsecurity` | 3.0.19；autotools，C++17；随包 `others/libinjection`、`others/mbedtls`；必需 yajl + pcre2，可选 curl / libxml2 / lmdb / ssdeep / geoip / lua（不声明就不链） |
| component `modsecurity` | `owasp-modsecurity/ModSecurity-nginx` 1.0.6；产物 `modules/ngx_http_modsecurity_module.so`；`needs = ["libmodsecurity"]` |

构建要点：

- 连接器 `config` 支持 `MODSECURITY_INC` / `MODSECURITY_LIB`；组件 `env` 指向 dep，
  并设 `NGX_IGNORE_RPATH=YES`，避免把 `.phprt/opt` 路径写进模块 rpath。
- libmodsecurity 的可选库是自动探测；recipe 只声明必需依赖，未声明的库不出现时
  上游按缺失处理。是否补 `--without-*` 关闭探测，在实现时按 `configure --help`
  的实际开关定。
- 运行期烟测：`load_module` + `modsecurity on; modsecurity_rules_file ...;` +
  一条拒绝规则，确认 403。
- 规则集（OWASP CRS）由使用者提供，phprt 只装模块，不打包规则。

风险：高。C++17、autotools、随包子模块都要先确认能在构建环境里编过；如果
libmodsecurity 在 1.29 / 1.30 / 1.31 任一系列编不过，先在该系列标记 `[~]`，
不把连接器声明成全系列可用。

### 3.4 其他第三方模块（名单待确认）

用户确认要接这一类，但具体名单还没定。下面是候选，**确认后才开工**，按 §2 逐项做：

| 候选 | 上游 | 外部依赖 |
| --- | --- | --- |
| `headers-more` | `openresty/headers-more-nginx-module` | 无 |
| `echo` | `openresty/echo-nginx-module` | 无 |
| `cache-purge` | `nginx-modules/ngx_cache_purge` | 无 |
| `sticky` | `nginx-modules/nginx-sticky-module-ng` | 无 |
| `dav-ext` | `arut/nginx-dav-ext-module` | 需要 nginx 的 `http_dav` 模块（当前未启用） |
| `auth-pam` | `sto/ngx_http_auth_pam_module` | 需要新增 dep `pam` |
| `zip` | `evanmiller/mod_zip` | zlib（已有 dep） |
| `njs` | `nginx/njs` | 官方模块，需要 pcre2（已有 dep） |
| `nchan` | `slact/nchan` | 自带依赖多，需先评估 |
| `opentracing` | `opentracing-contrib/nginx-opentracing` | 需要新增 dep `opentracing-cpp` |

### 3.5 不做

| 项 | 状态 | 原因 |
| --- | --- | --- |
| 补齐上游内置模块（`http_realip` 等） | `[-]` | 用户这次没选；要补时另开方案（见 §1） |
| 运行时数据 / 配置 / 更新调度 | `[-]` | 见 §1.1：phprt 只管编译，数据生命周期由使用者维护 |
| C 方案（安装时生成更新器、数据打进镜像） | `[-]` | 复用 `feature` 会污染编译期契约；独立步骤又需要意图 DSL；本次不做，未来另开方案 |


## 4. 进度记录

每完成一项追加一行；未通过只写 `[~]` 或保持 `[ ]`，不得提前写 `[x]`。

| 日期 | 项 | 版本线 | 通过范围 | 失败 / 未测 | 记录 |
| --- | --- | --- | --- | --- | --- |
| 2026-12-27 | 可行性预检（geoip2 / naxsi） | geoip2 3.4、naxsi `a59462b` | nginx 1.31.11 编出两个 `.so` | 未走 phprt 安装，未测运行期加载、规则、1.29/1.30 | `tests/ci/history/20261227-1300-nginx-module-feasibility/` |
| 2026-12-27 | `ngx-geoip2`（§3.1 完成） | 3.4 | nginx 1.31.11 dynamic + static 真实安装与 `load_module` / `geoip2` 烟测；1.29 / 1.30 只跑了 `plan` | 未编译 1.29 / 1.30；未测 `geoip2_proxy`、`auto_reload`、stream；dynamic→static 切换后旧 `.so` 残留 | `tests/ci/history/20261227-1949-nginx-geoip2/` |
| 2026-12-28 | `naxsi`（§3.2 完成） | 1.8 + dep `libinjection` 4.0.3 | nginx 1.31.11 dynamic + static 真实安装与 `naxsi_core.rules` 烟测（正常 200、SQLi 403）；`LibInjectionSql` / `LibInjectionXss`、`wl:1000` 白名单、`LearningMode` 功能测试通过；1.29 / 1.30 只跑了 `plan` | 未编译 1.29 / 1.30；未测随包 whitelists/blocking/crs、`nxapi`/`nxtool`、`libinjection` static 变体；dynamic→static 切换后旧 `.so` 残留 | `tests/ci/history/20261228-1346-nginx-naxsi/` |

## 5. 落地后要同步的现行文档

- `docs/manual/NGINX.md`：每个组件新增一节（版本线、依赖、模式、验证命令）。
- `bundles/product/nginx/nginx@1.29.toml`、`@1.30`、`@1.31`：`[components]` 默认线。
- `docs/README.md`：本文件在「未实现方案」表里；全部完成后移到
  `history/completed/` 并更新索引。
