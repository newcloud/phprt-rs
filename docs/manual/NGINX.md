# nginx 手册

这篇只写 nginx 专用的安装、编译模块和第三方模块。通用的下载、离线、代理、全局安装、
输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

nginx 不生成项目入口。安装完成后直接使用安装树里的二进制：

```bash
phprt install nginx@1.29
.phprt/nginx-1.29.8/sbin/nginx -V
```

当前 catalog 的 1.29、1.30、1.31 线分别对应 1.29.8、1.30.8、1.31.10。安装树按
`.phprt/nginx-<补丁>/` 区分；同时装多个系列时各用各的树。默认 Tag `nginx` 的
State / 构建根 / 文件锁沿用旧路径（`.phprt/nginx-1.29/`、
`.phprt/build/build-nginx@1.29/`、`product-nginx@1.29.lock`）；之后新增非默认 Tag
时使用 `{product}-{tag}` 作为安装目标和路径前缀。

nginx 默认启用 `xcrypt` feature 引入 libxcrypt，并由 bundle 的
`[dep_options.libxcrypt."4.5"] variant = "static"` 静态链接；其余依赖保持 shared。用
`--feature=-xcrypt` 关闭后改用系统 libcrypt，用
`--dep 'libxcrypt=variant:shared'` 可测试 shared 变体。

## 1. 编译模块：`--modules`

`--modules` 选的是 nginx 本体的上游编译模块，不是第三方动态模块。当前 1.29 系列
声明了三个：

| 条目 | configure 参数 |
| --- | --- |
| `http_ssl` | `--with-http_ssl_module` |
| `http_v2` | `--with-http_v2_module` |
| `http_stub_status` | `--with-http_stub_status_module` |

bundle 默认全选：

```toml
# bundles/product/nginx/nginx@1.29.toml
[modules]
default = ["http_ssl", "http_v2", "http_stub_status"]
```

只编其中一部分：

```bash
phprt install nginx@1.29 --modules="http_ssl,http_v2"
```

- 列出的条目才会生成对应的 `--with-*`；nginx 上游没有对应的 `--without-*`，未列出的
  条目不生成参数，也不会编译进去。
- 选择优先级是 `--modules` > `state.sections.modules` > bundle 的 `[modules] default`。
- `--modules` 在 `install` / `update` / `plan` 上接收；`add` / `remove` 沿用 state 里的
  选择。
- 已装过再改模块选择时，按命令提示处理；需要覆盖已有安装树时加 `--reinstall`。

## 2. 第三方模块：`lua-nginx-module`

`lua-nginx-module` 是 external 组件，默认用 `dynamic` 方式，产物是 `modules/*.so`。
也支持编进 nginx 本体：`mode:static` 走 `--add-module`，不生成 `modules/*.so`，
`nginx -V` 里能看到 `--add-module=...`；`--static` 会默认选中它。
static 时模块和本体是同一个链接单元，pcre2 可以静态链接（本章下面的 pcre2 约束
只对 `dynamic` 生效）。
它依赖 LuaJIT，以及 lua-resty-core / lua-resty-lrucache；这些依赖由 recipe 声明，不需要
手工安装。两个 Lua 库装进各自的 opt 前缀，安装阶段复制到产品树的
`share/lua/5.1/{resty,ngx}`；`lua-nginx-module` 在创建 Lua VM 时把
`<nginx 安装目录>/share/lua/5.1/?.lua` 加到默认 `package.path` 最前面（目录取运行时的
`cycle->prefix`，跟随 `-p`），所以直接启动 `sbin/nginx` 就能 `require "resty.core"`，
不需要设置 `LUA_PATH` 或改配置。自己在 `lua_package_path` 里用 `;;` 时会回落到这个
默认路径；写死路径且不用 `;;` 时按自己的配置覆盖。`share/lua/5.1` 由 phprt 管理，
不要手改；产品树根的 `.phprt-files.json` 记录部署的目录。

lua-nginx-module 的补丁号和 lua-resty-core 一一对应：`resty.core` 启动时用相等判断
校验 `ngx_lua_version`。当前 catalog 提供的是 lua-nginx-module `0.10.29` 配
lua-resty-core `0.1.32`；`0.10.31` 需要 lua-resty-core `0.1.34rc3`（上游只有 RC），
稳定版出来前没有收进 catalog。升级时两条线要一起改，只改一边会有
`ngx_http_lua_module 0.10.29 required` 这类启动错误。

dynamic 模块只能从 nginx 本体的动态符号表解析外部符号，而模块的 `ngx.re` 直接调用
pcre2 的 DFA 接口。所以 recipe 声明了一条约束：

