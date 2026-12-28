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
  `libmodsecurity.so.3` 不链 libcurl / libxml2 / liblmdb / libfuzzy /
  libmaxminddb / libluajit（6 个 feature 默认全关，configure 输出
  `... disabled`）。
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
- 另在 `/tmp/opencode/ngx-modsec` 树手工验证 static 模式：
  `add nginx@1.31 'modsecurity=mode:static' --force` → `-V` 是
  `--add-module=.../modsecurity/v1.0.6`，`sbin/nginx` 的 `ldd` 解析到树内
  `libmodsecurity.so.3` / `libyajl.so.2`，不带 `load_module` 的配置烟测
  200 / 403 通过（test.sh 未含这一步）。

## 构建期处理

- dep `yajl` 2.1.0：上游 CMake 在 CMake 4.3 报错（`cmake_minimum_required(2.6)`
  被拒，`GET_TARGET_PROPERTY(... LOCATION)` 也被拒），改 script 编 9 个 C 文件；
  `yajl_version.h` 按模板生成，花括号用八进制 `printf` 生成以免被占位符解析。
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

## 未测项

- 1.29 / 1.30 只跑了 `plan`，没有真实编译。
- 只测了 dynamic 默认构建和 static（手工），没有测 `--static` 让所有依赖也走
  static 变体。
- `@validateDTD` / `@validateSchema`、`SecRemoteRules`、`SecLuaEngine` 只验证了
  configure `found` + `ldd` 链接，没有做算子 / 指令级功能测试。
- 没测 OWASP CRS、`modsecurity_rules_file`、`DetectionOnly` 和审计日志。
- `libmaxminddb` 修复后没有重跑 PHP maxminddb 的测试记录（它的 build_id 会变）。
- 测试里 `bin/ssdeep` 对 4KB 样本打印 `Did not process files large enough to
  produce meaningful results`，但仍输出 hash 行，`@fuzzyHash` 命中 403；没有调大样本。
