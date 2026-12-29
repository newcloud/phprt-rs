# 扩展与依赖的 feature

> 产品构建目标（PHP 的 cli / fpm / cgi）不是 feature，见 [DOMAIN.md](DOMAIN.md)。
> feature 是组件 / 依赖库内部的编译开关；target 是产品本次要生成的目标，
> 用 `--sapi` 选择，默认值在 bundle 的 `[sapi] default`。

本文件是新增或修改 recipe 时必须走的流程。目标只有一条：**上游有哪些开关，是 agent 主动盘点并逐个处置的，不是等人来提醒。**

处置只有三种，都要在 recipe 里留下痕迹：

| 处置 | 写法 | 什么时候用 |
| --- | --- | --- |
| 固定 | `configure` / `dep_configure` / `component_configure` | recipe 自己决定，用户不需要选 |
| 固定（单值选项） | `configure_options` | 多个来源要给同一个选项追加值（nginx 的 `--with-*-opt`） |
| 暴露 | `features`（扩展自己 / 依赖库） | 用户可能想开或关 |
| 暴露且带依赖 | `features.<名字>.needs` | 开关需要额外的库，只在该开关选中时引入 |
| 不暴露 | `ignored` + 理由 | 看过，但这次不提供 |

## 1. 流程

```bash
# 1. 先解压一次源码（audit 读上游的 config.m4 / configure --help）
phprt install php@8.5

# 2. 对照上游选项清单
phprt audit php@8.5

# 3. 逐个处置：写进 features / dep_configure / component_configure，或写进 ignored 并给理由

# 4. 再跑一次，直到没有「未处理」
phprt audit php@8.5

# 5. 决定默认值，写进 bundles/product/<产品>/<产品>@<系列>.toml
```

`audit` 的输出形态：

```text
component:openssl
  source  .phprt/build/build-php@8.5/php/php-8.5.12/ext/openssl
  --with-openssl                     configure
  --with-openssl-argon2              feature argon2
  --with-openssl-legacy-provider     ignored: 会改变默认 TLS 行为，需要单独验证
  --with-system-ciphers              ignored: 依赖系统 cipher 配置，构建不可复现
  feature argon2                   默认开  requires product 8.4/8.5/8.6，dep:openssl 3.5/4.0
  feature jpeg                     预设开  --with-jpeg
```

- 扩展 recipe 有「未处理」→ 命令失败（退出码 1）。
- `默认开` 表示扩展默认安装时就启用；`预设开` 表示只在 `--component 名字` / `add 名字`
  时由 `[component_options.<组件>."<作用域>"]` 启用，不会让扩展默认安装。
- 依赖库只报数量，不失败：库的绝大多数选项由 recipe 固定，不需要全部做成 feature。
- `ignored` 里写了上游不存在的选项 → 也算未处理（防止拼写错误）。
- `PHP_ARG_ENABLE` 的选项在 audit 里按 `--enable-*` 形式显示；`ignored` / `configure`
  里写 `--disable-*` 或 `--enable-*` 都能匹配，以上游 `config.m4` 的实际写法为准。
- 同一个 component recipe 覆盖多个版本线（或产品系列）时，上游选项会增删：只在某条线上
  存在的选项按 `line` / `product_series` 拼进 `ignored`，不要写进所有版本共用的表，
  否则另一条线的 `audit` 会报「ignored 但上游没有这个选项」。
- 源码没解压时会提示先安装一次，不会假装通过。

## 2. 组件 feature 与依赖 feature 的区别

| | 组件 feature | 依赖 feature | 组件依赖 feature |
| --- | --- | --- | --- |
| 归谁 | PHP 扩展自己 | 依赖库 | 另一个 PHP 扩展组件 |
| 怎么开 | `--component 组件=feature:[名字]` | `--component 组件=dep:依赖[名字]` 或 `--dep '依赖=feature:[名字]'` | `--component 组件=component:组件[名字]` |
| 怎么关 | `feature:[-名字]`，全关 `feature:[-*]` | `dep:依赖[-名字]` 或 `--dep '依赖=feature:[-名字]'` | `component:组件[-名字]` 或目标的 `feature:[-名字]` |
| 声明位置 | component 的 `features` | dep 的 `features` | 父组件 `component_configure` + 目标组件的 `features` |
| 例子 | openssl 的 `argon2` | libcurl 的 `ssl` / `nghttp2` | 父组件 `needs = [component("raphf")]`，`component:raphf[foo]` |

三层列表都支持 `名字` / `-名字` / `-*` 集合表达式：在默认集合上加减，`-*` 先清空，组合规则
见 2.3。组件 `dep:NAME[...]`、`--dep 'NAME=feature:[...]'` 都是同样的加减，要替换依赖的完整
集合写 `-*,…`。

