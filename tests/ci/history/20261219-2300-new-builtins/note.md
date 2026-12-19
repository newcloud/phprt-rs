2026-12-19 23:00 内置扩展 bz2 / ldap / ftp / soap / snmp / xsl（含前置 DOM）全系列接入。

本轮变更：
- 新增依赖包：`packages/dep/libxslt/`（libxslt 1.1.43，兼容 libxml2 2.11 与 2.15；
  1.1.45 要求 libxml2 >= 2.15.1，不能用于 PHP 7.4/8.0）、`packages/dep/net-snmp/`
  （Net-SNMP 5.9.5.2，只构建客户端库 / netsnmp.pc / net-snmp-config，链接树内
  OpenSSL，关闭 agent/apps/manuals/mibs/Perl/Python；install 用 `make -j1 install`
  规避上游并行 relink 竞态）；openldap 依赖 artifacts 补上 `liblber`。
- PHP 7.4～8.6 各新增 `ext/{bz2,ldap,ftp,soap,snmp,xsl,dom}.star`，各
  `package.toml` 登记依赖线；bundle `[deps]` 增加 `libxslt = "1.1"`、
  `net-snmp = "5.9"`（`bzip2` / `openldap` 沿用 platform bundle 默认线）。
- 新组件默认不加入 `[default_components]`，保持现有产品/全扩展 bundle 默认签名。
- 兼容细节：
  - `xsl` 需要 `dom` 组件（7.4～8.3 configure 检查 DOM，运行时也需要 DOM 类）；
  - 7.4～8.3 的 `ext/xsl/php_xsl.h` 包含 `"../dom/xml_common.h"`，xsl recipe 的
    `prepare` 把已安装的 DOM 头复制到 standalone 构建目录的 `../dom`；
  - 8.5/8.6 的 DOM 引用 PHP 源码树内 `ext/lexbor/lexbor` 头文件，phpize 构建找不到，
    `dom` 在这两个系列只声明 `static`（7.4～8.4 支持 static/shared）；
  - `ftp` 的 SSL 开关在 8.4 从 `--with-openssl-dir` 改为 `--with-ftp-ssl`，按系列
    记 ignored；产品启用 openssl 时 FTP-SSL 由上游隐式打开；
  - `ldap` 不启用 Cyrus SASL，`--with-ldap-sasl` 记 ignored。
- 文档同步：docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md、
  docs/plan/PHP-EXTENSIONS.md；单测更新 src/package.rs 组件 recipe 计数
  （27→34）与 tests/static_plan.rs 的 8 系列 × 6 组件（xsl 带 dom）plan 覆盖。

验证结果：
- 8 个系列 × 6 个组件（xsl 同时选 dom）`plan` 全部通过，依赖与 configure 开关正确；
- PHP 7.4 全部 7 个组件 shared 真实编译/安装/加载通过（bz2 压缩往返、ldap 函数、
  ftp_connect、SoapClient、snmpget、DOMDocument、XSLTProcessor 实际执行 XSLT 转换）；
- PHP 8.6 上 7 个组件真实编译/加载通过；其中 bz2/ldap/ftp/soap/snmp/dom 为静态编入
  `bin/php`（`-n -m` 可见，ldd 不动态链接 bz2/ldap/lber/netsnmp，功能与 XSLT 转换
  通过），xsl 为 shared（加载并链接树内 libxslt/libexslt）；
- `audit php@8.6`：新组件上游选项全部有 configure/ignored 处置；只剩预存的
  parallel/ssh2 源码未解压提示；
- 干净根 `/tmp/opencode/php-newbuiltins-static-test` 用
  `install php@8.6 --component bz2 ... --component xsl` 重新装 PHP 8.6.1：
  7 个组件全部 static fold 进 `bin/php`（`-n -m` 可见 bz2/ldap/ftp/soap/snmp/dom，
  同时 xsl 可用），`bzcompress`/`ldap_escape`/`ftp_connect`/`SoapClient`/`snmpget`/
  `DOMDocument`/`XSLTProcessor` 实际转换全部通过；未加 `--static` 时依赖库按默认
  走 shared（树内 lib/phprt），net-snmp 新 recipe 的 shared install 通过；
- 最小静态链接（新根，`--static --disable-default-component ...`，保留 libxml，
  关闭 PHP openssl 扩展）真实构建通过：`php -n -m` 有 bz2/ldap/ftp/soap/snmp/dom/xsl，
  `bzcompress`/`ldap_escape`/`ftp_connect`/`SoapClient`/`snmpget`/`DOMDocument`/
  `XSLTProcessor` 实际转换全部通过，`ldd bin/php` 不再动态链接
  bz2/ldap/lber/netsnmp/xslt/exslt/xml2/ssl/crypto。
- 修复静态链接配置失败：PHP ldap config.m4 不读取 libldap.pc 的 Libs.private，
  openldap 静态库 + 未启用 PHP openssl 时 configure 链接检查缺 `-lssl -lcrypto`；
  ldap 组件 recipe 用 `env = {"LIBS": "-lssl -lcrypto"}` 预置，配合 PHP_ADD_LIBRARY
  的前置顺序得到 `-lldap -llber ... -lssl -lcrypto`。
- 全量 `cargo test -q` 通过（EXIT=0，无失败用例；含 8 系列新增 plan 回归测试）。
