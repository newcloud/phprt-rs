# libcurl 依赖开关与 CA 证书路径

状态：方案，未实现。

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
5. CA 证书：当前构建把构建机的 `/etc/ssl/certs/ca-certificates.crt` 烘死进
   `CURL_CA_BUNDLE`。PHP 侧因为 `curl.cainfo` 覆盖不受影响；libcurl 自身的默认值
   会在部署宿主上失效。建议改成 `--without-ca-bundle --without-ca-path
   --with-ca-fallback`，运行时用产品证书。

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

`zlib` 现在也没有显式关闭，实测已经在用构建机的 zlib：

```text
# build/deps/src/libcurl/curl-8.23.0/config.log
ac_cv_header_zlib_h=yes
ZLIB_LIBS='-lz'
  zlib:             enabled
```

`libcurl` recipe 的 `needs` 是空的，说明这个 zlib 是从构建机捡的、不在依赖图里。
改成 feature 后它才是被声明的依赖，`ldd` 结果也能对上。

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

吸收方式：两处都靠 phprt 已经注给依赖构建的 `CPPFLAGS` / `LDFLAGS` /
`PKG_CONFIG_PATH`（`src/build.rs` 的 `build_env`，对本次构建的全部 deps 生成
`-I<dep>/include`、`-L<dep>/lib`）。所以：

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
libcurl → libunistring（经 libidn2 / libpsl）
libcurl → libidn2 → libunistring
libcurl → libpsl → libidn2、libunistring
libcurl → libssh → openssl、zlib
libcurl → krb5 → openssl
libcurl → openldap → openssl
```

| recipe | 线 | 拟用版本 | 源码地址（实施时核对跳转和 sha256） |
| --- | --- | --- | --- |
| `libunistring` | 1.5 | 1.5 | `https://ftp.gnu.org/gnu/libunistring/libunistring-1.5.tar.xz` |
| `libidn2` | 2.3 | 2.3.8 | `https://ftp.gnu.org/gnu/libidn/libidn2-2.3.8.tar.gz` |
| `libpsl` | 0.23 | 0.23.3 | `https://github.com/rockdaboot/libpsl/releases/download/0.23.3/libpsl-0.23.3.tar.gz`（sha256 `93941f85a1e7bd593fa94f299233cb5dfc91cd144fd9a78a6ceb75001c5b03be`） |
| `libssh` | 0.11 | 0.11.5 | `https://www.libssh.org/files/0.11/libssh-0.11.5.tar.xz` |
| `krb5` | 1.22 | 1.22.3 | `https://kerberos.org/dist/krb5/1.22/krb5-1.22.3.tar.gz` |
| `openldap` | 2.6 | 2.6.16 | `https://www.openldap.org/software/download/OpenLDAP/openldap-release/openldap-2.6.16.tgz` |

各库的构建要点：

- **libpsl**：必须 `--enable-builtin`。默认版本运行时去读
  `/usr/share/publicsuffix/public_suffix_list.dat`，路径是编译期烘死的，树搬走后
  就拿不到数据；builtin 把 PSL 数据编进库里，才能跟着树走。
- **openldap**：`--disable-slapd --disable-slurpd` 只留客户端库；关掉 SASL
  （`--without-cyrus-sasl`），否则多一条 cyrus-sasl 依赖链。
- **krb5**：自带 build system，是这 6 个里风险最高的（可能需要 `bison` / `python3`
  之类的构建期工具，且 `make` 目标不是标准的 `make install`）。实施时先单独
  `install` 一次这条 dep，确认能编过再接到 libcurl 的 feature 上。
- **libssh**：`-DWITH_ZLIB=ON -DWITH_CRYPTO=OPENSSL`（cmake）或 autotools 等价参数，
  两种都在上游 tarball 里；按仓库现有约定选 autoconf，不支持时再退到 cmake。