```python
constraints = [
    conflicts(
        id = "pcre2-dynamic-module",
        when = {"mode": "dynamic"},
        fact = {"unit": "parent", "dep": "pcre2", "variant": "static"},
        reason = "…",
    ),
]
```

`--static` 让 pcre2 变成 static 时，`plan` / `install` 直接报错（`error[pcre2-dynamic-module]`）
并提示改用 `mode:static` 或去掉 `--static`，不会把 pcre2 悄悄换成 shared。默认安装
（无 `--static`）本来就链 shared pcre2，天然满足这条声明；`plan` 的 `constraints` 段会
显示它。pcre2 静态编进 nginx 时，链接器不会抽入 nginx 没用到的
`pcre2_dfa_match_8`，模块加载会报 `undefined symbol`。

首次安装或当前项目还没装过 nginx 时，两步走：

```bash
phprt add nginx@1.29 lua-nginx-module     # 写进方案
phprt install nginx@1.29                  # 编译 nginx 和模块
```

已经装过 nginx 时，`add` 会把组件写进方案并立即增量构建，不需要再跑 `install`。

验证：

```bash
.phprt/nginx-1.29.8/sbin/nginx -V
ls .phprt/nginx-1.29.8/modules/
```

`nginx -V` 会打印本体的版本、编译参数和 `--add-dynamic-module=...` 一类的路径；
`modules/` 下应出现对应的 `.so`。

## 3. Brotli：`ngx-brotli`

`ngx-brotli` 提供 `ngx_http_brotli_filter_module` 和 `ngx_http_brotli_static_module`，
支持 `static` 和 `dynamic` 两种方式；不写 `mode` 时按 external 组件的默认值走
`dynamic`。它依赖 `brotli`（仓库里的依赖槽，库名 Brotli），由 recipe 的 `needs` 引入。

持久加入当前项目：

```bash
phprt add nginx@1.29 ngx-brotli
phprt install nginx@1.29
```

安装或升级时一起加入：

```bash
phprt install nginx@1.29 --component ngx-brotli
```

`--component` 参与本次构建，`install` / `update` 成功后随最终方案写进 `state.components`；
只预览用 `plan --component`，不写状态。长期保留（增量构建）用 `add`。

## 4. geoip2：`ngx-geoip2`

`ngx-geoip2` 是 `leev/ngx_http_geoip2_module` 3.x（当前 3.4），提供 `geoip2`、
`geoip2_proxy` 等指令，从 MaxMind GeoIP2 / GeoLite2 `.mmdb` 数据库查国家、城市、
ASN 等字段。依赖仓库里的 `libmaxminddb` 1.14（bundle 的 `[deps]` 已写默认线），
支持 `static` 和 `dynamic` 两种方式；不写 `mode` 时按 external 组件的默认值走
`dynamic`，产物是 `modules/ngx_http_geoip2_module.so`。

已经装过 nginx 时，`add` 直接写入方案并增量重编，不需要再跑 `install`：

```bash
phprt add nginx@1.31 ngx-geoip2
```

当前项目还没装过 nginx 时，`add` 只记方案，随后还要跑 `install`：

```bash
phprt add nginx@1.31 ngx-geoip2
phprt install nginx@1.31
```

安装或升级时一起加入：

```bash
phprt install nginx@1.31 --component ngx-geoip2
```

验证：

```bash
.phprt/nginx-1.31.11/sbin/nginx -V        # 有 --add-dynamic-module=.../ngx-geoip2
ls .phprt/nginx-1.31.11/modules/          # 有 ngx_http_geoip2_module.so
```

上游 `config` 用 `auto/feature` 检查 `-lmaxminddb`，不读 pkg-config；recipe 用
`CPATH` / `LIBRARY_PATH` 把 `libmaxminddb` 的头文件和库目录传给 configure，没有追加
`--with-cc-opt`。nginx 没启用 stream 时上游只编 http 模块，不生成
`ngx_stream_geoip2_module.so`。

`.mmdb` 数据库、`geoip2` 指令配置和数据更新（如 `geoipupdate`）由使用者维护；
phprt 只负责把模块编进安装树。

## 5. naxsi：`naxsi`

`naxsi` 是 `wargio/naxsi` 1.8（`nbs-system/naxsi` 的继任仓库）提供的 WAF 模块，
产物是 `modules/ngx_http_naxsi_module.so`。它依赖 dep `libinjection` 4（做 SQLi /
XSS 检测），由 recipe 的 `needs` 引入；支持 `static` 和 `dynamic`，默认 `dynamic`。

