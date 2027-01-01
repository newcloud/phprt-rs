# PostgreSQL 产品（pgsql）接入方案

状态：方案，未实现。

本文计划给 phprtv3 增加 PostgreSQL 服务端产品（暂定名 `pgsql`），支持 18 / 19 两个版本线。
落地后需要同步：`docs/manual/PGSQL.md`（新增）、`docs/manual/README.md`、
`docs/manual/USER.md`（产品清单与示例）、`docs/plan/STACK.md`（如涉及场景）、
`packages/product/pgsql/`、`bundles/product/pgsql/`。

## 1. 目标与现状

### 目标

- 新增 `pgsql@18` / `pgsql@19` 产品，能通过 phprt 从源码构建并安装 PostgreSQL 服务端和客户端。
- 产物可独立运行：`postgres`、`initdb`、`pg_ctl`、`psql`、`pg_dump`、`pg_restore` 等，
  常用 contrib 模块可用。
- 不依赖宿主安装 PostgreSQL 开发包；运行时库按 phprt 的 product-local 布局收进安装树。
- 支持 `plan`、`install`、`show`、`update`、`--lock`、离线构建等现有 phprt 能力。

### 现状（已确认）

- 已有 `packages/dep/libpq/`，只构建 PostgreSQL 客户端库 `libpq` 和 `pg_config`，
  版本线 18.7 / 19.0。
- PHP 7.4～8.6 已有内置组件 `pgsql` / `pdo_pgsql`，依赖 `libpq`；
  它们不在默认 PHP Bundle 中，只在 `php-full-ext` 中出现。
- 还没有 PostgreSQL 服务端产品；现有数据库产品只有 `greatsql@8.4`。
- 因此本方案补的是**服务端产品**，不是 PHP 扩展，也不默认改动 PHP 的默认组件集合。

## 2. 产品形态

- 产品名：暂定 `pgsql`，与 `docs/plan/STACK.md` 的 `greatsql / pgsql` 和 PHP 扩展名对齐；
  正式落地前确认是否改用 `postgresql`。
- 版本线：`18`、`19`，复用现有 `libpq` catalog 中的源码包版本（18.7 / 19.0）。
- 构建方式：autoconf（`./configure` + `make`），不使用 Meson。
  上游 18 已有 Meson，但发行打包和可参考的独立构建项目仍以 autoconf 为主，先沿用 autoconf。
- 安装目标：`world-bin` / `install-world-bin` 或 `make` + `make -C contrib install`，
  不构建文档，避免引入 DocBook 等文档依赖。

### 计划新增文件

```text
packages/product/pgsql/
├── package.toml       # kind = "product"，series = ["18", "19"]
├── source.toml        # 18.7 / 19.0 源码地址、sha256、upstream 查询规则
├── pgsql.star         # product(...) recipe，autoconf 构建与 feature
└── _profile.star      # 工具、runtime、rpath、verify、entry

bundles/product/pgsql/
├── pgsql@18.toml
└── pgsql@19.toml

docs/manual/PGSQL.md
```

### 安装布局与 profile

- `--prefix={tree}`，安装树为 `.phprt/pgsql-<补丁>/`。
- 默认关闭上游 rpath（`--disable-rpath`），由 phprt 按 profile 写 `$ORIGIN` 相对 rpath：
  - `bin/*`：`$ORIGIN/../lib:$ORIGIN/../lib/phprt`
  - `lib/*.so*`：`$ORIGIN:$ORIGIN/phprt`
  - `lib/postgresql/*.so`：`$ORIGIN/../..:$ORIGIN/../../lib/phprt`
  （具体 glob 以初步编译实测为准。）
- `runtime(lib_dir = "lib/phprt")`。
- 工具：`make`、`perl`、`pkg-config`、`ar`、`ranlib`、`sh`；是否还需要 `bison` / `flex`
  在初步编译中确认（发布 tar 包通常带生成文件）。
- `verify = ["{tree}/bin/postgres", "--version"]`，`entry = ""`。
- 不自动执行 `initdb`；数据目录初始化、启动、停止由用户在 `PGSQL.md` 中按示例操作。

## 3. 构建选项与依赖策略

### 依赖选择规则

