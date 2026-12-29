# Coraza nginx 接入方案

状态：已完成（2026-12-29，落地 commit `156229f`）。现行行为见
`docs/manual/NGINX.md` §7 和 `packages/components/nginx/coraza/`、
`packages/dep/libcoraza/`。

本文是 OWASP Coraza WAF 接入 nginx 的方案与落地记录。它复用现有 nginx 第三方模块管线
（`packages/components/nginx/`、三个 nginx Product Bundle、`docs/manual/NGINX.md`），
并利用已有 Go 工具支持（`packages/tools/go/`、`goruntime` / `gocache` / `goproxy`）。

## 1. 目标与边界

目标：

- 新增 dep `libcoraza`：把 OWASP Coraza 编成 C 库（`libcoraza.so`、
  `include/coraza/coraza.h`），供 nginx 连接器使用。
- 新增 nginx 组件 `coraza`：接入 `corazawaf/coraza-nginx`，产物
  `modules/ngx_http_coraza_module.so`；支持 `dynamic` 和 `static` 两种模块编入方式。
- 在 nginx 1.29 / 1.30 / 1.31 三个 Product Bundle 登记 `coraza` 版本线与 `libcoraza`
  依赖线；默认不加入 `[default_components]`，由用户通过 `--component coraza` 或
  `add nginx@<系列> coraza` 选用。
- 在 `docs/manual/NGINX.md` 新增 Coraza 使用章节，说明版本、两种模块模式、库加载方式、
  最小配置和验证命令。
- 真实构建和运行期烟测覆盖 nginx 1.31 的默认模式与 `--static`，测试记录放进
  `tests/ci/history/20261229-1752-nginx-coraza/`。

不做：

- 不把 CRS 规则或 `coraza.conf-recommended` 打进 phprt 安装树；运行时数据和配置由使用者
  维护。`packages/components/nginx/coraza/share/` 只放使用示例与本地 demo（后续追加），
  不改变本方案的模块边界。
- 不替换、不默认启用 `modsecurity`；不实现 Coraza 与 ModSecurity 的配置翻译。
- 不改动 Go 工具本身，不新增 Go 版本线：`libcoraza` 的 `go.mod` 要求 Go 1.26.0，
  现有 phprt 的 Go 1.27.4 / 1.27.5 已满足。

## 2. 上游事实（2026-12-29 核对）

| 项 | 事实 |
| --- | --- |
| 引擎库 | `corazawaf/libcoraza`，最新 tag `v1.9.0`（2026-12-22），版本线 `1.9` |
| 引擎库构建 | `go.mod` 要求 `go 1.26.0`；上游 `build.sh` 只有 `libtoolize` + `autoreconf`/`automake`/`autoconf`，但 GitHub archive tarball 没有预生成的 `configure`；`Makefile.am` 用 `go tool cgo -exportheader` 和 `go build -buildmode=c-shared` / `c-archive` 生成 `libcoraza.so` / `libcoraza.a` / `coraza/coraza.h` |
| 引擎库安装 | 上游 `make install` 的 `install-data-local` 依赖 `all check`，会先跑 `go test -race ./...` |
| CRS 相关构建标签 | 官方 `coraza-crs-docker` 用 `GOFLAGS=-tags=coraza.rule.no_regex_multiline` 构建，用于让 `@rx` 的 `^`/`$` 行为与 ModSecurity/CRS 对齐（coreruleset#3277） |
| nginx 连接器 | `corazawaf/coraza-nginx`，最新 tag `v0.23.0`（2026-10-15），版本线 `0.23`；上游仍标注为 “Experimental Connector” |
| 连接器要求 | `config` 用 `auto/feature` 检查 `coraza_is_response_body_accessible`，要求 `libcoraza >= 1.8.0`；`config` 需要 `-Wno-unused-function` 才能通过 nginx 的 `-Werror` |
| 连接器链接方式 | 只写 `ngx_module_libs="-ldl"` / `NGX_LD_OPT="-ldl"`，**不链接 `-lcoraza`**；`libcoraza.so` 在 worker `init_process`（fork 之后）里 `dlopen()` 加载 |
| 连接器配置指令 | `coraza on|off`（http/server/location）、`coraza_rules_file`、`coraza_rules`、`coraza_transaction_id`、`coraza_delay_response_headers`；上下文合并是父规则在前、子规则追加；`SecRemoteRules` 在 `nginx -t` 阶段被拒绝 |
| CRS 兼容性 | CRS 官方 Engine Integration Options 写明 Coraza 通过 100% 的 CRS v4 测试套件；但 Coraza 的 SecLang 是子集（`coraza.conf-recommended` 标注 `SecRequestBodyNoFilesLimit`、`SecUploadFileMode` 不支持） |
| 已知上游问题 | `coraza-nginx` #173（2026-11 报告，2026-12 仍打开）：客户端中断（nginx 499）时事务内存不释放，CRS + JSON body 场景约 12 MB/请求；报告版本为连接器 0.23.0 + libcoraza 1.8.0。本方案不修上游，作为已知风险 |