已经装过 nginx 时，`add` 直接写入方案并增量重编，不需要再跑 `install`：

```bash
phprt add nginx@1.31 naxsi
```

当前项目还没装过 nginx 时，`add` 只记方案，随后还要跑 `install`：

```bash
phprt add nginx@1.31 naxsi
phprt install nginx@1.31
```

安装或升级时一起加入：

```bash
phprt install nginx@1.31 --component naxsi
```

验证：

```bash
.phprt/nginx-1.31.11/sbin/nginx -V        # 有 --add-dynamic-module=.../naxsi
ls .phprt/nginx-1.31.11/modules/          # 有 ngx_http_naxsi_module.so
```

上游的模块 `config` 在 `naxsi_src/config`，不在源码树根；组件 `prepare` 把它和
`*.c` / `*.h` 平铺到根，nginx 的 `--add-dynamic-module` 才能找到。上游 release
tarball 不含 `libinjection` 子模块，靠 pkg-config 找到 dep 里的 `libinjection.pc`。
`naxsi_core.rules` 和站点白名单由使用者维护，phprt 只负责把模块编进安装树。

## 6. ModSecurity v3：`modsecurity`

`modsecurity` 是 `owasp-modsecurity/ModSecurity-nginx` 1.0.6 连接器，产物是
`modules/ngx_http_modsecurity_module.so`；引擎库是依赖 `libmodsecurity` 3.0.19
（`owasp-modsecurity/ModSecurity`，C++17，强制依赖 `yajl` 和 `pcre2`）。支持
`static` 和 `dynamic`，默认 `dynamic`；`--static` 时模块编进 nginx 本体，
libmodsecurity 及其依赖静态链接，nginx 运行时只动态依赖系统运行时库
（libstdc++ / libm / libgcc_s / libc）。

已经装过 nginx 时，`add` 直接写入方案并增量重编，不需要再跑 `install`：

```bash
phprt add nginx@1.31 modsecurity
```

当前项目还没装过 nginx 时，`add` 只记方案，随后还要跑 `install`：

```bash
phprt add nginx@1.31 modsecurity
phprt install nginx@1.31
```

安装或升级时一起加入：

```bash
phprt install nginx@1.31 --component modsecurity
```

### 可选库 feature

`libmodsecurity` 的可选库都是 dep feature，打开时用逗号 `,` 分隔写 feature 名，
`libmodsecurity` 的 feature 通过组件转发：

```bash
phprt install nginx@1.31 \
  --component 'modsecurity=dep:libmodsecurity[maxmind,ssdeep,lmdb,lua,curl,libxml2]'
```

也可以直接对 dep 槽写：`--dep 'libmodsecurity=feature:[maxmind,ssdeep]'`。

没打开的 feature 会在 configure 里传 `--without-X`，避免上游 `MSC_CHECK_LIB` 探测到
宿主系统里的同名库悄悄编进去。

**默认方案**：nginx 的三个 product bundle（`bundles/product/nginx/nginx@1.29|1.30|1.31.toml`）
通过 `[dep_options.libmodsecurity."libmodsecurity@3.0"] features` 写死了默认 feature，取 Fedora 43 的
`libmodsecurity` 打包（spec 里 `%configure --with-lmdb --with-pcre2 --without-pcre`，
BuildRequires 含 ssdeep / libmaxminddb / libxml2 / lmdb / libcurl）为参考：默认
`ssdeep` / `lmdb` / `maxmind` / `curl` / `libxml2` 打开，`lua`（`SecLuaEngine`）
保持 opt-in（Fedora 未启用）。想换掉默认就显式写 feature 覆盖，临时关闭写 `-name`：

```bash
phprt install nginx@1.31 \
  --component 'modsecurity=dep:libmodsecurity[-curl,-ssdeep]'
```

| feature | 依赖（bundle `[deps]` 已有线） | 编译进去的能力 |
| --- | --- | --- |
| `ssdeep` | `ssdeep` 2.14 | `@fuzzyHash` 操作符 |
| `lmdb` | `lmdb` 1.0 | 集合持久化后端（跨 worker、重启保留） |
| `lua` | `luajit` 2.1 | `SecLuaEngine` / 规则中的 Lua |
| `maxmind` | `libmaxminddb` 1.14 | `@geoLookup` 的 GeoIP2 / GeoLite2（`.mmdb`） |
| `curl` | `libcurl` 8.24 | `SecRemoteRules` 远程规则下载 |
| `libxml2` | `libxml2` 2.15 | `@validateDTD` / `@validateSchema` |

