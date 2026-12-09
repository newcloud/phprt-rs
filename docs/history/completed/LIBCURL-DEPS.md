# libcurl 依赖开关与 CA 证书路径

状态：已完成（2026-12-09，工作区改动，未提交）。仅作历史；现行行为见
[docs/design/FEATURES.md](../../design/FEATURES.md)、
[docs/manual/RECIPES.md](../../manual/RECIPES.md) 和
[docs/design/PRODUCT.md](../../design/PRODUCT.md) 的安装后动作一节。

依据：Fedora 43 `curl-8.15.0-12.fc43.src.rpm` 的 `curl.spec`（`%build` 段）、
`curl-7.88.1` 与 `curl-8.23.0` 的 `configure --help` / `configure.ac`、以及本仓库
现有 `libcurl` 构建的 `config.log` 和产物。

结论先说：

1. libcurl 的 feature 从 2 个（`ssl`、`nghttp2`）扩到 9 个，覆盖 Fedora 打开的
   全部依赖库；`zstd` 保持关闭（Fedora 也关）。
2. 默认集合只放 **Fedora common 段** 的 4 项：`ssl`、`nghttp2`、`zlib`、`libidn2`；
   `gssapi` 只做 feature，不进默认（本方案确认）。`brotli`、`libpsl`、`libssh`、
   `ldap` 只在 full 段，只做 feature。
3. 需要新增 6 个 dep recipe：`libunistring`、`libidn2`、`libpsl`、`libssh`、
   `krb5`、`openldap`。
4. 7.88 与 8.23 的 configure 选项差异可以吸收，**不需要**版本判断 DSL。
5. CA 证书：旧构建把构建机的 `/etc/ssl/certs/ca-certificates.crt` 烘死进
   `CURL_CA_BUNDLE`。PHP 侧因为 `curl.cainfo` 覆盖不受影响；libcurl 自身的默认值
   会在部署宿主上失效。已改成 `--without-ca-bundle --without-ca-path
   --with-ca-fallback`，运行时用产品证书。
6. `zlib` 的"偷宿主"单独展开（§2.1）：`needs` 为空、configure 没写
   `--without-zlib`，构建机有 `zlib.h` 就会被静默启用。修法是 feature + `needs` +
   `disable` + 默认开，并用负向测试证明不选 zlib 时不会再回落到宿主。

---

## 1. Fedora spec 的开关盘点

`curl.spec` 分 minimal / full 两遍构建，共用 `common_configure_opts`
（spec 第 337–350 行）。

| 开关 | 段 | 参数 | 依赖库 |
| --- | --- | --- | --- |
| TLS | common | `--with-ssl` | openssl |
| HTTP/2 | common | `--with-nghttp2` | nghttp2 |
| GSSAPI | common | `--with-gssapi` | krb5 |
| IDN | common | `--with-libidn2` | libidn2（→ libunistring） |
| zlib | common（隐式） | 不传，装 `zlib-devel` 靠 detect | zlib |
| zstd | common | **`--without-zstd`** | — |
| brotli | full | `--with-brotli` | brotli |
| PSL | full | `--with-libpsl` | libpsl（→ libidn2、libunistring） |
| SCP/SFTP | full | `--with-libssh` | libssh（不是 libssh2） |
| LDAP | full | `--enable-ldap --enable-ldaps` | openldap |

其它：`--enable-hsts --enable-ipv6 --enable-symbol-hiding
--enable-threaded-resolver --disable-static --disable-manual`，以及
`--with-ca-bundle=%{_sysconfdir}/pki/ca-trust/extracted/pem/tls-ca-bundle.pem`。

Fedora 没开、本方案也不开的项：`zstd`（上游支持但 Fedora 明确关）、`libssh2`、
`libgsasl`、`ngtcp2` / `nghttp3` / `quiche` / `msh3`（HTTP/3）、`c-ares`
（Fedora 用 threaded resolver）、`winidn`（Windows 专用）。

## 2. 目标 feature 表

`recipes/dep/libcurl.star` 的 `features`：

