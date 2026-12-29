一次性记录，不作实施依据；现行行为见 `docs/manual/NGINX.md` 第 6 节，
方案见 `docs/plan/NGINX-MODULES.md`。

# ModSecurity v3 接入（连接器 1.0.6 + libmodsecurity 3.0.19）

`tests/ci/history/20261228-1543-nginx-modsecurity/test.sh` 在临时根里跑完整流程
（`ALL PASS`）：

- plan：nginx `1.29` / `1.30` / `1.31` 都解析出 `component:modsecurity`、
  `dep:libmodsecurity 3.0.19`、`dep:yajl 2.1.0`。
- 默认安装（`install nginx@1.31 --component modsecurity --offline`）：
  `-V` 有 `--add-dynamic-module=.../modsecurity/v1.0.6`；
  `modules/ngx_http_modsecurity_module.so` 存在；`ldd` 解析到树内
  `libmodsecurity.so.3` / `libyajl.so.2`，rpath `$ORIGIN/../lib/phprt`；
  bundle 的 `[dep_options.libmodsecurity."libmodsecurity@3.0"]` 默认打开
  ssdeep/lmdb/maxmind/curl/libxml2，`libmodsecurity.so.3` 的 `ldd` 链
  libcurl / libxml2 / liblmdb / libfuzzy / libmaxminddb，不链 libluajit
  （`--without-lua`）。
- 默认烟测：`modsecurity on` + `SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403"`
  → `GET /` 200、`GET /?q=attack` 403。
- feature 全开：
  `add nginx@1.31 'modsecurity=dep:libmodsecurity[maxmind,ssdeep,lmdb,lua,curl,libxml2]' --force`
  → configure 输出 `YAJL / PCRE2 / LibCURL / LibXML2 / LMDB / SSDEEP / LUA / MaxMind`
  均 `found`；`libmodsecurity.so.3` 的 `ldd` 出现 libcurl、libxml2、liblmdb、
  libfuzzy（ssdeep）、libmaxminddb、libluajit，且都解析到树内 `lib/phprt`。
- feature 运行期检查：
  - `maxmind`：`SecGeoLookupDb` 指向 `downloads/maxminddb-fixtures/MaxMind-DB-test-ipv4-24.mmdb`
    + `SecRule REMOTE_ADDR "@geoLookup"`，`nginx -t` / 启动通过（未编进 maxmind 时
    加载库会失败）。
  - `lmdb`：`SecAction ... setvar:ip.counter=+1,expirevar:ip.counter=60` 后，
    进程 cwd 下出现 `modsec-shared-collections`（LMDB 单文件）。
  - `ssdeep`：用 dep 编出的 `bin/ssdeep` 给 4KB 文本生成 hash 文件，
    `SecRule REQUEST_BODY "@fuzzyHash <hashes> 50"` 对同样内容 POST 返回 403。
- static 模式由 `matrix-test.sh` 覆盖：`add nginx@1.31 'modsecurity=mode:static'
  --force` / `install ... --static` → `-V` 是 `--add-module=.../modsecurity/v1.0.6`，
  `sbin/nginx` 只动态链系统运行时（libstdc++ / libm / libgcc_s / libc），
  不带 `load_module` 的配置烟测 200 / 403 通过。
- 显式关默认 feature：`plan nginx@1.31 --component
  'modsecurity=dep:libmodsecurity[-curl,-ssdeep]'` 输出
  `features libxml2, lmdb, maxmind` 和 `--without-curl` / `--without-ssdeep`
  （test.sh 里断言，未单独做真实构建）。

## 真实 nginx 配置 + OWASP CRS（`crs-test.sh`）

用 `modsecurity_rules_file` 加载上游 `modsecurity.conf-recommended`（把
`SecRuleEngine` 改成 `On` 并 Include CRS）和 OWASP CRS `4.32.0`：

