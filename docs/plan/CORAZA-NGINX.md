# Coraza nginx 接入方案

状态：方案，未实现。实施后按第 9 节同步现行文档；文档与代码冲突时以代码实际行为为准。

本文是 OWASP Coraza WAF 接入 nginx 的独立方案。它复用现有 nginx 第三方模块管线
（`packages/components/nginx/`、三个 nginx Product Bundle、`docs/manual/NGINX.md`），
并利用已有 Go 工具支持（`packages/tools/go/`、`go_env()`、`goruntime` / `gocache` /
`goproxy`）。不修改 `docs/plan/NGINX-MODULES.md` 的既有进度记录；落地后本文件归档到
`docs/history/completed/`。

## 1. 目标与边界

目标：

- 新增 dep `libcoraza`：把 OWASP Coraza 编成 C 库（`libcoraza.so`、`libcoraza.a`、
  `include/coraza/coraza.h`），供 nginx 连接器使用。
- 新增 nginx 组件 `coraza`：接入 `corazawaf/coraza-nginx`，产物
  `modules/ngx_http_coraza_module.so`；支持 `dynamic` 和 `static` 两种模块编入方式。
- 在 nginx 1.29 / 1.30 / 1.31 三个 Product Bundle 登记 `coraza` 版本线与 `libcoraza`
  依赖线；默认不加入 `[default_components]`，由用户通过 `--component coraza` 或
  `add nginx@<系列> coraza` 选用。
- 在 `docs/manual/NGINX.md` 新增 Coraza 使用章节，说明版本、两种模块模式、库加载方式、
  最小配置和验证命令。
- 真实构建和运行期烟测覆盖 nginx 1.31 的默认模式与 `--static`，测试记录按现有约定放进
  `tests/ci/history/<时间>-nginx-coraza/`。

不做：

- 不安装、不管理 OWASP CRS 规则、`coraza.conf-recommended` 或用户的 Coraza 配置；
  运行时数据和配置由使用者维护（边界同 `NGINX-MODULES.md` §1.1）。
- 不新增 `coraza` 的 share 配置包。若以后需要，按 ModSecurity share 的“先读教程再写场景”
  流程另开方案，不混入本方案。
- 不替换、不默认启用 `modsecurity`；不实现 Coraza 与 ModSecurity 的配置翻译。
- 不改动 Go 工具本身，不新增 Go 版本线：`libcoraza` 的 `go.mod` 要求 Go 1.26.0，
  现有 phprt 的 Go 1.27.4 / 1.27.5 已满足。

## 2. 上游事实（2026-12-29 核对）

| 项 | 事实 |
| --- | --- |
| 引擎库 | `corazawaf/libcoraza`，最新 tag `v1.9.0`（2026-12-22），版本线 `1.9` |
| 引擎库构建 | `go.mod` 要求 `go 1.26.0`；核心依赖 `github.com/corazawaf/coraza/v3` `v3.9.0` 等 Go 模块；上游 `build.sh` 只是 `libtoolize` + `autoreconf`/`automake`/`autoconf`；`Makefile.am` 用 `go tool cgo -exportheader`、`go build -buildmode=c-archive` 和 `go build -buildmode=c-shared` 生成 `libcoraza.a` / `libcoraza.so` / `coraza/coraza.h` |
| 引擎库安装 | 上游 `make install` 的 `install-data-local` 依赖 `all check`，会先跑 `go test -race ./...`；装 `lib/libcoraza.{a,so}` 与 `include/coraza/coraza.h` |
| CRS 相关构建标签 | 官方 `coraza-crs-docker` 用 `GOFLAGS=-tags=coraza.rule.no_regex_multiline` 构建，用于让 `@rx` 的 `^`/`$` 行为与 ModSecurity/CRS 对齐（coreruleset#3277） |
| nginx 连接器 | `corazawaf/coraza-nginx`，最新 tag `v0.23.0`（2026-10-15），版本线 `0.23`；上游仍标注为 “Experimental Connector” |
| 连接器要求 | `config` 用 `auto/feature` 检查 `coraza_is_response_body_accessible`，要求 `libcoraza >= 1.8.0`；`v0.23.0` 与 `libcoraza v1.9.0` 组合满足 |
| 连接器链接方式 | 只写 `ngx_module_libs="-ldl"` / `NGX_LD_OPT="-ldl"`，**不链接 `-lcoraza`**；`libcoraza.so` 在 worker `init_process`（fork 之后）里 `dlopen()` 加载，避免 Go runtime 线程跨 fork 的问题 |
| 连接器编译注意 | 官方 README 要求传 `-Wno-unused-function`：`coraza.h` 的 cgo static 回调 shim 在 nginx `-Werror` 下会触发未使用函数警告；动态模块还需 `--with-compat`；动态模块需与 nginx 源码版本匹配 |
| 连接器配置指令 | `coraza on|off`（http/server/location）、`coraza_rules_file`、`coraza_rules`、`coraza_transaction_id`、`coraza_delay_response_headers`；上下文合并是父规则在前、子规则追加；`SecRemoteRules` 在 `nginx -t` 阶段被拒绝 |
| CRS 兼容性 | CRS 官方 Engine Integration Options 写明 Coraza 通过 100% 的 CRS v4 测试套件，完全兼容 CRS；但 Coraza 的 `SecLang` 是子集（例如 `coraza.conf-recommended` 标注 `SecRequestBodyNoFilesLimit`、`SecUploadFileMode` 不支持），ModSecurity 配置不能逐字照搬 |
| 已知上游问题 | `coraza-nginx` #173（2026-11 报告，2026-12 仍打开）：客户端中断（nginx 499）时事务内存不释放，CRS + JSON body 场景约 12 MB/请求；记录时版本为连接器 0.23.0 + libcoraza 1.8.0。本方案不修上游，作为已知风险记录 |