| feature | configure | disable | needs |
| --- | --- | --- | --- |
| `ssl`（已有） | `--with-openssl={dep:openssl}` | `--without-ssl` | openssl |
| `nghttp2`（已有） | `--with-nghttp2={dep:nghttp2}` | `--without-nghttp2` | nghttp2 |
| `zlib` | `--with-zlib={dep:zlib}` | `--without-zlib` | zlib |
| `libidn2` | `--with-libidn2={dep:libidn2}` | `--without-libidn2` | libidn2 |
| `gssapi` | `--with-gssapi={dep:krb5}` | `--without-gssapi` | krb5 |
| `brotli` | `--with-brotli={dep:brotli}` | `--without-brotli` | brotli |
| `libpsl` | `--with-libpsl={dep:libpsl}` | `--without-libpsl` | libpsl |
| `libssh` | `--with-libssh={dep:libssh}` | `--without-libssh` | libssh |
| `ldap` | `--enable-ldap --enable-ldaps` | `--disable-ldap --disable-ldaps` | openldap |

`target(ctx)` 的公共 configure 只保留 `--without-libssh2 --without-nghttp3
--without-ngtcp2 --without-zstd`，并补上 `--without-libgsasl`：现在没有写
`--without-libgsasl`，构建机只要装了 `libgsasl-devel`，configure 的
`AC_SEARCH_LIBS(gsasl_init, gsasl)` 就会静默打开 SCRAM 支持。

现在写死在公共 configure 里的 `--without-brotli` / `--without-libidn2` /
`--without-libpsl` 以及 `--disable-ldap` / `--disable-ldaps` 要移走：前三个进对应
feature 的 `disable`，后两个进 `ldap` feature 的 `disable`。`--without-zstd` 留在
公共段（Fedora 也关，不做 feature）。

### 2.1 `zlib`：把宿主探测改成声明依赖

`zlib` 是当前最典型的"没写参数、靠构建机探测"的例子（同类还有 `libgsasl`，
见下一段）：

```text
# build/deps/src/libcurl/curl-8.23.0/config.log
ac_cv_header_zlib_h=yes
ZLIB_LIBS='-lz'
  zlib:             enabled
```

同一份 `config.log` 里，`libcurl` 节点只注入了 openssl 的 `-I/-L`（`needs = []`，
`ssl` feature 带 openssl），说明这个 zlib 来自宿主 `/usr/include/zlib.h` 和
`/lib64/libz.so`，不在依赖图里。运行期也一致：`libcurl.so` 的 `NEEDED` 是
`libz.so.1`，没有 `RUNPATH`，谁先被找到用谁。

修法是五件事，缺一不可：

```python
"zlib": feature(
    needs = ["zlib"],
    configure = ["--with-zlib={dep:zlib}"],
    disable = ["--without-zlib"],
),
```

1. `needs = ["zlib"]` 把 zlib 放进 libcurl 节点的依赖闭包；`build_env` 才会注入
   `-I<zlib>/include`、`-L<zlib>/lib`、`PKG_CONFIG_PATH`，`deploy_libs` 才会把
   `libz.so` 收进 `lib/phprt` 并打 `$ORIGIN`。
2. `--with-zlib={dep:zlib}` 钉死前缀。7.88 和 8.23 都有 `--with-zlib=PATH` 分支：
   给了路径就跳过 pkg-config，直接 `-I/-L` + `AC_CHECK_LIB`；不给路径才走
   pkg-config。显式路径少一层"pc 文件找不找得到"的变量。
3. `disable = ["--without-zlib"]` 保证不选 feature 时不掉回宿主。curl 的 zlib 检测
   默认是"没写 `--without` 就探测"，宿主有 `zlib.h` 就会静默打开。
4. 默认集合加 `zlib`（第 3 节）。zlib 是事实必需（`CURLOPT_ENCODING` / gzip），
   只做 feature 不进默认等于行为回退。
5. 删掉 PHP bundle 的 `component_presets.curl`（第 3 节），让默认值只有
   `[dep_features].libcurl` 一个来源。

不用"顶层 `needs` + 固定 `--with-zlib`"的原因：那样关不掉，和"Fedora common 全做
feature"的口径冲突，也没法用 `--component 'curl=dep:libcurl[-zlib]'` 做最小构建。