依赖库的 `features.*.configure` 是该 feature 打开时给**库**的编译参数；`disable` 是没打开时给库的
关闭参数。依赖 feature 还可以用 `make` 声明启用后追加的构建 / 安装命令（只用于 dep
feature）；命令在基础 Flow 之后、变体库清理之前按 feature 名顺序展开执行，并进入
`build_id` 和 `plan`。组件 feature 也支持 `disable`：未选中且可用时追加到组件 / 产品
configure，用来关掉上游默认 ON 的选项。扩展的 `dep_configure` 是选中 `dep:依赖` 时给
**扩展**加的编译参数；`component_configure` 是选中 `component:组件` 时给**扩展**加的
编译参数，并与 `component_deps` 的 feature 转发一起作用于 PHP 组件依赖。

### 2.1 依赖库多个后端时怎么切 feature

依赖库有多个外部后端时，按**定位方式**决定粒度，不要一律合并：

- 后端只能靠同一个 `-DCMAKE_PREFIX_PATH` 定位，而 dep feature 的 `configure` 只是追加、
  同一条 `-D` 后写覆盖前写 → 合成一个 feature。
- 上游对每个后端单独 `find_package(<Name>)`，并且顶层开了 CMP0074 → 每个后端一个 feature，
  用 `-D<Name>_ROOT={dep:...}` 指到树内前缀（libtiff 的 `webp` / `zstd` / `lzma` / `jbig` /
  `lerc` / `libdeflate`，libzip 的 `bzip2` / `lzma` / `zstd`）。`<Name>` 按上游包名写，
  大小写不能猜：libtiff 查询的是小写 `liblzma`，变量只能是 `liblzma_ROOT`；libzip 的
  BZip2 / LibLZMA / zstd 分别用 `BZip2_ROOT` / `LibLZMA_ROOT` / `zstd_ROOT`。
- 走 `<Name>_ROOT` 时，验收必须查生成的头文件（如 `tif_config.h` / `tiffconf.h`），
  不能只看编译成功：上游改名或去掉 CMP0074 后 `find_package` 会找不到，库会静默少一个后端。

### 2.2 产品 feature

产品 feature 和组件 / 依赖 feature 一样是用户可选的编译开关。产品 recipe 的
`features` 表达「这个开关会带进哪个依赖、追加哪些 configure 参数」，默认启用集合
写在 bundle 的 `features`；用户用 `--feature` 显式开启或关闭。

```python
TARGET = product(
    needs = ["openssl", "libaio", "ncurses"],
    features = {
        "rocksdb": feature(
            configure = ["-DWITH_ROCKSDB=ON"],
            disable = ["-DWITH_ROCKSDB=OFF"],
            artifacts = ["lib/plugin/ha_rocksdb.so"],
            desc = "RocksDB 存储引擎（MyRocks）",
        ),
        "router": feature(
            configure = ["-DWITH_ROUTER=ON"],
            disable = ["-DWITH_ROUTER=OFF"],
            artifacts = ["bin/mysqlrouter", "bin/mysqlrouter_keyring"],
            verify = ["{tree}/bin/mysqlrouter --version"],
            desc = "MySQL Router（读写分离 / 高可用路由）",
        ),
    },
    build = cmake(configure = [...]),
)
```

```toml
[product]
product = "greatsql"
series = "8.4"
package_name = "greatsql"
tag = "default"
features = []
```

- 支持 `needs` / `configure` / `configure_options` / `disable` / `requires` /
  `artifacts` / `verify` / `desc`。
- feature 选中时，`needs` 并进产品的依赖闭包，`configure` 追加到产品参数末尾，
  `configure_options` 按选项名合并，`artifacts` 并入产品产物（签名、rpath、安装树
  记录都用同一份），`verify` 在安装后逐条执行。依赖必须在 bundle `[deps]` 里能
  绑定，否则报错并提示补线。
- feature 未选中且可用时，`disable` 追加到产品参数，用来关掉上游默认 ON 的选项；
  没有 `disable` 就什么都不加。
- `artifacts` 是安装树相对路径，只支持 `{name}`；`verify` 每条是一个完整 shell
  命令，支持 `{tree}`；`desc` 只显示在 `show`。
- 可用性由 `requires` 决定：产品系列、原生平台、宿主命令、依赖线。显式选中的
  feature 不可用直接报错；bundle 默认值不可用时提示并跳过。
- 本次启用集合 = `bundle.features` 上求值 state / CLI 的集合表达式（见 2.3）。
  state 只保存表达式，bundle 默认值不写回；`--feature=` 清空表达式，回到 bundle 默认。
- 开关会进 `scheme` 和方案指纹：只改 feature 集合也会让 `install` 认为方案变化，
  提示用 `--reinstall` 覆盖。选择变化只重编产品，依赖按现有缓存复用。
- 典型用途是「把上游同一个产品的可选后端 / 工具编进同一棵安装树」：GreatSQL 的
  `rocksdb` / `router` 默认关，`--feature rocksdb,router` 在默认集合上打开，
  产物是产品树里的插件 `.so` 和 `bin/mysqlrouter`，不需要额外装一个产品。
- PHP 7.4 / 8.0 / 8.1 也用同名 feature `xcrypt`，但只写 `needs`：PHP 的
  configure 和 Makefile 都使用 `LDFLAGS`，构建环境已经把依赖的 `-L` 注进去，
  不需要像 nginx 那样用 `--with-ld-opt` 指路径。8.2 起 PHP 默认用自带的 crypt
  实现，不再链接系统 libcrypt，所以不启用这个 feature。