- 第一次 `nginx -t` 失败：`modsecurity.conf-recommended` 里
  `SecUnicodeMapFile unicode.mapping 20127` 找不到文件
  （`Failed to locate the unicode map file from: unicode.mapping`）。
  把 ModSecurity 源码自带的 `unicode.mapping` 放到 nginx 启动目录（或写绝对路径）
  后通过。
- 结果：正常 `GET /` 200；SQLi（`?id=1' or '1'='1`）、XSS
  （`?q=<script>alert(1)</script>`）、LFI（`?file=../../../../etc/passwd`）、
  POST SQLi（`user=admin'--`）、`-A sqlmap` 都是 403。脚本逐个断言状态码
  （不符合退出 1）并检查 `error.log` 至少命中 CRS 规则 `949110`。
- `error.log` 命中规则 id：913100、920350、930100、930110、930120、932160、
  941100、941110、941160、941390、942100、949110。

## 默认 feature（bundle `dep_options`）

`bundles/product/nginx/nginx@1.29|1.30|1.31.toml` 里加：

```toml
[dep_options.libmodsecurity."libmodsecurity@3.0"]
features = ["ssdeep", "lmdb", "maxmind", "curl", "libxml2"]
```

依赖 feature 的默认值写在 dep_options（与 libxml2 / libcurl / libzip 一致）；
放 `component_options.modsecurity.deps` 时 CLI 的 `modsecurity=dep:libmodsecurity[...]`
会把整段请求替换掉，`[-curl]` 会变成空集合而不是保留其它默认值。

参考 Fedora 43 的 `libmodsecurity-3.0.16-1.fc43.src.rpm`（用
`source/get_and_extract.sh` 下载）：spec 的 `%build` 是
`%configure --libdir=%{_libdir} --with-lmdb --with-pcre2 --without-pcre`，
BuildRequires 含 ssdeep / libmaxminddb / libxml2 / lmdb / libcurl，没有 lua；
二进制 `rpm -qpR libmodsecurity-3.0.16-1.fc43.x86_64.rpm` 实际链
libcurl / libfuzzy / liblmdb / libmaxminddb / libxml2 / libyajl / libpcre2-8。
所以默认开 5 个，`lua`（`SecLuaEngine`）保持 opt-in。`phprt plan` 里
`dep:libmodsecurity` 的 `features` 是 `curl, libxml2, lmdb, maxmind, ssdeep`，
configure 有 `--without-lua`；显式 `--component
'modsecurity=dep:libmodsecurity[-curl,-ssdeep]'` 后 `features` 剩
`libxml2, lmdb, maxmind`，配置输出 `--without-curl` / `--without-ssdeep`。

## 构建期处理

- dep `yajl` 2.1.0：上游 CMake 在 CMake 4.3 报错（`cmake_minimum_required(2.6)`
  被拒，`GET_TARGET_PROPERTY(... LOCATION)` 也被拒），改 script 编 9 个 C 文件；
  `yajl_version.h` 按模板生成（MAJOR/MINOR/MICRO、soname 和库文件名都从
  `self["version"]` 拆出来，不写死），花括号用八进制 `printf` 生成以免被占位符解析。
- dep `ssdeep` 2.14.1：autotools，`make install` 顺带装 `bin/ssdeep`；没有
  pkg-config 文件，ModSecurity 的 `--with-ssdeep={dep:ssdeep}` 走手工扫描。
- dep `libmodsecurity` 3.0.19：`--disable-examples`、`--disable-doxygen-doc`、
  `--disable-doxygen-html`、`--without-pcre`、`--without-geoip`；其余可选库全部
  走 feature（`--with-X={dep}` / `--without-X`）。
- 修了既有 dep `libmaxminddb` 的 `libmaxminddb.pc`：CMake 把
  `CMAKE_INSTALL_LIBDIR` / `CMAKE_INSTALL_INCLUDEDIR` 原样写进 `.pc`，原来传相对
  的 `lib` / `include`，pkg-config 输出 `-Llib -Iinclude`，libmodsecurity 链接时
  libtool 报 `cannot determine absolute directory name of 'lib'`。改为传
  `{prefix}/lib`、`{prefix}/include` 绝对路径。PHP maxminddb 之前没走 pkg-config，
  所以问题一直没暴露。