**provider 是 `zlib-ng-compat`**（`defaults.toml` 的 `zlib = "zlib-ng-compat@2.3"`），
本机已核对：

- 依赖节点按槽名索引：`.phprt/php-8.6.0/.phprt-deps.json` 里 key 是 `zlib`、
  `package` 是 `zlib-ng-compat`；nginx 的 `-L{dep:zlib}/lib` 已经在用这个映射。
- compat 产物齐全：`include/zlib.h`、`lib/libz.so`、`lib/pkgconfig/zlib.pc` 都在。
- curl 只做 `AC_CHECK_HEADER(zlib.h)` / `AC_CHECK_LIB(z, ...)`，不比较版本号；
  zlib-ng compat 的头里 `ZLIB_VERSION` 是 `"1.3.1.zlib-ng"`。

剩下要在验收里确认的是：编译头（树内 `zlib.h`）与链接库（树内 `libz`）确实落在
同一份前缀，见第 8 节。

**静态链接要单独验**。php-8.6 默认是 static libcurl（`bin/php` 的 `NEEDED` 里没有
libcurl），zlib 的 `-lz` 来自 `libcurl.pc` 的 `Libs`，最终解析到哪份 `.a` 由链接期
`-L` 决定。PHP 默认同时开 zlib 扩展，所以树内 `libz` 本来就在闭包里；真正会掉回
宿主的是「libcurl 要 zlib、但产品闭包里没有 zlib」的组合（例如
`--disable-default-component zlib`）。验收用第 8 节的最小闭包构建把这两种来源分开，
并确认不选 zlib 时 curl 根本不请求 `-lz`。

**为什么 `phprt audit` 没抓到**：`src/audit.rs` 里
`audited = target.kind == Kind::Component`，dep 的 `options` 恒为空，
`Report::missing()` 也只统计 `audited` 的组件。dep recipe 漏处置在现有工具里不报错、
不提示，只能靠人按 FEATURES.md 盘点。本方案用第 8 节的负向测试补上这个缺口；
"让 audit 覆盖 dep" 属于工具改进，不在本次范围。

## 3. 默认集合

`recipes/bundles/defaults.toml` 只写 Fedora common 段：

```toml
[dep_features]
libzip = ["compression"]
libcurl = ["ssl", "nghttp2", "zlib", "libidn2"]
```

`gssapi` 按本次决定不进默认（只做 feature，需要时用
`--component 'curl=dep:libcurl[gssapi]'` 打开）。`brotli`、`libpsl`、`libssh`、
`ldap` 同样只在显式选择时生效。

`recipes/bundles/php/<系列>.toml` 的 8 个文件（7.4 / 8.0 / 8.1 / 8.2 / 8.3 / 8.4 /
8.5 / 8.6）：

- 删掉 `[component_presets]` 里的 `curl = { deps = { libcurl = ["ssl"] } }`；
- `[default_components]` 改成 `curl = {}`；
- `[component_presets]` 上方那句“示例见上方 `[component_presets].curl`”的注释要换
  成别的示例（否则指向不存在的项）。

## 4. 7.88 与 8.23 的选项差异（已核对）

PHP 7.4 / 8.0 用 libcurl 7.88 线，其余系列用 8.23。实测 `configure --help` 和
`configure.ac` 的结果：

| feature | 7.88.1 | 8.23.0 |
| --- | --- | --- |
| `ssl` / `nghttp2` / `zlib` / `gssapi` / `libidn2` / `brotli` / `libssh` | 同名，`=PATH`（gssapi 是 `=DIR`） | 同左 |
| `libpsl` | `AC_ARG_WITH(libpsl)` 只提供 `--without-libpsl` 的帮助文本；`--with-libpsl=DIR` 被接受但**路径被忽略**，检测走 `AC_SEARCH_LIBS(psl_builtin, psl)` | `--with-libpsl=PATH` 生效 |
| `ldap` | **没有** `--with-ldap=PATH`，只有 `--with-ldap-lib` / `--with-lber-lib`；实测 `--with-ldap=/tmp/x` 只产生 `WARNING: unrecognized options: --with-ldap`，退出码仍是 0 | `--with-ldap=PATH` 生效 |

实测（`/tmp` 里跑的 7.88 configure，`--with-libpsl=/tmp/nope --with-ldap=/tmp/nope`）：