### 2.3 三层共用的集合表达式

产品、组件、依赖三层的 feature 列表使用同一套语法：

```text
FeatureList := Item ("," Item)*
Item        := NAME | "-" NAME | "-*"
```

- 每一项都在本层 base（前一层的结果）上加减：`名字` 开，`-名字` 关。
- `-*` 先去掉 base 的全部项，和它在列表里的位置无关：清空写 `[-*]`，精确集合写 `[-*,a,b]`。
- 不写表达式：沿用 base。
- 同一列表里 `x` / `-x` 同时出现、`-*` 写两次、未知名字都报错。
- 旧写法 `...` 和 `[]` 报错并给出新写法（`[...,x]` → `[x]`，`[]` → `[-*]`）；bundle 里的
  `features = []` 同样报错，清空写 `["-*"]`，不改默认就删掉这一行。
- 规范顺序：`-*` 在最前，正项按名字排序，负项按名字排序。

| 意思 | 写法 |
| --- | --- |
| 在默认上再开 x | `[x]` |
| 在默认上关掉 x | `[-x]` |
| 清空 | `[-*]` |
| 只要 x、y | `[-*,x,y]` |
| 回到默认 | 不写；产品 `--feature=` |

| 层 | base | state 表达式 | CLI 表达式 |
| --- | --- | --- | --- |
| 产品 | bundle `features` | `ProjectState.features` | `--feature` |
| 组件 | `[component_options]` 匹配作用域的 `features` | `ComponentState.features` | `component=feature:[...]` |
| 依赖 | 匹配最终 `(槽, 包, 包线)` 的 `[dep_options]` `features` | `DepState.features` | `--dep 'x=feature:[...]'` |

- 组件的 `dep:NAME[...]`、产品 recipe 的 `deps` 是**请求**，和上面同一套加减规则；多个组件对
  同一依赖的请求合并时显式关闭优先。`--dep 'NAME=feature:[...]'` / state 在请求之后合成。
- bundle 各层同样以前一层结果为 base：Platform `[dep_options]` → Platform 条件块
  `[target.'cfg(…)'.dep_options]` → Product Bundle `[dep_options]`；作用域格式、对象、槽 /
  Provider 写错直接在加载 / 离选校验报错。
- CLI 在 state 上合成：CLI 有 `-*` 时替换 state，否则加减合到 state 上，同名以 CLI 为准。
- State schema 为 v18：v8 及更早的产品 / 依赖 feature 列表前补 `...`（v9 起的替换语义）；
  v9→v10 新增 `target` / `tag` / `package_name`；v10→v11 新增 `platform_bundle`；
  v11→v12 把旧 State 已解析值按当时组件线 / 包线记为 `migrated` 快照（同作用域生效、
  换线 / 换 Provider 不继承并在同步后清理，`show` 标明来源）；v12→v13 新增 `strip`；
  v13→v14 拆出组件显式线 `component_bindings`，旧 `php-<系列>` `package_name` 归一为
  自然名；v14→v15 新增 `lto`；v15→v16 把 `lto` 拆成 `product` / `build_environment` 两个作用域；
  v16→v17 新增显式编译器选择 `compiler`；v17→v18 feature 表达式改成加减语义：带 `...` 的
  去掉 `...`，不带 `...` 的非空列表（原来是替换）前补 `-*`，`["[]"]` 改成 `["-*"]`，组件请求
  （`deps` / `component_deps`）里的 `[]` 改成 `-*`。
- `scheme` 导出 State 里的显式表达式（含 `-*`），不导出 Bundle 默认值；
  `--feature=` 只清空产品表达式，`--feature=-*` 才是显式空集合。


#### 可组合的 configure 选项：`configure_options`

有些上游把选项做成单值（同一个选项出现两次，后一个覆盖前一个），比如 nginx 的
`--with-cc-opt` / `--with-ld-opt`。这种选项用 `configure_options` 声明：

```python
configure_options = {
    "--with-cc-opt": [
        "-I{dep:openssl}/include",
        "-I{dep:pcre2}/include",
        "-I{dep:zlib}/include",
    ],
    "--with-ld-opt": [
        "-L{dep:openssl}/lib",
        "-L{dep:pcre2}/lib",
        "-L{dep:zlib}/lib",
    ],
},
```

key 是选项名，value 是参数值列表；每个值单独写一项，支持 `{tree}` / `{dep:名字}`
等已有占位符。它和普通 `configure` 的区别：

| | `configure` | `configure_options` |
| --- | --- | --- |
| 形式 | 完整的参数列表 | 选项名 → 值列表 |
| 同名选项 | recipe 自己拼成一整串 | 由 phprt 合并成一条参数 |
| 谁能追加 | 只有 recipe 自己 | 产品基础值 + 启用的产品 feature |
| 结果 | 原样展开 | 每个选项只生成一条 `选项名=值 值 ...` |

合并规则：

- 产品 recipe 的 `configure_options` 是基础值；启用的产品 feature 按 bundle
  `features` 里写出的顺序追加。