1. **先兼容，后最新**：优先选择与 PostgreSQL 18/19 兼容、且与 phprt 现有产品生态一致的版本线。
2. 兼容线确定后，取该线最新补丁。
3. 不为了追最新版本而强行升级；如果最新线与当前产品不兼容，回退到兼容线，并在约束注释里
   写明依据（configure 检查、源码要求或实测错误）。
4. 只有兼容线内最新补丁仍不兼容时才考虑 `pin`，并严格遵守 `AGENTS.md`：
   - 说明最新补丁为什么不兼容、目标系列为什么不能换线、为什么旧补丁兼容、catalog 仍保留
     新补丁给哪些系列；
   - 只 pin 受影响的 Bundle / 系列，不做全局 pin；
   - 不把 `pin` 当作绕过构建失败的手段。

### 初始候选（待初步编译和兼容性验证）

| 依赖槽 | 初始候选 | 说明 |
| --- | --- | --- |
| openssl | 3.5（默认）；4.0 仅在实测兼容后考虑 | 与 greatsql / PHP 默认一致，避免直接上未验证的 4.0 |
| zlib | Platform 默认 `zlib-ng-compat@2.3` | 如果 PG 侧实测不兼容再回到 `zlib@1.3` |
| icu | 选已验证兼容线（候选 73.2 或更新的已验证线） | PostgreSQL 18/19 支持 ICU；以构建和运行实测为准 |
| lz4 | 1.10 | `--with-lz4` |
| zstd | 1.6 | `--with-zstd` |
| libxml2 | 2.15 | `--with-libxml` |
| libxslt | 与 libxml2 匹配的已验证线 | `--with-libxslt` |
| libedit | 3.1（槽 `editline`） | `--with-libedit-preferred`；是否需要依赖 `ncurses` 待确认 |
| libuuid | 1.0 | `--with-uuid=e2fs` |
| libcurl | PG 18+ 才需要时引入 | 对应 `--with-libcurl`，先作为可选能力评估 |
| liburing | 可选 feature，默认关 | PG 18+ 的 `--with-liburing`；依赖内核能力，不默认启用 |

### 默认开启 / 默认关闭

- 默认开启的构建能力：OpenSSL、zlib、ICU、LZ4、Zstd、libxml2、libxslt、libedit、
  UUID（e2fs）、contrib 常用模块。
- 默认关闭或做成 feature / ignored：LLVM JIT（`--with-llvm`）、LDAP、GSSAPI/Kerberos、
  PAM、systemd、SELinux、Bonjour、PL/Perl、PL/Python、PL/Tcl、liburing。
- 按 `docs/design/FEATURES.md` 盘点 `configure --help` 的每个选项，分别落到
  `configure` / `features` / `ignored`；不允许留下未处置选项。
- 需要新依赖的常用开关走 `feature.needs`，例如 `liburing`、`libcurl`；
  依赖来源写在消费边 `need(...)`，默认来源写 Bundle `[dep_sources]`。

### 暂不默认引入的选项

以下能力在宿主或镜像中依赖较重，且不是基础数据库使用所必需，先不做默认开启：

- `--with-llvm`：需要 LLVM 开发包和 clang，构建体积与时间明显增加。
- `--with-ldap` / `--with-gssapi` / `--with-pam` / `--with-systemd` / `--with-selinux`：
  认证或系统集成能力，按需再做 feature 或后续补线。
- `--with-perl` / `--with-python` / `--with-tcl`：PL 语言扩展，先保证核心服务端和 contrib。
- `--with-bonjour` / `--with-bsd-auth`：平台相关或使用面窄。

## 4. 分阶段实施

### 阶段 1：初步编译（最小闭环）

> 2027-01-01 进展：已完成 `pgsql@18` 最小构建与烟测。当前只启用 OpenSSL 3.5 +
> zlib，关闭 ICU / LZ4 / Zstd / libxml2 / libxslt / readline / contrib；
> `initdb`、`pg_ctl`、`psql` 建表读写通过，`ldd` 确认使用安装树内 `libpq` / OpenSSL / zlib。
> 记录见 `tests/ci/history/20270101-1805-pgsql-product/`。后续阶段继续补全能力。

目标是用现有源码包和 phprt 构建出一个能启动、能连接的最小 `pgsql@18`：

1. 先只启用必需依赖（openssl、zlib，必要时加 libedit / icu / lz4 / zstd / libxml2），
   跑通 `./configure`、`make`、安装、`ldd` 检查。