## 3. 版本线与依赖声明

| 包 | 类型 | 版本线 | 初始补丁 | 源 | 产物 |
| --- | --- | --- | --- | --- | --- |
| `libcoraza` | dep | `1.9` | `1.9.0` | `https://github.com/corazawaf/libcoraza/archive/refs/tags/v1.9.0.tar.gz` | `lib/libcoraza.so`、`lib/libcoraza.a`、`include/coraza/coraza.h` |
| `coraza` | nginx component | `0.23` | `0.23.0` | `https://github.com/corazawaf/coraza-nginx/archive/refs/tags/v0.23.0.tar.gz` | `modules/ngx_http_coraza_module.so`（static 模式无 `.so`，编入 nginx 本体） |

- `packages/components/nginx/coraza/package.toml`：

  ```toml
  schema = 1

  kind = "component"
  name = "coraza"
  product = "nginx"

  recipe = "coraza.star"

  [compat."0.23"]
  series = ["1.29", "1.30", "1.31"]

  [compat."0.23".deps]
  libcoraza = ["1.9"]
  ```

- 三个 nginx Product Bundle（`bundles/product/nginx/nginx@1.29.toml`、`@1.30`、`@1.31`）：
  - `[components]` 增加 `coraza = "0.23"`；
  - `[deps]` 增加 `libcoraza = "1.9"`；
  - 不把 `coraza` 写入 `[default_components]`。
- **不靠 bundle 的 `dep_options.variant = "shared"` 约束运行期库**：按
  `docs/design/CONTRACT.md` 的依赖变体规则，bundle 的 `shared` 只是默认值，不会把
  `--static` 静态意向降级；`--static` 下仍会请求 `libcoraza` 的 static 变体，导致连接器
  运行时找不到 `libcoraza.so`。改为在 `coraza` 组件里声明 `constraints`（`dynamic` 和
  `static` 两个 mode 各一条）：禁止父产品主 unit 以 static 变体使用 `libcoraza`。
  理由是连接器始终 `dlopen` 共享库，不链接 `libcoraza.a`。默认（非 `--static`）请求
  shared 天然满足；`--static` 时在求解阶段报错，提示移除 `--static`，或显式传
  `--dep 'libcoraza=variant:shared'`（CLI 显式 variant 优先于 `--static`，可保留静态
  nginx 本体 + 共享 `libcoraza.so`）。`--static` 的验收必须覆盖这两条路径。

`libcoraza` 只提供当前上游一个版本线；`coraza-nginx` 要求 `>= 1.8.0`，因此依赖只绑
`libcoraza 1.9`。不把这个依赖做成可切换的 `1.8` 线，除非以后需要兼容旧版本。

## 4. dep `libcoraza` 构建设计

文件：`packages/dep/libcoraza/{package.toml,source.toml,libcoraza.star}`。

### 4.1 不使用上游 autotools 脚本

源码 tarball 只有 `configure.ac` / `Makefile.am`，没有预生成的 `configure`；生成它需要
`automake` 和 `libtool`，而 phprt 的 `packages/tools/` 只有 `autoconf` / `go` / `meson` /
`perl` / `rpcgen` / `xcaddy` 等，不包含 `automake` / `libtool`。与 `libinjection` 的处理
相同，用 `script(...)` 直接执行上游 `Makefile.am` 里的 Go 命令，不依赖宿主 `libtoolize` /
`autoreconf`：