- 同一个 key 的值只累加，不自动去重，保持声明顺序（`-L` 的顺序可能影响链接结果）。
- 不同 key 各自生成一条参数，互不影响。
- 合并结果作为**一个** configure 参数传入，不是拆成多条同名参数。
- 同一个选项不能同时写在 `configure` 和 `configure_options` 里；feature 与产品之间
  也按同样规则检查，加载时直接报错。
- 普通参数（`--with-http_ssl_module`、`--prefix={tree}`）照常写在 `configure` 里，
  不会被自动合并；是否合并由 recipe 显式选择。

nginx 的 `xcrypt` 是实际例子：基础值是 OpenSSL / PCRE2 / zlib 的三个 `-L`，
feature 只追加 libxcrypt 一个值；libxcrypt 的 static 变体由
`bundles/product/nginx/nginx@1.29.toml`（1.30 / 1.31 同名文件各自声明）的
`[dep_options.libxcrypt."4.5"] variant` 指定：

```python
features = {
    "xcrypt": feature(
        needs = ["libxcrypt"],
        configure_options = {
            "--with-ld-opt": ["-L{dep:libxcrypt}/lib"],
        },
    ),
},
```

未启用时只生成基础的三个 `-L`；启用后合并成一条
`--with-ld-opt=-L...openssl... -L...pcre2... -L...zlib... -L...libxcrypt...`，
即 `plan` 和构建命令里看到的最终参数。以后新增依赖只改基础列表一处。

## 3. 常用度判定

盘点的第一道筛子是常用度，不是「能不能做」。命中即停：

1. **常用 / 有明确需求** → 开发。需要新依赖就先加 dep recipe，把依赖写进 feature 的
   `needs`，不要因为麻烦就记成 `ignored`。
2. **少用** → `ignored`，理由以 `少用：` 开头，写清场景。
3. **只影响调试、覆盖率、开发者模式** → `ignored`，理由以 `调试用途：` 开头。
4. **常用但当前缺依赖** → `ignored`，理由以 `缺依赖（未排期）：<库名>` 开头，
   让它在下一次盘点里能被一眼找出来，而不是混在“少用”里。

按这个筛子判断之后的处置：

- 影响产物行为、用户可能有不同选择 → 做成 feature。
- 需要新库且常用 → 做成 feature + `needs` + 新 dep。
- 其余 → 在 `configure` / `dep_configure` 里固定。

依赖库的 feature 只做「消费扩展可能请求的开关」，典型是外部库集成：`ssl`、`nghttp2`、
`brotli`、`zstd`、`idn`。不要为列出全部 182 个 libcurl 选项而做 182 个 feature。

### 3.1 当前判定