```text
configure: WARNING: unrecognized options: --with-ldap
configure: WARNING: libpsl was not found
```

吸收方式：两处都靠 phprt 注给依赖构建的 `CPPFLAGS` / `LDFLAGS` /
`PKG_CONFIG_PATH`（`src/build.rs` 的 `build_env`，按该节点的 `link_closure` 生成
`-I<dep>/include`、`-L<dep>/lib`，包含已启用 feature 的 `needs`）。所以：

- `libpsl`：`--with-libpsl={dep:libpsl}` 在 8.23 生效，在 7.88 被忽略但检测照常
  成功 —— 一套参数两条线都能用。
- `ldap`：不写 `--with-ldap`，只用 `--enable-ldap --enable-ldaps`。7.88 和 8.23
  的头/库检测都读 `CPPFLAGS` / `LDFLAGS`，能自己找到 openldap，也避免 7.88 上的
  `unrecognized options` 警告。

结论：**不需要等版本判断 DSL**。如果以后 DSL 落地，可以把 libpsl / ldap 的路径
参数按线区分，属于清理，不是阻塞项。

## 5. 新增的 6 个 dep recipe

依赖图（箭头表示 `needs`）：

```text
libcurl → libidn2 → libunistring
libcurl → libpsl → libidn2、libunistring
libcurl → libssh → openssl、zlib
libcurl → krb5（关掉 PKINIT / TLS / SPAKE，不依赖 OpenSSL）
libcurl → openldap → openssl
```

| recipe | 线 | 版本 | 源码地址 |
| --- | --- | --- | --- |
| `libunistring` | 1.5 | 1.5 | `https://ftp.gnu.org/gnu/libunistring/libunistring-1.5.tar.xz` |
| `libidn2` | 2.3 | 2.3.8 | `https://ftp.gnu.org/gnu/libidn/libidn2-2.3.8.tar.gz` |
| `libpsl` | 0.23 | 0.23.3 | `https://github.com/rockdaboot/libpsl/releases/download/0.23.3/libpsl-0.23.3.tar.gz` |
| `libssh` | 0.11 | 0.11.5 | `https://www.libssh.org/files/0.11/libssh-0.11.5.tar.xz` |
| `krb5` | 1.22 | 1.22.3 | `https://kerberos.org/dist/krb5/1.22/krb5-1.22.3.tar.gz` |
| `openldap` | 2.6 | 2.6.16 | `https://www.openldap.org/software/download/OpenLDAP/openldap-release/openldap-2.6.16.tgz` |

sha256 由 `cargo run -- catalog update <组件> --fill-sha256` 下载后回填；每个组件都有
对应的 `recipes/upstream/<名字>.star`，`cargo test -p phprt-upstream` 才会通过。

各库的构建要点（按实际落地的 recipe）：

- **libpsl**：`needs = ["libidn2", "libunistring"]`（默认 runtime 用 libidn2，库本身
  还直接调 `u8_*`）；`--enable-builtin` 把 PSL 数据编进库里，否则默认版本运行时读
  编译期烘死的 `/usr/share/publicsuffix/public_suffix_list.dat`；`--disable-nls
  --disable-man`。builtin 数据由 `src/psl-make-dafsa` 生成，`tools = ["python3"]`。
- **openldap**：2.6 已经没有 slurpd；用 `--disable-slapd --disable-backends
  --disable-overlays --disable-modules --disable-sql` 只留客户端库，
  `--with-tls=openssl`（LDAPS 需要），`--without-cyrus-sasl` 避免多一条 SASL 链。
- **krb5**：tarball 只有 `src/configure`，从解压根目录直接跑就是上游支持的
  out-of-tree 构建。关掉所有会探测宿主库的可选项：`--disable-pkinit
  --with-tls-impl=no --without-spake-openssl --without-keyutils --without-lmdb
  --without-libedit`，所以 `needs = []`，不依赖 OpenSSL。静态构建要同时给
  `--enable-static --disable-shared`。
- **libssh**：上游 tarball 只有 CMake（没有 autotools），用 `cmake()`；
  `-DWITH_ZLIB=ON -DWITH_CRYPTO=OPENSSL`，并把 GSSAPI / PCAP / NACL / SERVER /
  测试 / 示例全部关掉，避免探测宿主库。