## 3. 版本线与依赖声明

| 包 | 类型 | 版本线 | 初始补丁 | 源 | 产物 |
| --- | --- | --- | --- | --- | --- |
| `libcoraza` | dep | `1.9` | `1.9.0` | `https://github.com/corazawaf/libcoraza/archive/refs/tags/v1.9.0.tar.gz` | `lib/libcoraza.so`、`include/coraza/coraza.h` |
| `coraza` | nginx component | `0.23` | `0.23.0` | `https://github.com/corazawaf/coraza-nginx/archive/refs/tags/v0.23.0.tar.gz` | `modules/ngx_http_coraza_module.so`（static 模式编入 nginx 本体） |

- `packages/components/nginx/coraza/package.toml` 声明 `series = ["1.29", "1.30",
  "1.31"]`，依赖 `libcoraza = ["1.9"]`。
- 三个 nginx Product Bundle 的 `[components]` 增加 `coraza = "0.23"`，`[deps]` 增加
  `libcoraza = "1.9"`；不把 `coraza` 写入 `[default_components]`。
- **`libcoraza` 只声明 shared 变体**。连接器运行期 `dlopen("libcoraza.so")`，从不链接
  `libcoraza.a`；按 phprt 的「dep 只声明一种变体时按声明构建」规则，`--static` 时主 unit
  请求 static 也会归一化为 shared，仍会构建并安装 `libcoraza.so`。
- 实施时确认：组件 `constraints` 的 `fact.dep` 必须在产品自身的依赖槽里
  （`src/recipe.rs` 的 `product_dep_slots`），而 `libcoraza` 是组件依赖、不属于 nginx
  产品的依赖槽；因此最终采用「dep 只声明 shared 变体」而不是为 `libcoraza` 强行加
  产品依赖槽，也不需要 `--dep 'libcoraza=variant:shared'`。

## 4. dep `libcoraza` 构建设计与实际实现

文件：`packages/dep/libcoraza/{package.toml,source.toml,libcoraza.star}`。

### 4.1 不依赖上游 autotools

源码 tarball 只有 `configure.ac` / `Makefile.am`，没有预生成的 `configure`；生成它需要
`automake` 和 `libtool`，而 phprt 的 `packages/tools/` 不包含它们。用 `script(...)`
直接执行上游 `Makefile.am` 里的 Go 命令：

```text
mkdir -p coraza {prefix}/lib {prefix}/include/coraza
go tool cgo -exportheader coraza/coraza.h libcoraza/coraza.go libcoraza/log.go
go build -buildmode=c-shared -o {prefix}/lib/libcoraza.so libcoraza/coraza.go libcoraza/log.go
install -D -m0644 coraza/coraza.h {prefix}/include/coraza/coraza.h
```

- 不调用上游 `make install`，避免 `install-data-local: all check` 触发
  `go test -race ./...`。
- `shared` 只声明 `lib/libcoraza.so`，不声明 static 变体；`artifacts` 声明
  `include/coraza/coraza.h`。
- `dep()` 没有 `env` 字段；Go 环境在命令前内联给出：`CGO_ENABLED=1`、
  `GOTOOLCHAIN=local`、`GOFLAGS=-tags=coraza.rule.no_regex_multiline`、
  `GOCACHE={build_root}/goruntime/gocache`、`GOMODCACHE={build_root}/goruntime/gomodcache`、
  `GOPATH={build_root}/goruntime/gopath`。`GOROOT` 由预编译 Go 按可执行文件位置推导；
  `GOPROXY` 由 phprt 的 goproxy 配置注入子进程环境。
- `tools = [tool("go", min = "1.27", probe = ["version"])]`；`toolchain` 声明
  `gcc` / `clang` 最低版本 8（与 nginx 产品对齐）；`lto = "off"`，避免向 Go 的 cgo
  注入 phprt 的 C/C++ LTO 参数。
- 构建标签 `coraza.rule.no_regex_multiline` 作为固定项：目标就是给 CRS 用，官方 CRS
  容器也用同一标签；实施后 CRS 4.32.0 烟测通过。

### 4.2 网络与离线边界

- 第一次构建需要 Go module proxy（`coraza/v3`、`libinjection-go`、`gjson` 等）；之后
  使用 `gocache = "local"` 时复用 `<build-dir>/gomodcache`，与 FrankenPHP/xcaddy 相同。