| 上游选项 | 判定 | 落地 |
| --- | --- | --- |
| openssl `--with-openssl-argon2` | 常用，依赖已在编 | feature，默认开 |
| openssl `--with-openssl-legacy-provider` | 有需求（老证书、MD4/RC4/DES） | feature，默认关 |
| openssl `--with-system-ciphers` | 少用 | ignored |
| openssl `--with-kerberos`（8.0 ~ 8.3） | 少用，需要系统 krb5 | ignored |
| openssl `--with-openssl-argon2` / `--with-openssl-legacy-provider` | 8.4 起才有 | feature，requires php 8.4+ |
| pdo_mysql `--with-zlib-dir`（7.4～8.3，8.4 起上游删除） | 无作用：7.4 只用于 libmysqlclient，8.0～8.3 只声明不使用；mysqlnd 的 zlib 由 `needs` 提供 | ignored |
| mysqli / pdo_mysql 的 mysqlnd 压缩依赖 | 常用（mysqlnd 压缩协议默认开启，上游 configure 独立探测并链接 zlib） | 组件 `needs = ["zlib"]`，`[components.mysqli.deps]` / `[components.pdo_mysql.deps]` 允许 `zlib = ["1.3"]`；不暴露 `--disable-mysqlnd-compression-support` |
| dba `--with-cdb` / `--enable-inifile` / `--enable-flatfile` | 常用，随源码附带、无外部依赖；上游开启 dba 时默认开 | feature，`php@` bundle 默认开；未选中时用 `disable` 传 `--without-cdb` / `--disable-inifile` / `--disable-flatfile` |
| dba `--with-db4` / `--with-qdbm` / `--with-lmdb` | 有需求（Debian 默认开启这三个） | feature，分别 `needs=["berkeley-db"]` / `["qdbm"]` / `["lmdb"]`，默认关 |
| dba `--with-gdbm` / `--with-ndbm` / `--with-dbm` / `--with-db1`～`--with-db3` / `--with-tcadb` | 少用：gdbm 为 GPL 且不能与 qdbm 同开；其余为旧接口或已停维护的库 | ignored |
| odbc `--with-unixODBC` | 常用（Linux 标准 ODBC 驱动管理器，pkg-config `odbc`） | 固定 configure，依赖 `unixodbc`；shared 独立构建额外传 `--without-*` 并 `prepare` 给非 unixODBC 的 `PHP_ARG_WITH` 补 `[no],[no]` |
| odbc `--with-ibm-db2` / `--with-custom-odbc` / `--with-iodbc`（8.5/8.6 仍有；7.4～8.4 也有） | 少用：IBM DB2 专有客户端、自定义客户端或另一套驱动管理器 | ignored |
| odbc 7.4～8.4 `--with-adabas` / `--with-sapdb` / `--with-solid` / `--with-empress` / `--with-empress-bcs` / `--with-esoob` / `--with-dbmaker` / `--with-odbcver` | 少用：已停止维护或专有客户端、旧 ODBC 版本兼容开关；8.5 起上游删除 | ignored（7.4～8.4） |
| pdo_odbc `--with-pdo-odbc=unixODBC` | 常用（PDO ODBC 驱动） | 固定 configure，依赖 `unixodbc` 与组件 `pdo` |
| swoole `--enable-cares` | 常用（异步 DNS） | feature + `needs=["c-ares"]`，默认关 |
| swoole `--enable-brotli` / `--enable-zstd` | 6.3 有一定需求，依赖已有 brotli / zstd | 6.3 feature `brotli` / `zstd`（`needs=["brotli"]` / `["zstd"]`，默认关）；其它线 `ignored` |
| libxml2 `--with-zlib` / `--with-iconv` | 常用（压缩读取与字符编码转换），Fedora / Debian 的 libxml2 均开启 | dep feature `zlib`（`needs=["zlib"]`） / `iconv`，默认开（`[dep_options.libxml2."libxml2@2.15"]` / `"libxml2@2.11"`） |
| libxml2 `--with-lzma` | 少用且压缩输入有安全风险（zip bomb / 解压路径历史漏洞，2.11 同样存在）；2.15 已移除 LZMA 支持 | 仅 2.11 线 dep feature `lzma`（`needs=["xz"]`），默认关；2.15 线无此 feature |
| libxml2 `--with-icu` / `--with-readline` / `--with-python` | PHP 的 libxml 用不到 | 固定关闭，避免探测系统库 |
| swoole iouring / liburing / uring-socket | 6.3 性能向，依赖内核与 liburing | 6.3 feature `iouring` / `uring-socket`（`needs=["liburing"]`，requires Linux，默认关）；`--with-liburing-dir` ignored（走 pkg-config）；其它线 ignored |
| swoole mysqlnd / sockets / sqlite / pgsql / ssh2 / ftp | 6.3 可独立选择，依赖已有 sqlite / libpq / libssh2 | 6.3 feature `mysqlnd` / `sockets` / `sqlite` / `pgsql` / `ssh2` / `ftp`，默认关；ssh2 / ftp 与同名 PHP 扩展冲突；其它线 ignored |
| swoole odbc / oracle / firebird | swoole 的 ODBC 集成未排期（unixODBC 已有依赖）；Oracle / Firebird 缺少专有客户端库 | `ignored` |
| swoole `--enable-swoole-thread` / `--enable-swoole-coro-time` | 6.3 可选能力 | 6.3 feature `thread`（requires `thread_safety=zts`）/ `coro-time`，默认关；其它线 ignored |
| swoole asan / debug / debug-log / trace-log / coverage / dev / thread-context | 调试或开发用 | `ignored`（调试用途） |
| xdebug `--with-xdebug-compression` | 少用 | 缺依赖（未排期）：zlib |
| xdebug `--enable-xdebug-dev` | 开发用 | 调试用途 |
| gd `--with-jpeg` | 常用 | feature `jpeg`，默认关；需要时显式打开 |
| gd `--with-webp` | 常用 | feature `webp`，默认关 |
| gd `--with-freetype` | 常用 | feature `freetype`，默认关 |
| gd `--with-avif` | 常用但依赖较大 | feature `avif` + `needs=["aom","avif"]`，默认关 |
| gd `--with-tiff` | 常用，PHP 8.6 起才有 | feature `tiff` + `needs=["libtiff"]`，默认关，requires php 8.6 |
| gd `--with-heif` | 常用，PHP 8.6 起才有 | feature `heif` + `needs=["libheif"]`，默认关，requires php 8.6 |
| gd `--with-imagequant` | 调色板量化，PHP 8.6 起才有 | feature `imagequant` + `needs=["libimagequant"]`，默认关，requires php 8.6 |
| gd `--with-uhdr` | UltraHDR，PHP 8.6 起才有 | feature `uhdr` + `needs=["libultrahdr"]`，默认关，requires php 8.6 |
| gd `--with-external-gd` / `--with-xpm` / `--enable-gd-jis-conv` | 少用 | ignored |
| libjpeg-turbo `WITH_SIMD` | 常用（性能） | dep feature `simd`；全局默认在 x86_64 开启，`requires.commands=["nasm"]` |
| libzip `ENABLE_OPENSSL` | 常用（读写 AES 加密的 zip） | dep feature `encryption` + `needs=["openssl"]`，默认开（`[component_options.zip."8.5"] deps`） |
| libzip `ENABLE_BZIP2` / `ENABLE_LZMA` / `ENABLE_ZSTD` | 常用（读写 bzip2 / lzma / zstd 压缩的 zip），Fedora spec / Debian 包全开 | dep feature `bzip2` / `lzma` / `zstd`，分别 `needs=["bzip2"]` / `["xz"]` / `["zstd"]`，用 `BZip2_ROOT` / `LibLZMA_ROOT` / `zstd_ROOT` 定位；默认开（`[dep_options.libzip."libzip@1.12"] features = ["bzip2", "lzma", "zstd"]`） |
| libtiff `jpeg` / `old-jpeg` / `zlib` / `pixarlog` | TIFF 基线压缩，Fedora 全开 | configure 固定开 |
| libtiff `webp` / `zstd` / `lzma` / `jbig` / `lerc` | 常用，Fedora 43 spec 全开（LZMA2 自 4.7.2-3 起） | dep feature，默认开（`[dep_options.libtiff."libtiff@4.7"]`）；每个后端一个 feature，用 `<Name>_ROOT` 定位，见 §2.1 |
| libtiff `libdeflate` | Deflate 加速后端，Fedora 不开 | dep feature，默认关，显式 `dep:libtiff[libdeflate]` |
| libtiff 内部算法 / `jpeg12` / tools / docs | 上游默认或按 libjpeg-turbo 自动探测，与用户选择无关 | 内部算法不传参（默认开）；`jpeg12` 自动；`tiff-tools` / `tiff-tests` / `tiff-contrib` / `tiff-docs` / `tiff-cxx` / `tiff-opengl` 固定关 |
| libcurl 的 TLS / HTTP2 / zlib / IDN / GSSAPI / brotli / PSL / libssh / LDAP | 常用，Fedora common 段和 full 段都打开 | dep feature；默认只开 Fedora common 的 `ssl` / `nghttp2` / `zlib` / `libidn2`（`[dep_options.libcurl."libcurl@8.23"]`），其余显式选择 |
| libcurl `zstd` / `libssh2` / `libgsasl` / HTTP/3 / c-ares / winidn | Fedora 明确关，或依赖栈未排期 | `zstd` / `libssh2` / `libgsasl` / `ngtcp2` / `nghttp3` 在 configure 里固定关闭；`quiche` / `c-ares` / `winidn` 记 `ignored` |
| libcurl CA 路径 | 固定策略（不暴露开关） | `--without-ca-bundle --without-ca-path --with-ca-fallback`，不把构建机路径烘死进产物 |
| libcurl `curl` / `wcurl` / `curl-config` | 默认不构建命令行工具；PHP 扩展通过 pkg-config 取编译链接参数 | 8.23 基础 configure 加 `--disable-docs`（7.88 无此选项）；默认只构建并安装库、头文件和 `libcurl.pc`；dep feature `bin` 默认关，追加 `make -C src install-binPROGRAMS` / `make install-binSCRIPTS` / 8.23 的 `make -C scripts install-dist_binSCRIPTS`（7.88 无 wcurl） |
| OpenSSL `apps` / `no-apps` | 默认不构建 `openssl` 命令行程序；3.5 / 4.0 支持 `no-apps`，1.1.1 / 3.0 的 Configure 不认该选项 | 3.5 / 4.0 线 dep feature `apps`（`configure=["enable-apps"]`、`disable=["no-apps"]`），默认关；1.1.1 / 3.0 线无此 feature |
| ncurses 库形态 / debug 库 | 一次只装本变体的 `.so` 或 `.a`，不需要 debug 库 | configure 固定 `--without-debug`；shared / static 变体的 `on` / `off` 分别传 `--with-shared` / `--without-shared`、`--with-normal` / `--without-normal` |
| PHP `phpdbg` | 产品 `TARGETS` 没有 phpdbg | 产品 configure 固定 `--disable-phpdbg` |
| sqlite `--column-metadata` | 常用（PDO `getColumnMeta()` 要这些 API） | dep feature `column_metadata`，默认开（`[component_options.sqlite3."<系列>"]` / `.pdo_sqlite` 的 `deps`） |
| redis `--enable-redis-{igbinary,msgpack}` | 少用：要对应序列化扩展 | ignored，序列化用 redis 自带实现 |
| redis `--enable-redis-{lz4,zstd}` / `--with-lib{lz4,zstd}` | 少用 | ignored，未排期 |
| redis `--enable-redis-lzf` / `--with-liblzf` | 常用（压缩） | feature `lzf`，默认关（自带 liblzf） |
| apcu `--enable-apcu-{debug,clear-signal,mmap,rwlocks,spinlocks}` / `--enable-{coverage,valgrind-checks}` | 调试或默认行为切换 | ignored |
| memcached `--enable-memcached-{igbinary,msgpack}` | 少用：要对应序列化扩展 | ignored |
| memcached `--enable-memcached-protocol` / `--with-system-fastlz` / `--with-zstd` / `--enable-debug` | 少用 / 调试 | ignored |
| memcached `--enable-memcached-{session,json}` / `--disable-memcached-sasl` | 常用 | configure 固定 |
| imagick `ac_cv_func_omp_pause_resource_all=no` | 必需 | configure 固定；ImageMagick 关了 OpenMP，不链接 libgomp |
| igbinary `--with-igbinary` | 旧写法（config.m4 里的注释模板） | ignored |
| ssh2 / amqp / rdkafka / yaml / msgpack / protobuf | 只有正向开关 | configure 固定，无 ignored |
| mysqli `--with-mysql-sock` | 少用：mysqlnd 用编译期默认 socket | ignored |
| mbstring `--enable-mbregex` | 常用（multibyte 正则） | configure 固定开，oniguruma 在树内 |
| opcache `--disable-opcache`（7.4～8.4） | 默认启用；上游启用时只能 shared | 组件 `configure` + 产品 `bundled_disable`；8.5 起上游删除了该选项 |
| opcache `--disable-opcache-jit` / `--disable-huge-code-pages` | 运行时分别由 `opcache.jit`、`opcache.huge_code_pages` 控制 | ignored，编译期保持上游默认 |
| opcache `--with-capstone`（8.3+） | 调试用途：JIT 反汇编 | ignored |
| zlib / sqlite3 / pdo_sqlite / zip / sodium / ffi / gettext / pcntl / sockets / shmop / sysv* / pdo_mysql | 只有正向开关 | configure 固定 |

