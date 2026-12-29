一次性记录，不作实施依据；现行行为见 `docs/manual/NGINX.md` 第 7 节，
方案见 `docs/history/completed/CORAZA-NGINX.md`。

# Coraza nginx 接入验证（coraza-nginx 0.23.0 + libcoraza 1.9.0）

`tests/ci/history/20261229-1752-nginx-coraza/test.sh` 在临时根里跑完整流程，
最后一次运行输出 `ALL PASS`（exit 0）；
`tests/ci/history/20261229-1752-nginx-coraza/matrix-test.sh` 跑编译器 / LTO 矩阵，
输出 `ALL PASS`（exit 0）。运行命令：

```sh
HTTPS_PROXY=http://127.0.0.1:10808 \
HTTP_PROXY=http://127.0.0.1:10808 \
P=/home/z/.cargo/target/debug/phprt \
CRS_SRC=/tmp/opencode/crs/coreruleset-4.32.0 \
CORAZA_CONF=/tmp/opencode/coraza-src/coraza.conf-recommended \
bash tests/ci/history/20261229-1752-nginx-coraza/test.sh
```

前置条件：

- `downloads` 里有 Go 1.27.5 预编译包、nginx 1.31.11、pcre2 10.49、zlib-ng 2.3.3、
  openssl 3.5.10、libxcrypt 4.5.2 等 phprt 管理的源码包；
- `libcoraza v1.9.0` 和 `coraza-nginx v0.23.0` 归档已由 phprt 下载并校验 sha256；
- 首次构建需要访问 Go module proxy（测试时通过 `HTTPS_PROXY` 访问
  `proxy.golang.org`；之后复用 `<build>/goruntime/gomodcache`）；
- `coraza.conf-recommended` 取 Coraza `v3.9.0` 的
  `https://raw.githubusercontent.com/corazawaf/coraza/v3.9.0/coraza.conf-recommended`；
  CRS 取 `coreruleset-4.32.0` 源码包；两者都不进 phprt 安装树。

## 覆盖内容

1. **plan**：nginx 1.29 / 1.30 / 1.31 都解析出 `component:coraza`、`dep:libcoraza`
   （shared）和 `tool:go`；`--static` 下 `component:coraza` 为 static 而
   `dep:libcoraza` 仍为 shared。
2. **dynamic 安装**（`install nginx@1.31 --component coraza --offline --parallel 8`）：
   - `nginx -V` 有 `--add-dynamic-module=.../coraza`；
   - `modules/ngx_http_coraza_module.so` 存在，`RPATH` 为
     `$ORIGIN/../lib/phprt`，`DT_NEEDED` 只有 `libc.so.6`（不含 `libcoraza`）；
   - `lib/phprt/libcoraza.so` 存在，`ldd` 无 `not found`（只链 `libresolv.so.2` /
     `libc.so.6`）。
3. **最小规则烟测**：`coraza on` + `coraza_rules` 内联规则
   `SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log,msg:test attack"`
   → `GET /` 200、`GET /?q=attack` 403；worker 日志：
   `coraza: libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)`。
4. **DetectionOnly**：同一规则 `SecRuleEngine DetectionOnly` → 攻击返回 200；
   `SecAuditLogFormat JSON` 审计日志含 `[id "1001"]`。
5. **CRS 4.32.0**：`coraza.conf-recommended`（把 `SecRuleEngine On` 放在后面覆盖）+
   `crs-setup.conf` + `plugins/*-{config,before,after}.conf` + `rules/*.conf`；
   687 条规则加载。正常请求 200；SQLi（`?id=1' or '1'='1`）、XSS
   （`?q=<script>alert(1)</script>`）、LFI（`../../../../etc/passwd`）、POST SQLi
   （`user=admin'--`）、`-A sqlmap/1.8` 均 403。JSON 审计日志为合法 JSON lines，
   `messages[].error_message` 含规则 id `942100`、`949110` 等。
6. **`--static`**（独立根，复制 dynamic 的 `gomodcache`）：
   `install nginx@1.31 --component coraza --static --offline --parallel 8` 成功；
   `nginx -V` 为 `--add-module=.../coraza`，没有模块 `.so`；`lib/phprt/libcoraza.so`
   仍存在；`ldd sbin/nginx` 不含 libcoraza；不写 `load_module` 的配置烟测 200 / 403，
   日志同样确认 `dlopen libcoraza 1.9.0`。
7. **strip 回归**：`cargo test --bin phprt strip` 22 项通过。

## 编译器 / LTO 矩阵（`matrix-test.sh`）