旧的 GeoIP v1（`.dat`）不做，`configure` 里固定 `--without-geoip`。

验证：

```bash
.phprt/nginx-1.31.11/sbin/nginx -V        # 有 --add-dynamic-module=.../modsecurity
ls .phprt/nginx-1.31.11/modules/          # 有 ngx_http_modsecurity_module.so
```

最小配置：

```nginx
load_module modules/ngx_http_modsecurity_module.so;

server {
    modsecurity on;
    modsecurity_rules '
      SecRuleEngine On
      SecRequestBodyAccess On
      SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log"
    ';
    location / { root /var/www/html; index index.html; }
}
```

规则文件（`modsecurity.conf`、OWASP CRS）由使用者维护，phprt 只负责把连接器和
引擎库编进安装树。用上游 `modsecurity.conf-recommended` 时它里面有一行
`SecUnicodeMapFile unicode.mapping 20127`，需要把 ModSecurity 源码自带的
`unicode.mapping` 放到 nginx 启动目录（或写绝对路径），否则 `nginx -t` 报
`Failed to locate the unicode map file`。

`packages/components/nginx/modsecurity/share/` 是按官方文档/实战教程整理的使用配置包：
`config.env.example`、`install-crs.sh`、`deploy.sh`（使用方式示例，只渲染配置并打印
命令，不自动部署）、`demo.sh`（`/tmp` 下逐场景自测）和 `scenarios/`（10 个可配置场景：
自写规则、CRS 基线、DetectionOnly 观察、误报排除、阈值、PL、采样、响应体检查、
REST API、插件加载顺序）。另有 `security-regression.sh`（CRS 4.32/4.25.3 安全回归）、
`php-demo.sh`（与真实 PHP 后端的 JSON API / 上传 / PHP2Shell 缓解联合测试）及对应
`modsec-api-json.conf.example`、`modsec-upload-php.conf.example`、`nginx-proxy.conf.example`。
用法、教程依据表和实测结果见 `share/NOTES.md`。

## 7. Coraza：`coraza`

`coraza` 是 `corazawaf/coraza-nginx` 0.23.0 连接器（上游仍标注 Experimental
Connector），产物是 `modules/ngx_http_coraza_module.so`；引擎库是依赖 `libcoraza`
1.9.0（`corazawaf/libcoraza`，用 Go cgo 编成 `libcoraza.so`）。支持 `static` 和
`dynamic`，默认 `dynamic`。

Go 工具由 phprt 准备：宿主 `go` 满足 `>= 1.27` 时优先用宿主，否则下载官方预编译包；
`libcoraza` 的 `go.mod` 要求 Go 1.26.0，现有 Go 1.27 线满足。Go 模块依赖走
`GOPROXY`，第一次构建需要网络（边界与 [PHP.md](PHP.md) §3.9 相同；之后复用
`gocache = "local"` 的 module cache）。

已经装过 nginx 时，`add` 直接写入方案并增量重编：

```bash
phprt add nginx@1.31 coraza
```

当前项目还没装过 nginx 时，`add` 只记方案，随后还要跑 `install`：

```bash
phprt add nginx@1.31 coraza
phprt install nginx@1.31
```

安装或升级时一起加入：

```bash
phprt install nginx@1.31 --component coraza
```

验证：

```bash
.phprt/nginx-1.31.11/sbin/nginx -V        # 有 --add-dynamic-module=.../coraza
ls .phprt/nginx-1.31.11/modules/          # 有 ngx_http_coraza_module.so
ls .phprt/nginx-1.31.11/lib/phprt/libcoraza.so
```

### 运行期库加载与 `--static`

`coraza-nginx` 不在编译期链接 `libcoraza`：worker 在 `init_process`（fork 之后）
用 `dlopen("libcoraza.so")` 加载它。因此：

- `libcoraza` 只构建 shared 变体，phprt 把它装到安装树的 `lib/phprt/`；模块的
  rpath `$ORIGIN/../lib/phprt` 让 `dlopen` 找到它。`modules/ngx_http_coraza_module.so`
  的 `DT_NEEDED` 不包含 `libcoraza`。
- `--static` 时 Coraza 模块编入 nginx 本体（`nginx -V` 显示 `--add-module=.../coraza`，
  不再生成模块 `.so`），但运行期仍需要 `lib/phprt/libcoraza.so`；phprt 仍会构建并
  安装它，不需要额外参数。`sbin/nginx` 本身不链接 `libcoraza`。