2. 在临时目录执行 `initdb`，用 `pg_ctl` 启动，再用 `psql` 执行建表、写入、查询、关闭。
3. 确认：
   - 安装树内二进制和共享库的 rpath 正确，不依赖宿主 PostgreSQL 库；
   - `lib/postgresql/*.so` 和 `share/extension` 安装完整；
   - 安装树搬迁后是否仍可用（PostgreSQL 有编译期路径，必要时记录为已知限制或后续补丁）。
4. 先不加过多 feature；把真实 configure 输出、链接库和失败点记录到
   `tests/ci/history/<时间戳>-pgsql-product/`。

### 阶段 2：参考同类工具分析

选择一个主要参考项目，做一份可落地的对照分析，避免在本地重复试错：

- 主参考：[vercel-labs/postgresbuild](https://github.com/vercel-labs/postgresbuild)
  - 关注：recipe 组织、源码/补丁/安装清单、relocatable 处理、测试节点、`world-bin` /
    `install-world-bin` 的用法。
- 对照参考：
  - [Nixpkgs postgresql generic.nix](https://github.com/NixOS/nixpkgs/blob/master/pkgs/servers/sql/postgresql/generic.nix)
  - [Homebrew postgresql@18](https://github.com/Homebrew/homebrew-core/blob/main/Formula/p/postgresql%4018.rb)
  - [Spack postgresql](https://github.com/spack/spack-packages/blob/develop/repos/spack_repo/builtin/packages/postgresql/package.py)
  - Alpine / Debian / Fedora 的 PostgreSQL 打包
  - [ancwrd1/build-pgsql](https://github.com/ancwrd1/build-pgsql)

分析要回答：

1. 上游 configure 选项和依赖组合里，哪些是发行版通用默认，哪些是可选能力；
2. `world-bin` / `install-world-bin`、contrib、文档构建分别怎么处理；
3. 可重定位安装需要哪些 rpath / 补丁，哪些可以交给 phprt 的 runtime 机制；
4. 哪些测试或安装后检查值得复用到 phprt 的 `verify` / CI 记录；
5. 哪些做法与 phprt 的 recipe / bundle / dep / feature 模型冲突，不能照搬。

### 阶段 3：正式产品化

1. 补全 `pgsql@18` / `pgsql@19` 的 recipe、profile、bundle。
2. 按 `FEATURES.md` 盘点 configure 选项并完成 feature / ignored 处置。
3. 增加 `docs/manual/PGSQL.md`，并在 `docs/README.md`、`docs/manual/README.md` 登记。
4. 验收：
   - `phprt plan pgsql@18` / `phprt plan pgsql@19`；
   - 最小构建 + 默认构建；`initdb` / `pg_ctl` / `psql` 烟测；
   - `ldd` 检查树内库解析；
   - `python3 scripts/check-bundles.py`、`python3 scripts/check-docs.py check`；
   - 相关 Rust 测试（不默认跑全量慢测试）。
5. 同步 `docs/plan/STACK.md` 中“需要先加的产品”相关描述（如果该方案仍在推进）。

### 阶段 4：pgsql 功能方向上的差异化能力

phprt 的通用能力（bundle、lock、离线、OCI、依赖隔离本身）不是 pgsql 产品的卖点。
这里只写：在“可隔离、可指定依赖”的基础能力之上，pgsql 产品能提供哪些同类 PostgreSQL
构建工具通常没有的**功能方向**能力。

1. **按项目定制 PostgreSQL 构建能力，并锁定结果**
   - 同一套 recipe 可按项目开关 ICU、LZ4/Zstd、libxml2/libxslt、libedit/readline、
     SSL、LDAP/GSSAPI/PAM/systemd、PL/Perl/Python/Tcl、LLVM JIT、liburing、contrib 等能力。
   - `plan` 直接给出最终 configure 参数和依赖线，`scheme --lock` / `--lock` 固定依赖版本；
     相比写死 configure 参数的脚本或发行版固定包，可以按部署需要裁剪并复现。
   - 例：开发环境只开 ICU/LZ4/Zstd；生产环境按合规要求改用 system OpenSSL 并开 LDAP/PAM，
     不影响其他项目。

2. **按项目选择依赖来源和版本线，支持兼容性矩阵验证**
   - 通过 `--dep 'openssl=source:system'` / `managed` / `bundled`、`--dep openssl=3.5`
     等项目级选择，同一份 pgsql recipe 可以在不同依赖栈上构建；适合验证 PG 18/19 与不同
     OpenSSL / ICU / zlib 版本的兼容性，或满足 FIPS / 系统 TLS 策略。
   - 相比 build-pgsql 这类脚本硬编码静态依赖、Homebrew / Nix 由包管理器固定依赖，
     phprt 把依赖来源和版本线变成项目可选项，同时仍能锁定和复现。
   - 依赖线冲突在 `plan` 阶段报错，不靠构建时碰运气。

3. **多版本并行与独立依赖集合**
   - `pgsql@18`、`pgsql@19` 可各自拥有独立的依赖版本线、feature 集合和安装树，
     同一项目或同一台机器可并行安装、切换，适合升级验证、兼容性测试和新旧版本并存。
   - 每个版本的数据目录、端口和配置由项目自己管理，不强行统一到宿主全局 PostgreSQL。
   - 相比单版本构建脚本或发行版通常只装一套系统 PostgreSQL，更适合多项目、多版本场景。

4. **服务端 + 客户端 + 扩展开发材料一体安装**
   - 安装树同时提供 `postgres` / `initdb` / `pg_ctl` / `psql` / `pg_dump` 等、
     `libpq`、服务端头文件、`pg_config`、PGXS 和 contrib 扩展；后续接入第三方 PostgreSQL
     扩展（如 pgvector / PostGIS）时可直接以该树为 `PG_CONFIG` 构建，不依赖宿主
     PostgreSQL 开发包。
   - 相比只产出可执行文件的脚本，phprt 的安装树更适合作为“可编译 PostgreSQL 扩展的
     独立发行版”。

5. **可裁剪的 contrib 与服务端能力集合**
   - 通过 feature / 产品配置选择需要构建的 contrib 模块（如 `pg_stat_statements`、
     `pgcrypto`、`uuid-ossp` 等），而不是所有发行包都打包全部 contrib 或让用户手工删文件；
     默认集合在阶段 1 后按体积和常用度确定。
   - PostgreSQL 18/19 的选项差异（如 libcurl、liburing）由版本线 recipe 表达，
     用户选择 feature 时 `plan` 直接报错或裁剪，避免“编过但功能缺失”的黑盒。

6. **构建结果可审计、可复现、可回退**
   - 每个 pgsql 版本记录实际安装的版本、依赖线、feature 表达式和构建参数；补丁升级可
     `update`，回退可用 `--lock` 固定到旧补丁；`--downloads` / `--offline` 支持离线环境复现。
   - 这是功能层面的运维能力：同一套项目配置可在不同机器得到相同 PostgreSQL 构建，
     不依赖宿主包升级。

这些能力在实现后要用实际命令示例验证，写进 `docs/manual/PGSQL.md` 或设计文档，
不写未验证的承诺。

## 5. 风险与待确认

1. **产品名**：`pgsql` 与 PHP 扩展 `pgsql` 同名，是否需要改成 `postgresql`，落地前确认。
2. **可搬迁性**：PostgreSQL 二进制可能编译期写入 `share` / `lib` 路径；phprt 的
   `product-local` 搬迁承诺需要实测，必要时参考 Nix/Homebrew 的路径补丁或记录限制。
3. **libedit / readline**：phprt 现有依赖是 libedit，PostgreSQL 的
   `--with-libedit-preferred` 与头文件 / 库路径需实测；必要时退到 `--without-readline` 或加 feature。
4. **contrib 范围**：默认构建全部 contrib 还是只构建常用模块，需根据构建时间和体积在阶段 1
   后定。
5. **pin 使用**：只有在兼容线仍无法解决时使用；使用时按 `AGENTS.md` 写清理由，并在报告中
   单列 pin 解析结果。

## 6. 完成判据

- `pgsql@18` / `pgsql@19` 能通过 phprt 构建、安装、验证。
- 默认依赖组合在 Fedora 43 / Debian 13 构建环境可用（按实际支持的平台记录）。
- `initdb`、`pg_ctl`、`psql` 建表读写烟测通过。
- 文档、索引、bundle 检查和最小测试通过。
- 参考工具分析记录和 phprt 增量能力说明已落盘。