| 场景 | 状态检查 | 真实构建与烟测 |
| --- | --- | --- |
| A. clang + LTO dynamic | `state.compiler.family = clang`、`binutils = llvm`、`lto.product.enabled = true`；`nginx -V` 为 `built by clang 21.1.8`、`--add-dynamic-module=.../coraza`；产品日志有 `-flto=thin` | 200 / 403；模块和 `lib/phprt/libcoraza.so` 存在；日志有 `dlopen libcoraza 1.9.0` |
| B. clang + LTO `--static` | 同上，`nginx -V` 为 `--add-module=.../coraza`，无模块 `.so`；`sbin/nginx` 不链接 libcoraza；产品日志有 `-flto=thin` | 200 / 403；`lib/phprt/libcoraza.so` 仍存在并 `dlopen` 成功 |
| C. gcc + `--no-lto` dynamic | `compiler.family = gcc`、`lto.product.enabled = false`；产品日志不含 `-flto` | 200 / 403；模块和 `lib/phprt/libcoraza.so` 存在并 `dlopen` 成功 |

`test.sh` 的默认 gcc dynamic 构建也额外断言了 `compiler.family = gcc`、
`lto.product.enabled = true`、`lto.build_environment.enabled = true`，产品日志有
`-flto=auto`。`--static` 时 `libcoraza` 仍按 shared 变体构建（不随 `--static` 切静态）。

## 实现要点与偏差

- `libcoraza` 的 GitHub archive tarball 没有 `configure`（只有 `configure.ac` /
  `Makefile.am`），生成它需要 automake / libtool（phprt 的 `packages/tools` 没有）；
  dep recipe 用 `script` 直接执行上游的 `go tool cgo -exportheader` 和
  `go build -buildmode=c-shared`，不调用会触发 `go test -race` 的 `make install`。
- `dep()` 没有 `env` 字段；dep 命令内联设置 `CGO_ENABLED=1`、`GOTOOLCHAIN=local`、
  `GOFLAGS=-tags=coraza.rule.no_regex_multiline`、`GOCACHE`/`GOMODCACHE`/`GOPATH`
  （放 `<build>/goruntime/`），`GOROOT` 由预编译 Go 按可执行文件位置推导，`GOPROXY`
  由 phprt 的 goproxy 配置注入。
- 方案评审时曾设计为「libcoraza 声明 shared + static，组件用 `constraints` 禁止
  static」。实际加载校验发现：组件 `constraints` 的 `fact.dep` 必须在产品自身的依赖槽里
  （`src/recipe.rs::product_dep_slots`），`libcoraza` 是组件依赖不在 nginx 产品依赖槽；
  改为让 `libcoraza` 只声明 shared 变体：phprt 的「只声明一种变体按声明构建」规则在
  `--static` 下仍构建 shared `libcoraza.so`，效果相同且不用加产品依赖槽或额外 CLI 参数。
- 连接器 `config` 没有 `CORAZA_INC` 类变量：组件 `env` 用 `CPATH` 提供头文件目录；
  `-Wno-unused-function` 由 `prepare` 同时加到 connector `config` 的 `CFLAGS` 和
  `CC_TEST_FLAGS`（只加 `CFLAGS` 不覆盖 `auto/feature` 探测；只加 `--with-cc-opt` 会被
  产品已有的单值选项覆盖）。
- 默认 Fedora 43 Platform Bundle 开启 Build Environment Strip；Go 工具前缀里带
  `testdata/gcc-riscv64-linux-exec` 等异构架构 ELF 和旧格式 `.a`，首次构建在
  `finish_tool` 的 strip 阶段失败。`src/strip.rs` 增加两处跳过：
  - `classify` 只处理本机架构 ELF（`host_elf_machine` 对比 `e_machine`）；
  - `scan_dir` 遇到 `archive_bitcode_members` 无法解析的 `.a`（Go testdata 的
    `test_go1.11_999b.a`）时把原因写进 notes 并跳过。
  修复后 `go` 工具默认 strip 正常完成，`cargo test --bin phprt strip` 22 项通过。

## 未测 / 边界

- nginx 1.29 / 1.30 只跑 `plan`，未真实编译；
- 未测 `coraza-nginx` #173（客户端 499 时内存不释放，报告版本 0.23.0 + libcoraza 1.8.0）；
- 未测 WebSocket / HTTP2 / HTTP3、上传/大请求体、响应体检查、自定义插件；
- 未用 go-ftw 跑 CRS 官方全量回归；Coraza 的 SecLang 子集差异（例如
  `SecRequestBodyNoFilesLimit`、`SecUploadFileMode` 不支持）未逐项测试；
- `lib/phprt/libcoraza.so` 权限为 0644（Go `c-shared` 产物经 phprt 复制），`ldd`
  会打印“没有执行权限”的提示，但 `dlopen` 加载和全部烟测正常。