```text
mkdir -p coraza
GOFLAGS=-tags=coraza.rule.no_regex_multiline go tool cgo -exportheader coraza/coraza.h libcoraza/coraza.go libcoraza/log.go
# shared 变体：
CGO_ENABLED=1 go build -buildmode=c-shared -o {prefix}/lib/libcoraza.so libcoraza/coraza.go libcoraza/log.go
# static 变体：
CGO_ENABLED=1 go build -buildmode=c-archive -o {prefix}/lib/libcoraza.a libcoraza/coraza.go libcoraza/log.go
install -D -m0644 coraza/coraza.h {prefix}/include/coraza/coraza.h
```

- `GOFLAGS` 里的 `coraza.rule.no_regex_multiline` 作为固定构建标签：本方案的目标就是给
  CRS 用，官方 CRS 容器也用同一个标签；实施时通过 CRS 烟测确认，不把它做成额外 feature。
- 直接安装产物，不调用上游 `make install`，避免 `install-data-local: all check` 触发
  `go test -race ./...`。
- `shared` / `static` 按 `script(shared = {...}, static = {...})` 声明，各变体只产出
  自己的库文件；`artifacts` 声明 `include/coraza/coraza.h`。
- `env = go_env({"CGO_ENABLED": "1"})`，复用 phprt 的 `GOROOT`、`GOTOOLCHAIN=local`、
  `GOCACHE`、`GOMODCACHE`、`GOPATH`。`CGO_ENABLED=1` 需要 C 编译器；`libcoraza` 的
  `toolchain = toolchain(gcc = [toolchain_range(min = "8")])`（与 nginx 产品的 gcc
  最低版本对齐），Go 工具本身由
  `tools = [tool("go", min = "1.27", probe = ["version"])]` 提供。
- `lto = "off"`：Go 的 `go build -buildmode=c-*` 自己驱动编译/链接，phprt 的 C/C++ LTO
  参数不能安全地注入 cgo；声明关闭，避免 LTO 参数影响 Go 外部链接或产生无效假设。
- 不声明 `needs`：没有 phprt 管理的 C 库依赖；Go 模块依赖由 `GOPROXY` 下载，沿用
  `phprt.toml` 的 `goproxy_enable` / `goproxy` 配置。

### 4.2 网络与离线边界

- 第一次构建需要 Go module proxy（`coraza/v3`、`libinjection-go`、`gjson` 等）；之后
  使用 `gocache = "local"` 时复用 `<build-dir>/gomodcache`，与 FrankenPHP/xcaddy 相同。
- `--offline` 只约束 phprt 自己的下载器，不阻止 `go` 访问网络；缓存为空时不能保证离线
  构建。此边界已在 `docs/manual/PHP.md` 的 Go 章节说明，NGINX 手册的 Coraza 节引用同一
  规则。
- 不把 Go 模块 vendor 进仓库；上游 tarball 本身不带 vendor。

## 5. component `coraza` 构建设计

文件：`packages/components/nginx/coraza/{package.toml,source.toml,coraza.star}`。

| 项 | 设计 |
| --- | --- |
| 模式 | `modes = ["static", "dynamic"]`；默认 `dynamic`（按 external 组件默认） |
| 产物 | `modules/ngx_http_coraza_module.so` |
| 依赖 | `needs = ["libcoraza"]` |
| 头文件路径 | 连接器 `config` 没有 ModSecurity 的 `MODSECURITY_INC` 环境变量；组件 `env` 设 `CPATH = "{dep:libcoraza}/include"` 让 `auto/feature` 探测和模块编译都能找到 `<coraza/coraza.h>`。不改产品的 `--with-cc-opt`（nginx 产品已占用这个单值选项） |
| 编译警告 | 按 README 需要 `-Wno-unused-function`；用组件 `prepare` 在连接器 `config` 中追加（实施时验证能同时作用于 `auto/feature` 探测和模块编译），不改 nginx 产品全局选项 |
| 链接 | 连接器只链接 `-ldl`，不链接 `-lcoraza`；不要伪造 `-lcoraza` 链接 |
| 运行期库约束 | `constraints` 在 `mode = "dynamic"` 和 `mode = "static"` 下都禁止父产品主 unit 以 static 变体使用 `libcoraza`（`conflicts(... fact = {"unit": "parent", "dep": "libcoraza", "variant": "static"})`）；原因和 `--static` 的出路见 §3 |
| 动态模块 | nginx `--add-dynamic-module=.../coraza`，加载 `modules/ngx_http_coraza_module.so`；与现有第三方组件一样由 nginx 产品在同一次 `./configure` 中折叠构建（上游 README 的独立构建示例带 `--with-compat`，phprt 不需要额外改产品参数） |
| 静态模块 | nginx `--add-module=.../coraza`，模块编入 nginx 本体；但不改变 `libcoraza.so` 的运行期要求（见 §6）。`--static` 必须同时显式 `--dep 'libcoraza=variant:shared'`，否则由上面的约束在求解阶段报错。 |