- **libunistring** / **libidn2**：标准 autoconf；libidn2 额外 `--disable-doc`，
  否则构建机没有 `makeinfo` 时 doc 子目录会失败。

`dep()` 没有 env / cflags 槽位，`needs` 只声明图上的边；实际路径注入来自
`build_env` 的全局前缀。这一点是本方案能跨 7.88 / 8.23 复用同一套参数的前提，
也意味着 **feature 的 `disable` 必须写全**：只要某个库在 `needs` 里，即使 feature
没选中，上游也可能自动探测到它。

## 6. CA 证书路径研究

### 6.1 现在的行为

libcurl 的 `CURL_CA_BUNDLE` / `CURL_CA_PATH` 是 **configure 时探测构建机并写死**
的（`acinclude.m4` 的 `CURL_CHECK_CA_BUNDLE`）。当前产物的实测结果：

```text
# build/deps/src/libcurl/curl-8.23.0/config.log
configure:30672: want unset CA /etc/ssl/certs/ca-certificates.crt
configure:30713: result: /etc/ssl/certs/ca-certificates.crt
configure:30721: result: /etc/ssl/certs (capath)

# lib/curl_config.h
#define CURL_CA_BUNDLE "/etc/ssl/certs/ca-certificates.crt"
#define CURL_CA_PATH "/etc/ssl/certs"
```

产物里也是这两个绝对路径（`strings libcurl.so.4 | grep /etc/ssl`）。Fedora 43 恰好
提供 `/etc/ssl/certs/ca-certificates.crt → /etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem`
的兼容软链，所以本机没问题；换成只提供 `/etc/pki/tls/certs/ca-bundle.crt` 的系统、
或没装 `ca-certificates` 的最小容器，这两个路径都不存在。

另外，构建机上的 `/usr/include/zlib.h`、`libgsasl` 之类能被看见（见第 2 节），
说明探测结果取决于构建环境，不是固定的。

### 6.2 PHP 侧不受影响

产品安装时把宿主 CA 拷到 `<tree>/etc/ssl/cert.pem`，`entry.sh` 导出
`SSL_CERT_FILE`，ini 里 `curl.cainfo = "${SSL_CERT_FILE}"`：

```bash
./myphp-8.6 -r 'var_dump(ini_get("curl.cainfo"));'
# string(57) "/…/.phprt/php-8.6.0/etc/ssl/cert.pem"
```

`${SSL_CERT_FILE}` 是 PHP 的 ini 解析器展开的（用 `include_path` 同样验证过），
不是 phprt 安装时替换的。PHP 的 curl 扩展把这个值作为 `CURLOPT_CAINFO`，优先级
高于 libcurl 的编译期默认值。不走 `entry.sh`、直接跑 `bin/php` 时：

```bash
env -u SSL_CERT_FILE PHPRC=… .phprt/php-8.6.0/bin/php -r 'var_dump(ini_get("curl.cainfo"));'
# string(0) ""
```

此时 PHP 不设 `CURLOPT_CAINFO`，libcurl 回落到自己的默认值 —— 也就是 6.1 里那个
烘死的宿主路径。这就是当前唯一真实的失效面：**非 PHP 的 libcurl 消费者，或不通过
入口脚本启动的程序**。

openssl 一侧是 `--openssldir=/etc/pki/tls`（rpm 宿主）或 `/etc/ssl`（deb 宿主），
由 `recipes/dep/openssl.star` 的 `ssl_dir()` 按宿主家族决定；它只决定默认查找目录，
证书内容还是宿主的。三处 CA（PHP 拷贝的文件、openssl 的默认目录、curl 的默认
bundle）本质都是同一份 OpenSSL 能读的 PEM。

### 6.3 三种方案