- `--offline` 只约束 phprt 自己的下载器，不阻止 `go` 访问网络；缓存为空时不能保证离线
  构建。此边界已在 `docs/manual/PHP.md` 的 Go 章节说明，NGINX 手册的 Coraza 节引用同一
  规则。

## 5. component `coraza` 构建设计与实际实现

文件：`packages/components/nginx/coraza/{package.toml,source.toml,coraza.star}`。

| 项 | 实现 |
| --- | --- |
| 模式 | `modes = ["static", "dynamic"]`；默认 `dynamic` |
| 产物 | `modules/ngx_http_coraza_module.so` |
| 依赖 | `needs = ["libcoraza"]` |
| 头文件路径 | 组件 `env` 设 `CPATH = "{dep:libcoraza}/include"`，让 `auto/feature` 探测和模块编译找到 `<coraza/coraza.h>`；不改产品的 `--with-cc-opt` |
| 编译警告 | 组件 `prepare` 在连接器 `config` 顶部插入 `CFLAGS="$CFLAGS -Wno-unused-function ..."` 和 `CC_TEST_FLAGS="$CC_TEST_FLAGS -Wno-unused-function"`，同时覆盖 `auto/feature` 探测和模块编译；幂等 |
| 链接 | 连接器只链接 `-ldl`，不链接 `-lcoraza` |
| 动态模块 | nginx `--add-dynamic-module=.../coraza`，加载 `modules/ngx_http_coraza_module.so` |
| 静态模块 | nginx `--add-module=.../coraza`，模块编入 nginx 本体；不改变 `libcoraza.so` 的运行期要求（见 §6） |

## 6. 运行期库加载与 rpath

- 连接器没有 `DT_NEEDED: libcoraza.so`，只有 `dlopen("libcoraza.so", RTLD_NOW | RTLD_LOCAL)`
  （worker `init_process` 里，fork 之后执行）；`libcoraza` 只构建 shared 变体。
- 组件 `needs = ["libcoraza"]`，phprt 的 `deploy_libs` 按依赖图把 shared 依赖复制到安装树
  `lib/phprt/libcoraza.so`；模块 rpath 为 `$ORIGIN/../lib/phprt`。
- 实测 worker 日志出现
  `coraza: libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)`，模块 `DT_NEEDED` 只有
  `libc.so.6`，rpath 为 `$ORIGIN/../lib/phprt`。
- `--static` nginx：Coraza 模块编入本体（`nginx -V` 为 `--add-module`，不生成模块 `.so`），
  但 `lib/phprt/libcoraza.so` 仍存在并被 `dlopen`，`sbin/nginx` 不链接 `libcoraza`；
  不需要额外 `--dep` 参数。
- `libcoraza.so` 是 Go `c-shared` 产物（约 17 MB），依赖只有 `libresolv.so.2` /
  `libc.so.6`；`dlopen` 能正常加载（文件权限为 0644，不要求执行位）。

## 7. 测试与验收

测试脚本和记录：`tests/ci/history/20261229-1752-nginx-coraza/`（`test.sh`、`matrix-test.sh`、`note.md`）。

已实测通过：

- `plan`：nginx 1.29 / 1.30 / 1.31 都解析出 `component:coraza`、`dep:libcoraza`
  （shared）和 `tool:go`；`--static` 下 `coraza` 模块为 static，但 `libcoraza` 仍为
  shared。
- nginx 1.31 dynamic 安装：`nginx -V` 有 `--add-dynamic-module=.../coraza`；
  `modules/ngx_http_coraza_module.so` 和 `lib/phprt/libcoraza.so` 存在；模块 rpath 正确、
  `DT_NEEDED` 不含 `libcoraza`。
- 最小自写规则：`GET /` 200，`GET /?q=attack` 403，日志确认
  `libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)`。
- `SecRuleEngine DetectionOnly`：攻击返回 200，JSON 审计日志含 `[id "1001"]`。
- OWASP CRS 4.32.0 + `coraza.conf-recommended`：正常请求 200；SQLi / XSS / LFI /
  POST SQLi / `sqlmap` User-Agent 均 403；JSON 审计日志含 `942100`、`949110` 等规则 id。
- `--static` 安装与烟测：`nginx -V` 为 `--add-module=.../coraza`，无模块 `.so`，
  `lib/phprt/libcoraza.so` 存在，不链接 libcoraza 的静态 nginx 正常返回 200 / 403。