- `coraza-nginx` 的 `config` 需要 `-Wno-unused-function` 才能通过 nginx 的 `-Werror`；
  recipe 在 `prepare` 里把它加到 connector 的编译参数，并把 `libcoraza` 头文件路径
  放进编译环境，不需要手动改 nginx 配置。

最小配置（dynamic；static 编译的 nginx 去掉 `load_module` 行）：

```nginx
load_module modules/ngx_http_coraza_module.so;

server {
    coraza on;
    coraza_rules '
      SecRuleEngine On
      SecRequestBodyAccess On
      SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log"
    ';
    location / { root /var/www/html; index index.html; }
}
```

也可以用 `coraza_rules_file /path/to/coraza-main.conf;` 从文件加载规则；连接器的
指令是 `coraza`、`coraza_rules_file`、`coraza_rules`、`coraza_transaction_id`、
`coraza_delay_response_headers`，`SecRemoteRules` 在 `nginx -t` 阶段会被拒绝。

规则和引擎配置由使用者维护：Coraza 使用自己的 `coraza.conf-recommended` 和 OWASP CRS
（CRS 4.32.0 实测 SQLi/XSS/LFI/POST/参数与扫描器 UA 拦截通过）。Coraza 的 SecLang 是
ModSecurity 的子集，部分指令不支持（例如 `SecRequestBodyNoFilesLimit`、
`SecUploadFileMode`），不要直接照搬 `modsecurity.conf-recommended`。

`packages/components/nginx/coraza/share/` 是按官方文档、官方 demo 和实战教程整理的
使用示例与本地 demo：`nginx.conf.example`、`nginx-proxy.conf.example`、
`coraza.conf.example`、`coraza-crs.conf.example`、`coraza-api-json.conf.example`、
`coraza-upload-php.conf.example`、`demo.sh`（`/tmp` 下渲染示例、启动真实 nginx 并断言
minimal / DetectionOnly / CRS 4.32.0，dynamic 与 static 树都可用）、
`php-demo.sh`（nginx + Coraza + 真实 PHP 8.5 后端联合测试 JSON API 策略、JSON 解析
限制、上传/PHP2Shell 缓解，并证明被拦截请求没有到达 PHP）、
`security-regression.sh`（CRS 4.32/4.25.3 安全回归）和 `NOTES.md`（依据表、用法、
实测结果、边界）。PHP2Shell 等漏洞的完整修复仍是升级 PHP 运行时，WAF 规则只是缓解。

## 8. 模块产物与重编

nginx 的 `dynamic` 模块虽然产出 `modules/*.so`，构建策略仍是 **fold**：它只给 nginx
的 `./configure` 增加模块参数，不单独编译成独立节点。因此加或删第三方模块都要重编
nginx 本体。

```text
.phprt/nginx-1.29.8/
├── sbin/nginx
├── modules/*.so
├── etc/nginx.conf
├── share/lua/5.1/...      # lua-resty-core / lua-resty-lrucache（装过 lua-nginx-module 时）
├── lib/phprt/...          # 依赖库，rpath 指向这里
└── .phprt-files.json      # 由 phprt 部署的运行时数据目录清单
```

- `add` / `remove` 遇到 fold 组件会提示重编代价；非交互环境需要 `--force` 确认。
- `remove` 会删掉模块产物并重编 nginx：

```bash
phprt remove nginx@1.29 lua-nginx-module
```

- nginx 不生成项目入口，也没有 PHP 那样的扩展 ini 备份；运行时配置由使用者维护。
  phprt 只负责把模块编进 nginx 或写到 `modules/`。

## 9. `--modules` 和 `--component` 怎么选

| 想改什么 | 用什么 | 是否持久 |
| --- | --- | --- |
| nginx 本体自带的 `http_ssl` / `http_v2` / `http_stub_status` | `--modules` | 写进 state 的段选择 |
| 加第三方模块（如 lua、brotli、geoip2、naxsi、modsecurity、coraza） | `add` | 写进 `state.components`，立即构建 |
| 安装 / 升级时加入第三方模块 | `install --component` | 写进最终 `state.components` |
| 只预览第三方模块 | `plan --component` | 不写状态 |

通用参数、下载缓存、代理、离线模式和全局安装见 [USER.md](USER.md)；用 OCI 镜像编译
见 [OCI.md](OCI.md)。recipes 里 nginx 的默认线、模块声明和版本线怎么改，见
[RECIPES.md](RECIPES.md)；设计模型见 [../design/README.md#recipes](../design/README.md#recipes)。
