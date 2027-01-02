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

### 参考工具调研结果（2027-01-01）

调研对象：

| 项目 | 类型 | 关键做法 | 对 phprt 的启发 |
| --- | --- | --- | --- |
| [vercel-labs/postgresbuild](https://github.com/vercel-labs/postgresbuild) | 独立 PostgreSQL 发行包配方 | 构建 relocatable、symbol-enabled 的 PostgreSQL；`install_only` 运行时包和 `dev` overlay 分开；dev overlay 提供头文件、PGXS、`pg_regress`、`regress.so`、`libpq.pc`、静态库；CI 用 `pg_regress` 跑 `parallel_schedule`；有 sanitizer 移除构建机路径 | phprt 的产品树目前是单一安装树，可以先保持单一树，但必须验证 `pg_config` / PGXS / 头文件 / `pg_regress` 是否完整；`pg_config` 和 `Makefile.global` 里若写入绝对路径，后续考虑参考它的路径清理或 Nix/Homebrew 的路径补丁 |
| [Nixpkgs postgresql generic.nix](https://github.com/NixOS/nixpkgs/blob/master/pkgs/servers/sql/postgresql/generic.nix) | Nix 打包 | configure 固定/可选：`--with-openssl`、`--with-libxml`、`--with-icu`、`--with-lz4`、`--with-zstd`、`--with-system-tzdata`、`--with-uuid=ossp`（Linux）/ `e2fs`（Darwin）、`--with-pam`、`--with-gssapi`、`--with-python`、`--with-llvm`；`world` / `install-world-bin`；为路径、symlink、`pkglibdir`、socket 目录打补丁 | 选项分类和默认组合可直接参考；`--with-system-tzdata` 对 phprt 的自包含产品不是默认项，优先使用源码包自带时区数据；路径补丁作为可搬迁性验证的备选 |
| [Homebrew postgresql@18](https://github.com/Homebrew/homebrew-core/blob/main/Formula/p/postgresql%4018.rb) | Homebrew 打包 | configure 默认开启较多能力：`--enable-nls`、`--enable-thread-safety`、`--with-gssapi`、`--with-icu`、`--with-ldap`、`--with-libxml`、`--with-libxslt`、`--with-lz4`、`--with-zstd`、`--with-openssl`、`--with-libcurl`、`--with-pam`、`--with-perl`、`--with-uuid=e2fs`；用 `make install-world` 并覆盖 `datadir` / `libdir` / `includedir`；安装后修 `pgxs/src/Makefile.shlib` | `--with-uuid=e2fs` 与 phprt 现有 `libuuid` 依赖匹配；`install-world` 可作为安装目标对照；安装后修 `Makefile.shlib` 说明 PGXS 路径需要实测 |
| [Spack postgresql](https://github.com/spack/spack-packages/blob/develop/repos/spack_repo/builtin/packages/postgresql/package.py) | Spack 打包 | Autotools 构建；把 OpenSSL、ICU、LZ4、Zstd、lineedit、UUID 等作为变体/依赖选择 | 变体划分可参考，但 phprt 的 `features` 和 `needs` 更贴近产品级构建；不照搬 Spack 的全局依赖模型 |
| Alpine / Debian / Fedora 打包 | 发行版打包 | 常见组合包括 `--with-icu`、`--with-lz4`、`--with-zstd`、`--with-openssl`、`--with-libxml`、`--with-libxslt`、`--with-libcurl`（18+）、`--with-liburing`（18+）、`--with-llvm`、`--with-pam`、`--with-perl`、`--with-python`、`--with-tcl`；`make world-bin` + `make install-world-bin`；Fedora 使用 `--disable-rpath`；Docker 补丁调整默认 socket 目录 | 确认 `world-bin` / `install-world-bin` 是比当前 `make` / `make install` 更完整的安装目标；`--disable-rpath` 与 phprt 的 runtime rpath 策略一致；socket 目录暂不硬编码，留给用户配置或文档说明 |
| [ancwrd1/build-pgsql](https://github.com/ancwrd1/build-pgsql) | 独立构建脚本 | 最小依赖组合为 OpenSSL + libedit；脚本自动下载并静态链接依赖；可执行文件使用 `$ORIGIN/../lib` rpath；支持交叉编译 | 最小依赖组合可作为 stage 1 参考；`$ORIGIN/../lib` 与 phprt 的 product-local rpath 思路一致，但 phprt 需要覆盖更多 ELF（包括 `lib/pgxs` 下测试二进制） |
| [bnnanet/pg-build-linux](https://github.com/bnnanet/pg-essentials/blob/main/pg-build-linux) | 可搬迁 Linux 构建脚本 | `--disable-rpath`；开启 LLVM、LZ4、OpenSSL、Zstd，默认 ICU/readline/zlib；手动收集 libicu 等共享库；构建 contrib 列表 | 可搬迁性和 contrib 列表可参考；phprt 用依赖树收集替代脚本手工复制库 |
| [LaetitiaAvrot/pgBuilder](https://github.com/LaetitiaAvrot/pgBuilder) | 开发/调试构建 | 使用 Meson，支持 OpenSSL、ICU、LZ4、zstd、libxml、libxslt、uuid(e2fs)、readline、zlib、NLS；包含回归/TAP 测试和临时集群 | 确认 PostgreSQL 18 可用 Meson，但发行打包仍以 autoconf 为主；Meson 作为后续可选方案，不进入当前阶段 |
| Fedora 43 `postgresql18-18.6-1.fc43.src`（用 `source/get_and_extract.sh postgresql` 下载） | Fedora RPM spec | 具体见下方「Fedora spec 要点」 | 作为完整发行版打包清单和测试目标的对照；不照搬 RPM 拆包、升级构建和系统服务集成 |

#### Fedora spec 要点

通过 `source/get_and_extract.sh postgresql` 下载并解压了 Fedora 43 的
`postgresql18-18.6-1.fc43.src`，spec 为 `postgresql18.spec`（源包同时携带
PostgreSQL 18.6 和 17.11，后者用于 `postgresql-upgrade` 子包的跨大版本升级）。
与本项目相关的事实：

- **默认开关**（spec 顶部 `%global`）：`ssl`、`icu`、`kerberos`、`ldap`、`nls`、`uuid`、
  `xml`、`pam`、`sdt`、`selinux`、`plperl`、`plpython3` 默认开；`llvmjit`、`pltcl`、
  `external_libpq` 默认关；`upgrade` 默认开。
- **主构建 configure**：
  `--disable-rpath`、`--with-openssl`、`--with-lz4`、`--with-zstd`、`--with-icu`、
  `--with-libxml`、`--with-libxslt`、`--with-uuid=ossp`（`--with-ossp-uuid`）、
  `--with-ldap`、`--with-pam`、`--with-gssapi`、`--with-perl`、`--with-python`、
  `--with-tcl` + `--with-tclconfig`、`--with-selinux`、`--with-systemd`、
  `--enable-nls`、`--enable-dtrace`、`--with-system-tzdata=/usr/share/zoneinfo`、
  `--datadir=%{_datadir}/pgsql`；按需追加 `--with-llvm`、`--with-tcl`。
- **CFLAGS 处理**：追加 `-DOPENSSL_NO_ENGINE -std=c18`，并剔除 `-ffast-math`；
  `PYTHON=/usr/bin/python3`。这些是 Fedora 对发行版工具链的适配，phprt 只在实测需要时参考。
- **构建与测试**：`make world`（含 doc），测试分别跑
  `make -k -C src/test/regress MAX_CONNECTIONS=5 check`、`make -k -C src/pl check`、
  `make -k -C contrib check`；说明 `src/test/regress`、`src/pl`、`contrib` 的
  `check` 目标可作为 phprt 后续烟测/回归测试参考。
- **安装**：`make install-world`，并单独 `make install` / `make -C contrib install`
  处理升级版本；创建 `share/pgsql/contrib`、`share/pgsql/extension` 等目录；
  测试文件放在 `%{_libdir}/pgsql/test/regress`，并用 `pg_regress` 软链接。
- **补丁**：`rpm-pgsql.patch` 固定安装目录名 `/pgsql`；`postgresql-var-run-socket.patch`
  把默认 socket 目录改为 `/var/run/postgresql` 并同时保留 `/tmp`；
  `postgresql-external-libpq.patch` / `postgresql-no-libecpg.patch` 拆分 libpq / ecpg；
  `postgresql-server-pg_config.patch` 把 `pg_config` 改名为 `pg_server_config`；
  `postgresql-logging.patch` 修改默认日志配置。这些是发行版拆包策略，phprt 不照搬。
- **与 phprt 的差异**：Fedora 把 server / client / devel / test / upgrade 拆成多个 RPM，
  并用 systemd、sysusers、tmpfiles、postgresql-setup 管理服务与数据目录；
  phprt 的产品树是单树、无 root、无系统服务，只保留单树运行和扩展开发所需材料。

从上游源码和参考工具得到的几个确定事实：

1. **当前 `make` / `make install` 不含 contrib**：PostgreSQL 18 的 `GNUmakefile.in` 中
   `all install` 只递归 `src config`；`world-bin` / `install-world-bin` 递归
   `src config contrib` 且不包含 `doc`；`world` / `install-world` 才包含 `doc`。
   因此后续应优先切到 `world-bin` + `install-world-bin`，避免引入文档构建依赖。
2. **`--disable-rpath` + phprt 的 `$ORIGIN` rpath 是可行方向**：Fedora / 独立构建脚本都使用
   `--disable-rpath`，当前 phprt 已实测能把 PostgreSQL 的 ELF 改写为安装树内相对 rpath；
   但必须覆盖 `bin/*`、`lib/*.so*`、`lib/pgxs/src/test/*/*` 等所有 ELF。
3. **PGXS / 扩展开发材料是重要功能点**：postgresbuild 专门提供 dev overlay（头文件、PGXS、
   `pg_regress`、`regress.so`、`libpq.pc`、静态库），说明“可编译扩展的 PostgreSQL”是同类
   工具明确提供的功能方向；phprt 安装树应保持这些材料完整，并在验收里用 `pg_config` /
   PGXS 构建一个最小扩展或至少验证 `pg_config --pgxs` 可解析。
4. **可搬迁性不只是 rpath**：postgresbuild 用 sanitizer 移除构建机路径，Nix/Homebrew 打路径补丁。
   phprt 的 `--prefix={tree}` 和产品树搬迁仍需实测 `pg_config --bindir/--libdir/--sharedir`
   是否含绝对路径；如存在绝对路径，再决定补丁还是文档标明限制。
5. **版本差异要在 recipe 里显式处理**：PG 18+ 才有 `--with-libcurl`、`--with-liburing`；
   `--with-libedit-preferred`、`--with-uuid=e2fs`、`--with-system-tzdata` 等在各打包工具中
   用法不一致，需按 18/19 的 `configure --help` 实测后再落到 `features` / `configure`。
6. **测试可复用**：postgresbuild 的 `pg_regress` + `parallel_schedule` 是安装后验证的参考；
   phprt 阶段 1 已有 `initdb` / `pg_ctl` / `psql` 烟测，后续可加 PGXS 最小扩展构建和
   contrib 功能烟测，不必一开始搬全套回归套件。

基于以上调研，计划做以下调整：

- 阶段 3 的安装目标从 `make` / `make install` 改为 `make world-bin` +
  `make install-world-bin`（若实测发现 contrib 的安装路径或 rpath 需要额外处理，再补 profile）。
- 默认能力候选仍按兼容优先、其次最新；参考工具普遍开启的 ICU / LZ4 / Zstd / libxml2 /
  libxslt / libedit / UUID 作为阶段 3 优先补齐项；LDAP / GSSAPI / PAM / systemd / LLVM /
  PL 语言继续作为后续 feature 或 ignored，不默认拉入。UUID 采用 `--with-uuid=e2fs`
  配合 phprt 现有 `libuuid`（Fedora 用 `ossp`，但 phprt 没有 ossp-uuid 依赖）。
- 把 `pg_config` / PGXS / 头文件完整性和可搬迁性列入阶段 3 验收，不再只看 `postgres --version`。
- 测试目标参考 Fedora spec：后续可跑 `make -C src/test/regress check`、
  `make -C src/pl check`、`make -C contrib check`；阶段 1 先保留 `initdb` / `pg_ctl` /
  `psql` 烟测，不直接搬全套回归。
- 暂不引入 postgresbuild 的 `install_only` + dev overlay 拆分；phprt 先保持单一产品树，
  若后续安装体积或分发需要再拆。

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
| libcurl | 可选 feature，默认关 | PG 18+ 的 `--with-libcurl`；libpq OAuth 2.0 Device Authorization 流程，使用 managed libcurl 8.24 |
| liburing | 可选 feature，默认关 | PG 18+ 的 `--with-liburing`；依赖内核能力，不默认启用 |
| libnuma | 可选 feature，默认关 | `--with-libnuma`；NUMA 共享内存 / `pg_numa_available()`，使用 managed libnuma（numactl） |
| selinux | 可选 feature，默认关 | `--with-selinux`；构建 contrib/sepgsql，需要宿主 libselinux-devel |
| systemd | 可选 feature，默认关 | `--with-systemd`；postmaster `sd_notify` 支持，需要宿主 systemd-devel / libsystemd |
| plperl | 可选 feature，默认关 | `--with-perl`；PL/Perl / PL/PerlU，需要宿主 Perl（shared libperl、Perl 开发头文件、ExtUtils::Embed） |

### 默认开启 / 默认关闭

- 默认开启的构建能力：OpenSSL、zlib、ICU、LZ4、Zstd、libxml2、libxslt、libedit、
  UUID（e2fs）、contrib 常用模块。
- 默认关闭，但作为可选 feature：LLVM JIT（`--with-llvm`，使用宿主 LLVM，默认关）、
  liburing（PG 18+ 的 `--with-liburing`，使用 managed liburing，默认关）、
  libcurl（PG 18+ 的 `--with-libcurl`，libpq OAuth 客户端流程，使用 managed
  libcurl，默认关）、libnuma（`--with-libnuma`，使用 managed libnuma，默认关）、
  selinux（`--with-selinux`，contrib/sepgsql，使用宿主 libselinux，默认关）、
  systemd（`--with-systemd`，使用宿主 libsystemd，默认关）、
  plperl（`--with-perl`，PL/Perl / PL/PerlU，使用宿主 Perl，默认关）；
  LDAP、GSSAPI/Kerberos、PAM、Bonjour、PL/Python、PL/Tcl
  继续作为后续 feature 或 ignored。
- 按 `docs/design/FEATURES.md` 盘点 `configure --help` 的每个选项，分别落到
  `configure` / `features` / `ignored`；不允许留下未处置选项。
- 需要新依赖的常用开关走 `feature.needs`，例如 `liburing`、`libcurl`；
  依赖来源写在消费边 `need(...)`，默认来源写 Bundle `[dep_sources]`。

### 暂不默认引入的选项

以下能力在宿主或镜像中依赖较重，且不是基础数据库使用所必需，先不做默认开启：

- `--with-ldap` / `--with-gssapi` / `--with-pam` / `--with-systemd` / `--with-selinux`：
  认证或系统集成能力，按需再做 feature 或后续补线。
- `--with-python` / `--with-tcl`：PL 语言扩展，PL/Perl 已作为可选 feature，其余后续按需做。
- `--with-bonjour` / `--with-bsd-auth`：平台相关或使用面窄。

### LLVM JIT（宿主 LLVM，可选 feature）

已确认采用 **宿主系统 LLVM** 方案，不新增 LLVM dep recipe：

- 产品 feature 名为 `llvm`，默认关闭；显式选中时追加 `--with-llvm` 和
  `--with-includes=<依赖头文件目录>`。
  - PostgreSQL 18/19 只把 pkg-config 探到的 ICU / libxml2 / LZ4 / Zstd 路径写进
    生成的 `CPPFLAGS`；其余依赖（OpenSSL、libuuid、libxslt、libedit 等）的头文件
    平时靠 phprt 的 ccwrap 注入。LLVM 的 `.bc` 规则直接调用 `CLANG`，不经过
    ccwrap，所以 `llvm` feature 用 `--with-includes` 显式给出 pgsql 直接依赖的
    头文件目录，`--toolchain gcc` 与 `--toolchain clang` 都能生成 bitcode。
- 需要宿主具备：
  - `llvm-config` >= 14（PostgreSQL 18/19 的 `config/llvm.m4` 最低要求 14）
  - `clang`（PostgreSQL 用 `clang` 生成 JIT 内联所需 bitcode）
  - LLVM 开发头文件/库和运行时共享库
- 用 `tools = [tool("llvm-config", min = "14")]` 检查 `llvm-config` 及版本，
  `requires = {"commands": ["clang"]}` 检查 `clang`。
- 兼容 `--toolchain clang`：此时 `clang` 走 phprt 的 ccwrap，主构建与 bitcode 生成器
  同为 Clang，适合让 `clang` 与 `llvm-config` 版本尽量一致；`--toolchain clang`
  本身只提供 clang/llvm-* 命令，不提供 `llvm-config` 和 LLVM 开发库，这些仍由 feature
  的宿主检查负责。不选 `--toolchain clang` 时（默认 gcc）也能构建，此时 bitcode 使用
  宿主 PATH 里的 `clang`。
- 运行时 `llvmjit.so` 会依赖宿主 `libLLVM.so.XX`，因此开启 `llvm` 的产品树
  **不再满足纯 product-local 自包含/可搬迁**；文档必须写清目标机需要匹配的 LLVM 运行时。
  默认关闭时不生成 `llvmjit.so`，不影响默认构建的自包含性。
- 暂不把 LLVM 库复制进产品树，也不自建 LLVM（体积和构建成本过高）。
- feature 验证：`{tree}/lib/llvmjit.so` 和 `{tree}/lib/llvmjit_types.bc` 存在；运行期
  `SHOW jit_provider` 为 `llvmjit`、`pg_jit_available()` 为 true，`SET jit = on` 后
  `EXPLAIN (ANALYZE, COSTS ON)` 出现 `JIT:` 段（PostgreSQL 的 EXPLAIN 只在 `COSTS`
  打开时打印 JIT 汇总，源码 `src/backend/commands/explain.c:641`）。
  - PostgreSQL 18 默认 `jit=on`、`jit_above_cost=100000`；PostgreSQL 19 上游默认改为
    `jit=off`、`jit_above_cost=0`（`postgres --describe-config` 实测），因此烟测需显式
    `SET jit = on` 并设置 `jit_above_cost = 0` 等阈值，不能假设两个版本默认值相同。

### liburing（io_uring 异步 I/O，可选 feature）

PG 18/19 才有 `--with-liburing`（configure 里通过 `PKG_CHECK_MODULES(LIBURING, liburing)`
检查 liburing，定义 `USE_LIBURING`；启用 `src/backend/storage/aio/method_io_uring.c`）：

- 产品 feature 名为 `liburing`，默认关闭；显式选中时追加 `--with-liburing`。
- 依赖使用现有 dep `liburing`（2.15，managed，`needs = ["liburing"]`）；pgsql 用 shared
  变体，phprt 的 `PKG_CONFIG_PATH` 让 configure 找到 `liburing.pc`，运行时把
  `liburing.so` 收集到产品树并写 rpath。
- `requires = {"platform": 'cfg(target_os = "linux")'}`：非 Linux 平台不可用。
- PG 18/19 默认 `io_method = worker`；只有 `--with-liburing` 构建且未启用
  `EXEC_BACKEND` 时，`io_method` 的枚举才有 `io_uring`（源码
  `src/include/storage/aio/aio.h` 的 `IOMETHOD_IO_URING_ENABLED` 和
  `src/backend/storage/aio/aio.c` 的 `io_method_options`）。
- 不默认开启：运行时还需要 Linux 5.1+ 内核及可用的 io_uring（容器 / seccomp 可能禁用）。
- feature 验证：`pg_config --configure` 含 `--with-liburing`；`postgres` / `liburing.so`
  的树内链接正常；以 `-c io_method=io_uring` 启动临时实例，`SHOW io_method` 为
  `io_uring`，执行带表扫描 / 写入的查询成功。若宿主内核或容器禁止 io_uring，启动会
  报错，这属于运行环境限制，需在文档中说明。

### libcurl（libpq OAuth 2.0 客户端流程，可选 feature）

PG 18/19 才有 `--with-libcurl`（configure 通过 `PKG_CHECK_MODULES(LIBCURL, libcurl >=
7.61.0)` 查找，定义 `USE_LIBCURL` / `HAVE_LIBCURL`；启用 libpq 的内置 OAuth Device
Authorization 流程，PG 18 安装 `lib/libpq-oauth-18.so`，PG 19 安装
`lib/libpq-oauth.so`，同时安装 `libpq-oauth.a`）：

- 产品 feature 名为 `libcurl`，默认关闭；显式选中时追加 `--with-libcurl`。
- 依赖使用现有 dep `libcurl` 8.24（managed，`needs = ["libcurl"]`）；平台默认
  `[dep_options.libcurl]` 已启用 `ssl` / `nghttp2` / `zlib` / `libidn2`，满足
  PG configure 对异步 DNS（`CURL_VERSION_ASYNCHDNS`）和 TLS 的要求；运行时
  `libpq-oauth-<主版本>.so` 链接树内 `libcurl.so.4`，传递依赖随产品树收集并写 rpath。
- libpq 共享库不直接链接 libcurl；启用后安装独立模块 `lib/libpq-oauth-18.so`
  （PG 18）或 `lib/libpq-oauth.so`（PG 19）和静态库 `libpq-oauth.a`，libpq 在服务端
  要求 OAuth 时用 `dlopen()` 加载（源码 `src/interfaces/libpq/fe-auth-oauth.c`）。
- PG configure 在未启用 `--with-python` 时提示 “OAuth support tests require
  --with-python to run”；pgsql 当前不启用 Python，端到端 OAuth 授权服务器测试不在
  默认烟测范围内。
- feature 验证：`pg_config --configure` 含 `--with-libcurl`；`pg_config.h` 定义
  `USE_LIBCURL 1`、`HAVE_LIBCURL 1`；`lib/libpq-oauth-18.so`（PG 18）或
  `lib/libpq-oauth.so`（PG 19）和 `libpq-oauth.a` 存在，`ldd` 显示 `libcurl.so.4`
  解析到产品树且无 `not found`；`psql` 基本连接/查询正常。

### libnuma / SELinux / systemd（系统集成，可选 feature）

三项都默认关闭，分别对应 PG configure 的 `--with-libnuma`、`--with-selinux`、
`--with-systemd`：

- **libnuma**（`--with-libnuma`）
  - 新增 managed dep `libnuma`（numactl 2.0.19，提供 `numa.h` / `numaif.h` /
    `libnuma.so` / `numa.pc`），产品 feature `libnuma` 通过 `needs = ["libnuma"]`
    引入，追加 `--with-libnuma`。
  - configure 通过 `AC_CHECK_LIB(numa, numa_available)` 和
    `PKG_CHECK_MODULES(LIBNUMA, numa)` 检查，定义 `USE_LIBNUMA` / `HAVE_LIBNUMA`；
    运行时 `postgres` 链接产品树内 `libnuma.so.1`。
  - 验证：`pg_config.h` 定义 `USE_LIBNUMA 1`；`ldd postgres` 的 `libnuma` 解析到
    产品树；`SELECT pg_numa_available();` 可执行（返回 true/false 取决于宿主 NUMA
    环境和容器策略）。
- **SELinux**（`--with-selinux`）
  - 使用宿主 libselinux-devel（feature 通过 `pkg-config` 的 `libselinux` 检查），
    configure 检查 `libselinux >= 2.1.10`（`security_compute_create_name`），并把
    `contrib/sepgsql` 加入构建 / 安装。
  - 验证：`pg_config --configure` 含 `--with-selinux`；`lib/sepgsql.so` 和
    `share/contrib/sepgsql.sql` 存在；`sepgsql.so` 的 `libselinux.so.1` 可解析。
    实际启用 sepgsql 还要求宿主 SELinux 启用、配置 `shared_preload_libraries =
    '$libdir/sepgsql'` 并加载 `sepgsql.sql`；默认烟测不加载 SELinux 策略，只验证
    构建和安装产物。
- **systemd**（`--with-systemd`）
  - 使用宿主 systemd-devel（feature 通过 `pkg-config` 的 `libsystemd` 检查），
    configure 检查 `<systemd/sd-daemon.h>`，定义 `USE_SYSTEMD`，backend 链接
    `-lsystemd`。
  - postmaster 通过 `sd_notify()` 上报 `READY=1` / `STOPPING=1`；验证
    `pg_config.h` 定义 `USE_SYSTEMD 1`、`postgres` 链接 libsystemd，并在设置
    `NOTIFY_SOCKET` 时能启动并收到 `READY=1`（无 systemd 环境时也可用临时
    Unix datagram socket 接收）；另用 `systemd-run --user` 以 `Type=notify`
    启动临时 user service，确认 unit 进入 active、`MainPID` 是 postgres、psql
    可连接，并可通过 `systemctl --user stop` 停止。
- 三项默认关闭时不追加对应 configure 参数、不生成对应产物；开启 systemd/selinux
  依赖宿主开发包，开启 libnuma 依赖 managed libnuma。

### PL/Perl（可选 feature）

PG 18/19 的 `--with-perl` 构建 PL/Perl / PL/PerlU（源码在 `src/pl/plperl`）：

- 产品 feature 名为 `plperl`，默认关闭；显式选中时追加 `--with-perl`。
- 使用宿主 Perl（产品 profile 已要求 `perl >= 5.20`）；configure 实际要求：
  - Perl 配置 `useshrplib = yes`（存在共享 `libperl.so`）
  - `CORE/perl.h` 等 Perl 开发头文件
  - `ExtUtils::Embed`（提供编译 / 链接参数）
- 不新增 dep；运行时 `lib/plperl.so` 链接宿主 `libperl.so`，开启后不满足纯
  product-local 自包含；默认关闭时不影响普通 pgsql 产品。
- feature 验证：`pg_config --configure` 含 `--with-perl`；`lib/plperl.so` 存在，
  `share/extension/plperl*` / `plperlu*` 存在；`ldd lib/plperl.so` 解析宿主
  `libperl`；启动临时实例后 `CREATE EXTENSION plperl;`，创建并调用 `LANGUAGE plperl`
  函数成功。

## 4. 分阶段实施

### 阶段 1：初步编译（最小闭环）

> 2027-01-01 进展：已完成 `pgsql@18` 最小构建与烟测。当前只启用 OpenSSL 3.5 +
> zlib，关闭 ICU / LZ4 / Zstd / libxml2 / libxslt / readline / contrib；
> `initdb`、`pg_ctl`、`psql` 建表读写通过，`ldd` 确认使用安装树内 `libpq` / OpenSSL / zlib。
> 记录见 `tests/ci/history/20270101-1805-pgsql-product/`。后续阶段继续补全能力。
>
> 2027-01-01 后续进展：已补齐基础能力，启用 ICU 73.2、LZ4、Zstd、libxml2、libxslt、
> libedit（libedit-preferred）、libuuid（e2fs），构建目标切到 `world-bin` /
> `install-world-bin`，contrib 常用扩展与 ICU collation 烟测通过；记录见
> `tests/ci/history/20270101-2050-pgsql-basic/`。`pgsql@19` 也已完成构建与烟测，
> 记录见 `tests/ci/history/20270101-2100-pgsql19/`。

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

> 2027-01-01 进展：已完成初步调研，结果见本节下方「参考工具调研结果」和
> `docs/plan/PGSQL-PRODUCT.md` 后续章节。后续开发以这些结论为依据，不在本地重复试错。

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

### 4.1 PostGIS 依赖拆分接入（后续扩展方向）

> 2027-01-01 进展：已新增 `geos` 3.14、`proj` 9.6、`json-c` 0.18、`protobuf-c` 1.5
> 四个独立 dep 和 source.toml，并用临时产品完成各自构建与最小 smoke 验证，未依赖
> PostGIS 集成；`gdal`、`sfcgal` 仍按计划后置。
>
> 2027-01-01 后续进展：已新增 `pgsql` 的 `postgis` 3.6 外部组件（standalone），
> 在 `pgsql@18` 上构建通过；关闭 raster / SFCGAL / GUI，启用 core + topology +
> tiger geocoder + address_standardizer，`CREATE EXTENSION postgis` 与
> `postgis_topology`、几何距离、坐标转换和 `postgis_full_version()` 烟测通过；
> 记录见 `tests/ci/history/20270101-2120-pgsql-postgis/`。`pgsql@19` 的 postgis
> 尚未实际构建。
>
> 2027-01-01 功能支持度测试：core 几何/GEOS、PROJ 转换、GeoJSON、GML/KML、MVT/Geobuf、
> GiST、address_standardizer、topology 均通过；tiger geocoder 只验证规范化函数；
> raster/SFCGAL 按预期不可用。记录见 `tests/ci/history/20270101-2130-postgis-features/`。
> 发现 `postgis_full_version()` 的 PROJ `DATABASE_PATH` 仍指向 opt 前缀，删/搬 opt 后
> 坐标转换是否可用尚未验证；记录见 `tests/ci/history/20270101-2130-postgis-features/`。
> 2027-01-01 后续已验证：移走 opt 下 PROJ 前缀后 `ST_Transform` 仍正常（内嵌 proj.db 生效），
> 记录见 `tests/ci/history/20270101-2140-proj-reloc/`。
>
> 2027-01-01 后续：`pgsql@19` 的 `postgis` 组件已实际构建，功能烟测与 `pgsql@18` 一致通过，
> 记录见 `tests/ci/history/20270101-2150-pgsql19-postgis/`。
>
> 2027-01-01 回归子集：PostGIS core 13 项、topology 8 项、address_standardizer 5 项
> 在 18/19 上全部通过；记录见 `tests/ci/history/20270101-2230-postgis-regress/`。
>
> 2027-01-01 pgvector：已新增 `pgvector` 1.0 外部组件（`pgxs` 模式），`pgsql@18` /
> `pgsql@19` 构建通过，上游 `make installcheck` 14/14 通过；记录见
> `tests/ci/history/20270101-2300-pgvector/`。
>
> 2027-01-01 PHP 关联测试：`packages/product/pgsql/share/` 增加 PHP 烟测，pgsql /
> pdo_pgsql 两种扩展连接 PostGIS 与 pgvector 通过；记录见
> `tests/ci/history/20270101-2340-pgsql-php/`。

PostGIS 本体太大，不作为一个整体直接接入和测试。先把它的依赖拆成独立的 dep，
每个库单独接入、单独验证；PostGIS 本体以后按需要再做，不在当前阶段做集成测试。

拆分顺序与范围：

| 顺序 | 库 | 角色 | 接入方式与验证 |
| --- | --- | --- | --- |
| 1 | `geos` | PostGIS 必需（几何运算） | 独立 dep，CMake 构建；验证 `geos-config` / 版本和最小几何操作，不依赖 PostGIS |
| 2 | `proj` | PostGIS 必需（坐标变换） | 独立 dep，CMake 构建；复用现有 `sqlite`，可选 `libtiff` / `libcurl` 后续再做 feature；验证 `projinfo` / `cs2cs` 坐标转换 |
| 3 | `json-c` | 可选（GeoJSON） | 独立小 dep；验证头文件、pkg-config 和最小 JSON 解析 |
| 4 | `protobuf-c` | 可选（MVT 输出） | 独立 dep，依赖现有 `protobuf`；先验证与 phprt protobuf 版本线兼容，再决定是否接入 |
| 5 | `gdal` | 可选（raster） | 体积大、外部依赖多，后置；如接入，优先裁剪驱动，只复用已有依赖（`libtiff`、`libjpeg-turbo`、`libpng`、`expat`、`libcurl`、`openssl`、`zstd`、`lz4`、`webp` 等） |
| 6 | `sfcgal` | 可选（3D / postgis_sfcgal） | 需要 CGAL / Boost / GMP / MPFR，后置或记为 ignored，不默认接入 |

可复用的现有依赖：`sqlite`、`libxml2`、`zlib`、`libtiff`、`libjpeg-turbo`、`libpng`、
`expat`、`libcurl`、`openssl`、`zstd`、`lz4`、`webp`、`protobuf`。

约束：

- 每个库独立成 `packages/dep/<名字>/` 的 recipe 和 source.toml，按兼容优先、其次最新
  选依赖线；不为了 PostGIS 一次性把全部依赖拉进默认构建。
- 不在本阶段创建 PostGIS 产品 / 组件 recipe，不用 PostGIS 集成测试来验收这些库。
- 每个库的验证只要求自身可构建、版本 / pkg-config 可读、最小 API 或命令行 smoke 通过；
  后续真正接 PostGIS 时再补 `pg_config` / PGXS 集成验证。
- 现有依赖已有版本线的，不重复造包；只有缺失的 `geos`、`proj`、`json-c`、`protobuf-c`
  等才新增 dep。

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