PNG 不是 feature：PHP 8.5 / 8.6 gd 强制依赖 libpng，`--enable-gd` 就带上。

### 3.2 宿主机命令与平台条件

feature 可以要求 PATH 里存在某个命令，或限制原生平台：

```python
"simd": feature(
    configure = ["-DWITH_SIMD=ON", "-DREQUIRE_SIMD=ON"],
    disable = ["-DWITH_SIMD=OFF"],
    requires = {
        "commands": ["nasm"],
        "platform": 'cfg(target_arch = "x86_64")',
    },
)
```

- `requires.platform` 只允许 Target 键（`target_arch` / `target_os` / `target_family` /
  `target_pointer_width` / `target_endian` / `unix` / `windows`）；发行版条件只用于 Bundle。
- `requires.thread_safety` 要求父产品使用指定线程模型（如 `zts`）；
  与当前 `--thread-safety` 不一致时在选择阶段报错并提示需要的取值。
- 显式选择不满足时在构建前报错，并提示缺的命令或当前平台。
- Bundle 默认（无论来自 `[component_options]` 还是 `[dep_options]`）条件不满足时告警并
  丢弃该 feature，不引入 `needs`；CLI / State 显式选择不满足时在 Plan 阶段报错。
- 未知 feature / mode / variant 名无论来自 Bundle 默认还是 CLI / State / `migrated` 快照
  都始终报错。