组件 `coraza.star` 返回 `component(...)`，`artifacts` 只声明 `.so`；`static` 模式下
不生成 `.so` 的约定与 `modsecurity` / `naxsi` 等现有组件一致，由产品构建流程处理。

## 6. 运行期库加载与 rpath

这是 Coraza 与 ModSecurity 最大的集成差异，必须在实施时真实验证：

1. 连接器没有 `DT_NEEDED: libcoraza.so`，只有 `dlopen("libcoraza.so", ...)`（在 worker
   `init_process` 里，fork 之后执行）。
2. 组件 `needs = ["libcoraza"]`；默认（无 `--static`）主 unit 请求 shared 变体，按
   phprt 的 `deploy_libs`，`libcoraza.so` 应复制到安装树的 `lib/phprt/`（由依赖图
   收集共享库，不依赖 `DT_NEEDED`）。`--static` 时默认会请求 static 变体，必须按 §3 的
   约束处理：不加 `--dep 'libcoraza=variant:shared'` 时求解阶段报错；加了之后
   `libcoraza.so` 应仍在 `lib/phprt/`。实施时确认两种情况。
3. 模块的 rpath 按 phprt 现有布局写成 `$ORIGIN/../lib/phprt`；需验证 `dlopen` 能从
   worker 进程找到 `lib/libcoraza.so`（用 `readelf -d`、`LD_DEBUG=libs` 和实际启动）。
   如果 glibc 的 `dlopen` 搜索路径不包含模块的 RUNPATH，需在实施中解决并写进结果，
   不能假定成功。
4. phprt 的运行时 ELF 审计依赖 `DT_NEEDED`，看不到 `dlopen` 的库；因此必须用
   `needs` 依赖图保证 `libcoraza.so` 在树内，并在 `docs/manual/NGINX.md` 说明这个
   运行期要求。`coraza-nginx` 自身不实现查找路径重定向，也没有 `CORAZA_LIB` 一类
   构建变量。

## 7. 测试与验收

按 `NGINX-MODULES.md` §2 的节奏，在实现阶段执行并记录：

### 7.1 构建检查

- `phprt plan nginx@1.31 --component coraza`：能看到 `libcoraza` 依赖、Go 工具解析、
  `coraza` 动态模块配置；
- nginx 1.31 真实安装：`phprt install nginx@1.31 --component coraza`（或已装树上
  `phprt add nginx@1.31 coraza`），检查：
  - `nginx -V` 有 `--add-dynamic-module=.../coraza`；
  - `modules/ngx_http_coraza_module.so` 存在；
  - `lib/phprt/libcoraza.so` 存在；
  - 动态模块的 `DT_NEEDED` 不含 `libcoraza`，有 `libdl`/系统运行时；
- 运行期库约束：
  - `phprt plan nginx@1.31 --static --component coraza` 应报组件约束错误（不会悄悄
    构建 static `libcoraza` 后在运行期失败），报错信息给出 `--dep 'libcoraza=variant:shared'`
    出路；
  - `phprt install nginx@1.31 --static --component coraza --dep 'libcoraza=variant:shared'`
    成功：nginx 本体编入 Coraza 模块，确认仍生成 `lib/phprt/libcoraza.so` 且运行期
    不因缺少 `libcoraza.so` 启动失败；
- nginx 1.29 / 1.30 至少跑 `plan`（是否真实编译按当时环境记录，不提前写成已通过）。

### 7.2 运行期烟测

- 最小自写规则：`load_module` + `coraza on` + `coraza_rules`（自写 `SecRule`）：
  正常请求 200，命中规则 403，error.log 有规则记录；
- CRS 4.32.0（沿用 `/tmp` 现有 CRS 源或重新解压）临时配置：`coraza.conf-recommended`
  （或覆盖必要指令的最小 conf）+ `crs-setup.conf` + `plugins/*-{config,before,after}.conf`
  + `rules/*.conf`，验证 SQLi/XSS/LFI/POST/UA 类请求 403、干净请求 200；
- `SecRuleEngine DetectionOnly`：攻击请求返回 200 且日志有命中；
- 检查 `coraza_delay_response_headers` 默认值下的 phase 4 响应行为，并记录与
  ModSecurity 的差异；不把 ModSecurity share 场景当作 Coraza 语法验证。