## 编译器 / LTO / static 矩阵（`matrix-test.sh`）

- **gcc + LTO**：默认构建（`[product_build.lto] enabled = true`）state 里
  `lto.product.enabled = true`，日志里是 `-flto=auto`（libmodsecurity 和 nginx 都有）；
  `test.sh` 的默认安装就是这个配置。
- **clang + LTO（dynamic）**：`--toolchain clang` 安装通过；`nginx -V` 是
  `built by clang 21.1.8`，`state.compiler.family = clang`，`lto.product.enabled = true`；
  libmodsecurity 和 nginx 日志里是 `-flto=thin -ffat-lto-objects`；模块 `ldd` 无
  `not found`；烟测 200 / 403。
- **`--static`（gcc + LTO）**：第一次失败——连接器 configure 的探测链接
  `-lmodsecurity` 时找不到 libmodsecurity.a 里的 C++ 符号（`undefined reference to
  std::__...`、`__gxx_personality_v0`），因为静态库需要 `-lstdc++`、`-lyajl`、
  `-lpcre2-8` 等。组件 recipe 里加 `prepare`：只在 `ngx_module_link=ADDON`（静态
  编进本体）时给 `ngx_feature_libs` 追加
  `$LDFLAGS -lstdc++ -lpcre2-8 -lm $(pkg-config --static --libs modsecurity)`
  （`$LDFLAGS` 是构建环境里全部 dep 前缀的 `-L`；`Libs.private` 随 feature 变化——
  默认开 5 个 feature 后 `--static` 还缺 libcurl / libxml2 / liblmdb / libfuzzy /
  libmaxminddb 及传递依赖，第一次也失败在同一个探测步骤，改用 pkg-config 取
  `Libs.private` 后通过），并设 `YAJL_LIB={dep:yajl}/lib`（组件 `needs` 显式写
  `yajl`）；dynamic 不加这些。
  之后通过：`-V` 是 `--add-module=.../modsecurity/v1.0.6`，`sbin/nginx` 的 `ldd`
  只剩 libstdc++ / libm / libgcc_s / libc（系统运行时），不链 libmodsecurity /
  libyajl / libpcre2 / libssl / libcrypto / libcurl / libxml2 / liblmdb / libfuzzy /
  libmaxminddb / libnghttp2 / libidn2 / libunistring / libz；不带 `load_module`
  烟测 200 / 403（默认 5 个 feature 开启时也一样）。另用 `strings` 断言静态
  二进制保留了 5 个 feature 的符号/常量串：`mdb_env_open`、`fuzzy_hash_buf`、
  `MMDB_open`、`xmlReadMemory`、`CURLOPT_XOAUTH2_BEARER`（`strings` 先落文件再
  `grep`，避免 `pipefail` 下 `grep -q` 提前退出让 `strings` SIGPIPE 误判）。

## 未测项

- 1.29 / 1.30 只跑了 `plan`，没有真实编译。
- `@validateDTD` / `@validateSchema`、`SecRemoteRules`、`SecLuaEngine` 只验证了
  configure `found` + `ldd` 链接，没有做算子 / 指令级功能测试。
- `libmaxminddb` 修复后没有重跑 PHP maxminddb 的测试记录（它的 build_id 会变）。
- 测试里 `bin/ssdeep` 对 4KB 样本打印 `Did not process files large enough to
  produce meaningful results`，但仍输出 hash 行，`@fuzzyHash` 命中 403；没有调大样本。
- 矩阵测试没覆盖 `--toolchain clang` + `--static` 的组合，也没覆盖 `lua` 打开时的
  `SecLuaEngine` 运行期。