| 方案 | 参数 | 优点 | 缺点 |
| --- | --- | --- | --- |
| A（推荐） | `--without-ca-bundle --without-ca-path --with-ca-fallback` | 不烘死任何宿主路径，构建可复现；运行时优先用 `CURLOPT_CAINFO`（PHP ini），否则用 OpenSSL 默认路径（读 `SSL_CERT_FILE`，`entry.sh` 已指向产品 `cert.pem`，兜底是 `OPENSSLDIR`） | libcurl 不再自带"发行版式"默认值，要靠环境或调用方给 |
| B | 按宿主家族写 `--with-ca-bundle=/etc/pki/tls/certs/ca-bundle.crt`（rpm）或 `/etc/ssl/certs/ca-certificates.crt`（deb） | 和发行版 curl 行为一致；不改运行时逻辑 | 仍是宿主绝对路径；构建镜像家族 ≠ 部署宿主时照样错；与"整棵树可搬迁"冲突 |
| C（现状） | 不传参数 | 无 | 结果随构建机变化，不可复现，否决 |

方案 A 的关键点：`--with-ca-fallback` 让 curl 在没有任何 CAfile/CApath 时调用
`X509_STORE_set_default_paths()`，而 OpenSSL 的默认路径会读 `SSL_CERT_FILE` /
`SSL_CERT_DIR`。所以：

1. 走 `entry.sh`：`SSL_CERT_FILE=<tree>/etc/ssl/cert.pem` → 用产品证书；
2. PHP 侧本来就由 `curl.cainfo` 直接指向产品证书，与 libcurl 默认值无关；
3. 都没有时退回宿主 `OPENSSLDIR`，和系统 curl 的表现一致。

两个版本都支持这两个开关：8.23 在 `acinclude.m4` 的 `CURL_CHECK_CA_BUNDLE` 里，
7.88 在同一函数的 `AC_DEFINE_UNQUOTED(CURL_CA_FALLBACK, ...)` 分支里，不需要版本区分。

不能做的写法：`--with-ca-bundle={prefix}/etc/ssl/cert.pem`。`{prefix}` 是构建期
路径，树可搬迁，运行期前缀由 `entry.sh` 算出来，烘死之后搬家即失效。

## 7. 落地改动清单

| 文件 | 改动 |
| --- | --- |
| `recipes/dep/libcurl.star` | feature 2 → 9（含 zlib 的 `needs` / `configure` / `disable`）；公共 configure 补 `--without-libgsasl`；CA 三参数（方案 A） |
| `recipes/dep/zlib.star` | `desc` 加上 libcurl（当前只写 libpng/freetype） |
| `recipes/bundles/defaults.toml` | `[dep_features]` 加 `libcurl = ["ssl", "nghttp2", "zlib", "libidn2"]` |
| `recipes/bundles/php/{7.4,8.0,8.1,8.2,8.3,8.4,8.5,8.6}.toml` | 删 `component_presets.curl`，`default_components.curl = {}`，改注释 |
| `recipes/dep/{libunistring,libidn2,libpsl,libssh,krb5,openldap}.star` | 新增 |
| `recipes/upstream/{libunistring,libidn2,libpsl,libssh,krb5,openldap}.star` | 新增；缺了 `cargo test -p phprt-upstream` 会失败 |
| `recipes/catalog.toml` | 新增 6 条线（sha256 由 `catalog update --fill-sha256` 回填） |
| `recipes/bundles/defaults.toml` 的 `[deps]` | 新增 6 个依赖槽的默认线 |
| `docs/design/FEATURES.md` / `docs/design/PRODUCT.md` / `docs/manual/RECIPES.md` | 见第 9 节 |

`recipes/dep/libcurl.star` 的 `ignored` 只放既没有 feature、也没有 configure 参数的
选项：`quiche`（HTTP/3 依赖栈未排期）、`c-ares`（用 threaded resolver）、`winidn`
（Windows 专用）。`zstd` / `libssh2` / `libgsasl` / `ngtcp2` / `nghttp3` 都在
configure 里显式关掉，不再重复记 ignored。

### 7.1 实施顺序

分两步，避免出现"zlib 压缩被临时关掉"的中间态：

1. **先加 6 个 dep recipe + catalog**，逐条 `install --dep <库>` 验证能编过。
   `krb5` 先单独编（风险最高）；其余按依赖顺序 libunistring → libidn2 → libpsl、
   libssh、openldap。这一步不碰 libcurl，默认产物不受影响。