- **libunistring** / **libidn2**：标准 autoconf，`--disable-static` 由变体控制，
  无特殊参数。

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
| `recipes/dep/libcurl.star` | feature 2 → 9；公共 configure 补 `--without-libgsasl`；CA 三参数（方案 A） |
| `recipes/bundles/defaults.toml` | `[dep_features]` 加 `libcurl = ["ssl", "nghttp2", "zlib", "libidn2"]` |
| `recipes/bundles/php/{7.4,8.0,8.1,8.2,8.3,8.4,8.5,8.6}.toml` | 删 `component_presets.curl`，`default_components.curl = {}`，改注释 |
| `recipes/dep/{libunistring,libidn2,libpsl,libssh,krb5,openldap}.star` | 新增 |
| `recipes/catalog.toml` | 新增 6 条线 |
| `docs/design/FEATURES.md` / `docs/design/PRODUCT.md` | 见第 9 节 |

`recipes/dep/libcurl.star` 的 `ignored` 要补：`zstd`（Fedora 也关）、`libssh2`、
`libgsasl`、`ngtcp2`/`nghttp3`/`quiche`/`msh3`（HTTP/3 依赖栈未排期）、`c-ares`
（用 threaded resolver）、`winidn`（Windows 专用），每条写理由。

## 8. 验收

```bash
cargo run -- install php@8.5
./myphp-8.5 -r 'print_r(curl_version());' | head -20
ldd .phprt/opt/libcurl-*/lib/libcurl.so.4 | grep -E 'ssl|crypto|z|psl|idn|ssh|krb|ldap'

# 开关生效验证
cargo run -- install php@8.5 --component 'curl=dep:libcurl[ssl,nghttp2,zlib,libidn2]'
cargo run -- install php@8.5 --component 'curl=dep:libcurl[brotli,libpsl,libssh,ldap,gssapi]'

# CA 行为
./myphp-8.5 -r '$c=curl_init("https://curl.se/");curl_setopt($c,CURLOPT_RETURNTRANSFER,1);var_dump((bool)curl_exec($c));'
strings .phprt/opt/libcurl-*/lib/libcurl.so.4 | grep -E '^/etc/(ssl|pki)'   # 方案 A 下应为空

# 7.4 / 8.0 的 7.88 线
cargo run -- install php@7.4 --component 'curl=dep:libcurl[ssl,zlib,libidn2,libpsl,libssh,ldap,gssapi]'
```

另外要按仓库约定跑 `cargo fmt --all && cargo test --workspace && cargo clippy
--workspace --all-targets -- -D warnings && cargo build --workspace --release`。

## 9. 落地后要同步的文档

- `docs/design/FEATURES.md`：libcurl 的 9 个 feature 和 `ignored` 处置要能对上
  （`phprt audit` 口径）。
- `docs/design/PRODUCT.md`：CA 证书一段改成"libcurl 不烘死 CA 路径，运行时用
  `curl.cainfo` / `SSL_CERT_FILE` / `OPENSSLDIR` 三级回退"。
- `docs/manual/RECIPES.md`：新增 6 个 dep 的说明；`[dep_features].libcurl` 示例。
- 本文件落地后移到 `docs/history/completed/`，并从 `docs/README.md` 的未实现表格移除。

## 10. 风险与未决

1. **krb5 构建**：风险最高，先单独验证；如果构建成本过高，`gssapi` 可以先只留
   feature 不接 dep，等需要时再落。
2. **依赖互相可见**：`build_env` 把本次构建全部 deps 的前缀都塞进
   `CPPFLAGS`/`LDFLAGS`，上游的自动探测可能捡到并非 feature 选中的库。对策是所有
   可选库都写 `disable`（本方案已覆盖）。
3. **libpsl 的 PSL 数据**：必须 `--enable-builtin`，否则运行时找不到
   `/usr/share/publicsuffix/public_suffix_list.dat`。
4. **`--with-ca-fallback` 的语义**：它只影响"完全没有 CA 配置"的分支；调用方显式
   传了 `CURLOPT_CAINFO` 时不受影响，所以 PHP 的行为不变。
5. **CA 方案 A 的取舍**：libcurl 不再有发行版式的默认 bundle。如果要"和系统 curl
   完全一致"，就得选方案 B 并接受宿主路径烘死。