- `needs` 只用于 dep recipe，不能把 `nasm` 写进 `needs`。
- dep 的 feature 只允许 `requires.commands` 和 `requires.platform`。

## 4. 要不要默认开启

默认值只写在 Bundle，不写进 recipe：

- `bundles/platform/fedora43.toml`（默认）与 `debian13.toml`（非默认）：跨产品共享的依赖默认（`[deps]` / `[dep_options]`）。
- `bundles/product/<产品>/<产品>@<系列>.toml`（default Tag）或 `<产品>-<tag>@<系列>.toml`（非默认 Tag）：产品形态默认和覆盖。
- `[default_components]`：默认安装哪些扩展（条目只写 `{}`）；
- `[component_options.<组件>."<作用域>"]`：扩展被选中时默认开哪些 feature，不决定是否默认安装。

当前全局默认：

```toml
# bundles/platform/fedora43.toml（default = true）
[deps]
zlib = "zlib-ng-compat@2.3"
jpeg = "libjpeg-turbo@3.1"
bzip2 = "bzip2@1.0"
xz = "xz@5.8"
zstd = "zstd@1.6"

[dep_options.libzip."libzip@1.12"]
features = ["bzip2", "lzma", "zstd"]

[target.'cfg(target_arch = "x86_64")'.dep_options.jpeg."libjpeg-turbo@3.1"]
features = ["simd"]
```

依赖默认 Feature 的作用域是槽 + 最终 `(package, package_line)`：

- 同名包可简写为 `"<包线>"`（例如 `[dep_options.libzip."1.12"]`）；
- Provider 必须写包名与包线（例如 `[dep_options.zlib."zlib-ng-compat@2.3"]`），逻辑线只
  用于消费者约束；
- 作用域不匹配（换线、换 Provider、来源非 managed）不应用也不报错。

同一个 Feature 出现在多层时按合并顺序以后层为准，**CLI / State 显式选择 > 系列 > 产品 >
全局**。Bundle 默认不可用时告警并跳过；CLI / State 显式选择不可用报错；未知名字始终报错。
默认 Feature 只在对应依赖真正进入最终依赖图时检查和应用。

- `[dep_options]` 的 `features` 允许 `-名字` 减掉低层默认；同一名字以后写的层为准
  （系列 > 产品 > 全局）。
- 组件的 `dep:依赖[-名字]` 显式关闭优先于其他组件请求和默认值；
  `--dep '依赖=feature:[-名字]'` 在默认 / state 上只关掉这一个，`--dep '依赖=feature:[-*,a]'`
  只留下 `a`（清掉其他默认值）。