2. **feature 和默认值一起落**：`libcurl.star`（9 个 feature、`--without-libgsasl`、
   CA 三参数）、`zlib.star` 的 `desc`、`defaults.toml`、8 个 PHP bundle 放在同一步。
   原因是 feature 的 `disable` 会在未选中时生成 `--without-zlib`，如果先改 recipe
   再改默认集合，中间态的默认产物会丢掉 zlib 压缩。改完直接跑第 8 节验收。

每步结束都跑 `cargo fmt` / `cargo test --workspace` / `cargo clippy`，避免把编译错误
堆到最后一步。

## 8. 验收

```bash
cargo run -- audit php@8.5                          # 组件的上游开关全部处置（dep 不在 audit 范围）
cargo run -- install php@8.5 --offline --reinstall
./myphp-8.5 -r 'print_r(curl_version());' | head -20
for f in .phprt/opt/libcurl-*/lib/libcurl.so.4; do
  [ -e "$f" ] && readelf -d "$f" | grep NEEDED
done

# zlib 正向：编译期前缀必须来自树内
grep -m1 -E 'configure:.*-I.*/opt/zlib' build/deps/src/libcurl/curl-*/config.log
grep -E 'zlib:' build/deps/src/libcurl/curl-*/config.log        # 期望 enabled

# zlib 负向：显式关掉默认开着的 zlib
cargo run -- install php@8.5 --offline --reinstall --component 'curl=dep:libcurl[-zlib]'
grep -E 'zlib:' build/deps/src/libcurl/curl-*/config.log        # 期望 no (--without-zlib)
grep -n '^#define HAVE_LIBZ' build/deps/src/libcurl/curl-*/lib/curl_config.h  # 期望空

# zlib 静态 + 最小闭包：把「curl 要的 zlib」和「PHP zlib 扩展带来的 zlib」分开
cargo run -- install php@8.5 --offline --reinstall --static --disable-default-component zlib
grep -E 'zlib:' build/deps/src/libcurl/curl-*/config.log        # 期望 enabled
grep -m1 -E 'configure:.*-I.*/opt/zlib' build/deps/src/libcurl/curl-*/config.log
strings .phprt/php-8.5*/bin/php | grep 'zlib-ng'                # 出现则链接的是树内 zlib-ng

# 开关生效验证
cargo run -- install php@8.5 --offline --reinstall --component 'curl=dep:libcurl[brotli,libpsl,libssh,ldap,gssapi]'

# CA 行为
./myphp-8.5 -r '$c=curl_init("https://curl.se/");curl_setopt($c,CURLOPT_RETURNTRANSFER,1);var_dump((bool)curl_exec($c));'
strings .phprt/opt/libcurl-*/lib/libcurl.so.4 | grep -E '^/etc/(ssl|pki)'   # 方案 A 下应为空

# 7.4 / 8.0 的 7.88 线（默认 + 全部 full 段开关）
cargo run -- install php@7.4 --offline --component 'curl=dep:libcurl[brotli,libpsl,libssh,ldap,gssapi]'
```

注意 `--component 'curl=dep:libcurl[...]'` 会**合并**进 state，不是替换：之前开过的
feature 会保留，要关必须显式写 `-名字`（`dep:libcurl[-zlib]`）。所以负向验收不能靠
"不写 zlib" 来关，必须写 `[-zlib]`。干净的默认集合可以直接删掉 state / 安装树后
重装，或用 `-brotli,-gssapi,-ldap,-libpsl,-libssh` 逐项关。

静态那条不是形式检查：默认产物 `bin/php` 的 `NEEDED` 里没有 libcurl，libcurl 是
`.a` 链进去的，所以 zlib 从哪来不会出现在 `ldd` 上。用「关掉 PHP 的 zlib 扩展、
只让 libcurl 带 zlib」这个组合，才能把「curl 自己请求的 `-lz` 来自树内」和
「PHP 别的组件顺带引入的 zlib」分开。

### 8.1 实测结果（2026-12-09）