### 7.3 记录与边界

- 记录目录：`tests/ci/history/<时间>-nginx-coraza/`，包含 `test.sh` 和 `note.md`；
- 明确记录未测项：nginx 1.29 / 1.30 如只跑 plan 要写清；未测 `coraza-nginx` #173
  的 499 内存问题；未测 WebSocket/HTTP2/HTTP3 等；未测除 CRS 外的高级插件/规则翻译；
- strip：验证 phprt 对 Go `c-shared` 产物的 strip 不会破坏 `dlopen` 与 Go runtime；
  如破坏则记录并调整该依赖的处理。

## 8. 风险与未决点

| 风险 / 未决点 | 处理方式 |
| --- | --- |
| 上游 `coraza-nginx` 仍标注 Experimental；#173（499 时内存不释放）未关闭 | 方案记录，不修改上游；烟测只覆盖常规请求，不把“无内存泄漏”写成已验证 |
| Go module 首次下载依赖网络，`--offline` 不拦截 `go` | 复用现有 `GOPROXY` / `gocache` 机制；在 NGINX 手册写明与 FrankenPHP 相同的离线边界 |
| `libcoraza.so` 是 `dlopen` 加载，可能受 RUNPATH / strip / 运行期收集影响 | §6 列出的验证项必须实测；若 RUNPATH 不生效，按实际 loader 行为给出方案后再实现 |
| `--static` 下容易把 `libcoraza` 也切成纯静态 | bundle 锁定 `variant = "shared"`，并在静态烟测检查 `lib/phprt/libcoraza.so` 存在 |
| `-Wno-unused-function` 在连接器 `config` 中的注入位置 | 用真实 nginx `-Werror` 编译验证，不改产品全局 `--with-cc-opt` |
| `coraza.rule.no_regex_multiline` 构建标签的行为 | 作为默认标签并用 CRS 烟测验证；若 CRS 规则结果异常，记录后单独评估 |
| 1.29 / 1.30 未真实编译；clang / LTO 组合未验证 | 记录为边界；不提前声明支持矩阵以外的结果 |

## 9. 落地后要同步的现行文档

- `docs/manual/NGINX.md`：新增 `## N. Coraza：coraza` 章节（版本线、`libcoraza`
  依赖、`static`/`dynamic` 模式、安装命令、`nginx -V` / `modules/` 验证、最小配置、
  `libcoraza.so` 运行期加载说明、Go 模块下载边界、与 ModSecurity 配置差异提示）。
- `docs/plan/NGINX-MODULES.md`：在 §3.4 候选表补一行 `coraza` 指向本方案（不改变已有
  §3.3 / §4 历史记录）。
- `docs/README.md`：本方案从“未实现方案”移到已完成记录（文件名
  `history/completed/CORAZA-NGINX.md`）的索引，并按 README 规则更新。
- 本文件归档到 `docs/history/completed/CORAZA-NGINX.md`，写完成日期、commit 和现行
  文档入口；`tests/ci/history/<时间>-nginx-coraza/note.md` 记录实际验收。
- 不改 `packages/components/nginx/modsecurity/share/`；不为 Coraza 新增 share 配置包
  （若要做，另开方案）。

## 10. 实施顺序

1. 下载并核对 `libcoraza 1.9.0` / `coraza-nginx 0.23.0` tarball 的 sha256、文件布局、
   `config` 内容；确认 `go_env()` 能驱动 `go tool cgo -exportheader` 与 `go build
   -buildmode=c-shared/c-archive`。
2. 写 `packages/dep/libcoraza/` 的 `package.toml`、`source.toml`、`libcoraza.star`，
   在 `/tmp` 或项目构建树单独构建 shared/static 产物，检查头文件与 ELF。
3. 写 `packages/components/nginx/coraza/` 三件套（含 §3 的 `constraints`），并在
   nginx 1.31 上跑动态模块构建与 `load_module` + 最小规则烟测；验证 `libcoraza.so`
   加载路径。
4. 在三个 Product Bundle 登记组件/依赖线，验证 `plan` / 约束报错 / `--static` +
   `--dep 'libcoraza=variant:shared'` 构建；运行 CRS 4.32.0 烟测并记录结果。
5. 补 `tests/ci/history/<时间>-nginx-coraza/`、更新 `docs/manual/NGINX.md`，归档本方案
   并更新 `docs/README.md`；最后跑 `cargo test --bin phprt` 相关用例和
   `python3 scripts/check-docs.py check`。