- 显式表达式写进 state 的 `features`；`-*` 表示先清空，构建前求值，下游只看到真正的
  feature 名。同一方括号里既开又关直接报错。

按需开启默认关闭的依赖产物示例：

```bash
# 在 libcurl 默认集合上额外构建并安装 curl / wcurl / curl-config
phprt install php@8.5 --dep 'libcurl=feature:[bin]'

# 在支持 apps 的 OpenSSL 线上额外构建并安装 openssl 命令行程序
phprt install php@8.5 --dep 'openssl=feature:[apps]'
```

四条判据，从强到弱：

1. **不增加新依赖、不改变行为，只是多一个可用能力 → 默认开。**
   例：openssl 的 `argon2`，OpenSSL 已经在编，只是多一个 KDF。
2. **依赖已经在默认集里 → 默认开，并且必须和依赖一起写。**
   例：`[component_options.curl."8.5"] deps = { libcurl = ["ssl"] }`，libcurl 本来就要编，
   ssl 不额外增加组件。
3. **改变默认行为或安全边界 → 默认关。**
   例：`--with-openssl-legacy-provider`。
4. **上游默认关闭、只在特定场景用 → 默认关。**
   例：swoole 的 `debug-log`、`swoole-coverage`、`asan`。

补充规则：

- 默认开启后用户要能“只关这一个”（`feature:[-名字]`），也能全关（`feature:[-*]`）。
- 条件 feature 用 `requires` 声明；Bundle 默认里写了一条在当前产品系列 / 平台不满足的
  条件，告警并丢弃该 feature；显式 CLI / State 选择报错。
- 一件事只有一种判据：不要因为“可能有人要”就默认开。

## 5. 常见错误

- 把常用开关一律写成 `ignored`，让 audit 通过 → 这是把驱动当过关，不算做完。
- 只加 `ignored` 不写理由 → 加载时报错。
- `ignored` 里写上游没有的选项 → `audit` 报未处理。
- 把调试开关默认打开 → 默认集里出现 `debug` / `asan` / `coverage` 类开关。
- 把需要新依赖的开关默认打开，但依赖没进默认集 → 安装后功能悄悄不可用。
- 在 `target(ctx)` 里用 `if` 判断版本、悄悄不暴露开关 → 应改用 `requires`。
- 默认值写进 recipe → bundle 才是默认值的唯一来源。

## 6. 带依赖的 feature

开关需要额外库或另一个 PHP 组件时，写 `needs`，不要在 `needs` 里无条件加依赖：

```python
features = {
    "cares": feature(
        needs = ["c-ares"],
        configure = ["--enable-cares"],
    ),
    "session": feature(
        needs = [component("session")],
        configure = ["--enable-redis-session"],
    ),
}
```

- 只有选中这个 feature 时，依赖才进构建顺序和链接闭包；dep 槽写裸名字，PHP 组件
  依赖必须写 `component("名字")`，两者不共用命名空间。`mysqlnd` 不登记为独立组件，
  不能写 `component("mysqlnd")`。
- 组件被选中后，基础组件依赖自动进入方案并排在父组件前；feature 的组件依赖只在
  该 feature 选中时进入。可选 / 条件集成（`ev → sockets`、`exif → mbstring`、
  `soap → session`、`xmlreader` 探测 `dom`、`swoole → openssl` 等）不要写成硬依赖；
  需要时做成可选 feature 或由用户显式选择组件。
- 依赖本身要按第 1～4 条判断默认是否开启；上面这个 cares 默认关，redis / memcached
  的 `session` 由 bundle 的 `component_options` 默认开启以保持原有构建结果，用户可用
  `feature:[-session]` 关闭并去掉依赖。
- 依赖库用 pkg-config 找自己的位置时，`PKG_CONFIG_PATH` 已经包含它的前缀。
- 组件间 feature / 参数转发：recipe 在父组件里声明
  `component_configure = {"目标组件": ["--enable-xxx"]}`，CLI 写
  `组件=component:目标组件[feature,-other]`，bundle 在
  `[component_options.<父组件>."<作用域>"]` 写
  `component_deps = { 目标组件 = ["feature"] }`；转发表达式是 delta，目标组件自己的
  CLI / State feature 表达式优先。`component:目标组件` 还负责触发
  `component_configure` 的固定 configure 参数。

## 7. 验收

```bash
cargo fmt --all
cargo test --workspace
phprt audit php@8.5        # 必须退出码 0
phprt plan php@8.5             # 检查 features / dep 行和 configure 参数

# 带依赖的 feature：选和不选各看一次构建顺序
phprt plan php@8.5                          # 不应出现 dep:c-ares
phprt plan php@8.5 --component 'swoole=feature:[cares]'
                                            # 出现 dep:c-ares，swoole configure 带 --enable-cares

# PHP 组件依赖：关闭默认 libxml 后选中 xsl 自动带入 dom / libxml
phprt plan php@8.5 --disable-default-component libxml --component xsl
```

真构建至少要覆盖一次默认集：`phprt install php@8.5`，并确认默认开启的能力在
`php -m` / `php -i` 或对应的 `php -r` 检查里可见。