- 编译器 / LTO 矩阵（`matrix-test.sh`）：
  - clang 21.1.8 + LTO（dynamic）：`state.compiler.family = clang`、`binutils = llvm`、
    LTO 开启，产品日志有 `-flto=thin`，`nginx -V` 为 `built by clang`，烟测 200 / 403；
  - clang + LTO + `--static`：`--add-module`，无模块 `.so`，`lib/phprt/libcoraza.so`
    存在且 `dlopen` 成功，烟测 200 / 403；
  - gcc + `--no-lto`（dynamic）：`lto.product.enabled = false`，产品日志不含
    `-flto`，烟测 200 / 403；
  - 默认 gcc + LTO：断言 `compiler.family = gcc`、`lto.product.enabled = true`、
    产品日志有 `-flto=auto`。
- `cargo test --bin phprt strip`：22 项通过。

### 7.1 实施中顺带修复的 Strip 问题

默认 Platform Bundle 开启 Build Environment Strip，`go` 工具前缀里有上游自带的
testdata：

- `src/debug/elf/testdata/gcc-riscv64-linux-exec` 等异构架构 ELF：宿主 `strip`
  报 `Unable to recognise the format`。`src/strip.rs` 现在只处理本机架构 ELF
  （`host_elf_machine` 对比 `e_machine`），异构 ELF 跳过。
- Go testdata 里还有旧格式/非标准 `.a`（如 `test_go1.11_999b.a`）：`archive_bitcode_members`
  解析失败时原来直接报错；现在记录 `strip: ... 跳过` 到构建日志并跳过，不中断工具安装。

这两处是 `go` 工具在 strip 默认开启时能完成安装的必要修复，已在
`packages/tools/go` 的构建与 `test.sh` 中实际验证。

### 7.2 未测项

- nginx 1.29 / 1.30 只跑 `plan`，未真实编译；
- 未测 `coraza-nginx` #173 的 499 内存问题；未测 WebSocket/HTTP2/HTTP3；
- 未用 go-ftw 跑 CRS 全量回归；Coraza 的 SecLang 子集差异（如
  `SecRequestBodyNoFilesLimit`）未做逐项测试；
- Go 模块首次下载需要网络（测试时通过 `HTTPS_PROXY` 访问 Go module proxy）。

## 8. 风险与后续

| 风险 / 未决点 | 说明 |
| --- | --- |
| 上游 `coraza-nginx` 仍标注 Experimental；#173 未关闭 | 方案不修改上游；生产使用前按上游版本评估 |
| Go module 首次下载依赖网络，`--offline` 不拦截 `go` | 复用现有 `GOPROXY` / `gocache` 机制；手册写明与 FrankenPHP 相同的离线边界 |
| `coraza.rule.no_regex_multiline` 固定构建标签 | 改变所有使用该库用户的 `@rx` 行为；当前按 CRS 目标固定开启，手册已说明 |
| 1.29 / 1.30 未真实编译 | 记录为边界；不提前声明支持矩阵以外的结果 |
| clang + LTO、gcc + `--no-lto` 已实测 | dynamic 与 static 的 clang + LTO、gcc `--no-lto` 均通过 200/403 烟测，详见 `matrix-test.sh` |

## 9. 已同步的现行文档

- `docs/manual/NGINX.md` §7 新增 Coraza 章节（版本线、`libcoraza` 依赖、
  `static`/`dynamic` 模式、安装命令、验证命令、最小配置、`libcoraza.so` 运行期加载、
  Go 模块网络边界、与 ModSecurity 配置差异）。
- `docs/plan/NGINX-MODULES.md` §1 组件列表与 §3.4 补充 Coraza 已完成说明并链接本文。
- `docs/README.md` 将本文从“未实现方案”移到已完成记录的“常用直达”。
- `packages/components/nginx/coraza/share/`：后续按用户要求补充使用示例与测试脚本
  （`NOTES.md`、`nginx.conf.example`、`nginx-proxy.conf.example`、`coraza.conf.example`、
  `coraza-crs.conf.example`、`coraza-api-json.conf.example`、
  `coraza-upload-php.conf.example`、`demo.sh`、`php-demo.sh`、`security-regression.sh`）：
  - `demo.sh`：minimal / DetectionOnly / CRS 4.32.0，dynamic 与 static 树均 13 项 PASS；
  - `security-regression.sh`：CRS 4.32 安全回归（SQLi 多参数、上传尾部 `\`/`:`、Unicode
    文件名）10 项 PASS；
  - `php-demo.sh`：nginx + Coraza + PHP 8.5.14 内置 server，覆盖 JSON API 策略/解析限制、
    上传 / PHP2Shell 虚拟补丁，断言被拦截请求未到达 PHP；dynamic 与 static 树均 36 项 PASS。
- 本文归档到 `docs/history/completed/CORAZA-NGINX.md`。
- `tests/ci/history/20261229-1752-nginx-coraza/note.md` 记录实际验收。