| 场景 | 结果 |
| --- | --- |
| `install php@8.5` 默认 | `SSL enabled`、`zlib enabled`、`IDN enabled (libidn2)`、`HTTP2 enabled`；SSH/GSS/LDAP/PSL/brotli 为 no；`libz.so.1` 和 `libcurl.so.4` 都从树内 `lib/phprt` 解析；`https://curl.se/` 请求成功 |
| `dep:libcurl[-zlib]` | `zlib: no (--with-zlib)`，`curl_config.h` 里 `#undef HAVE_LIBZ`；PHP 的 zlib 扩展仍拉着 zlib dep，但 libcurl 不再自动捡它 |
| `dep:libcurl[brotli,libpsl,libssh,ldap,gssapi]` | `SSH enabled (libssh)`、`LDAP/LDAPS enabled`、`PSL enabled`、`GSS-API enabled`、`brotli enabled`；协议列表出现 `ldap ldaps scp sftp` |
| `--static --disable-default-component zlib` | `bin/php` 的 `NEEDED` 只有 libc/libm/libgcc；`strings` 有 `zlib-ng`，`curl_version()['libz_version']` 是 `1.3.1.zlib-ng` |
| `php@7.4`（libcurl 7.88 + 全部 full 段） | 7.88 的 configure 摘要同样全开；`https://curl.se/` 请求成功，`libz_version` 为 `1.3.1.zlib-ng` |
| CA | 新产物的 `curl_config.h` 是 `#undef CURL_CA_BUNDLE` / `#undef CURL_CA_PATH` / `#define CURL_CA_FALLBACK 1`，`strings` 里没有 `/etc/ssl`、`/etc/pki` |

补充：`cargo run -- audit php@8.5` 在当前工作区会报 13 个可选组件的源码没解压
（amqp / swoole / xdebug 等），和本方案无关；这些组件安装过一次后 audit 才能读到
`config.m4`。

另外要按仓库约定跑 `cargo fmt --all && cargo test --workspace && cargo clippy
--workspace --all-targets -- -D warnings && cargo build --workspace --release`。

## 9. 落地时同步的文档

- `docs/design/FEATURES.md`：加了 libcurl 的三行判定（9 个 feature、固定关闭 /
  ignored 的项、CA 固定策略）。
- `docs/design/PRODUCT.md` 第 5 节：加了 PHP 侧与 libcurl 侧的 CA 分工和三级回退。
- `docs/manual/RECIPES.md`：加了「依赖库的 feature 默认值」小节，含
  `[dep_features].libcurl` 示例和 `[-zlib]` 的关闭语义。
- `docs/README.md` 的未实现表格移除本文件；`docs/history/completed/README.md` 加一行。

## 10. 风险与未决

1. **krb5 构建**：风险最高，先单独验证；如果构建成本过高，`gssapi` 可以先只留
   feature 不接 dep，等需要时再落。**实测通过**：从解压根目录跑 `src/configure`
   就能 out-of-tree 构建，不需要 bison / python3；关掉 PKINIT / TLS / SPAKE 后
   `needs = []`，不依赖 OpenSSL。
2. **依赖互相可见**：`build_env` 按节点的 `link_closure` 注入前缀，闭包里可能有
   并非当前 feature 选中、但被别的 feature 带进来的库（例如 `libpsl` 带进 `libidn2`）。
   上游的自动探测会捡到它。对策是所有可选库都写 `disable`（本方案已覆盖），
   zlib 的负向验收就是这条的回归测试。
3. **libpsl 的 PSL 数据**：必须 `--enable-builtin`，否则运行时找不到
   `/usr/share/publicsuffix/public_suffix_list.dat`。**实测**：config 摘要
   `Builtin: yes`，产物里没有 `/usr/share/publicsuffix` 路径。
4. **`--with-ca-fallback` 的语义**：它只影响"完全没有 CA 配置"的分支；调用方显式
   传了 `CURLOPT_CAINFO` 时不受影响，所以 PHP 的行为不变。
5. **CA 方案 A 的取舍**：libcurl 不再有发行版式的默认 bundle。如果要"和系统 curl
   完全一致"，就得选方案 B 并接受宿主路径烘死。
6. **dep 的选项盘点没有工具兜底**：`phprt audit` 只审计组件，dep 的漏处置不会报错
   （见 §2.1）。本次靠人盘点加第 8 节的负向测试；把 dep 纳入 audit 属于工具改进，
   另立方案，不在本次范围。
