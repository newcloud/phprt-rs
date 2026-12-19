2026-12-19 22:10 内置扩展 gmp / tidy / pgsql / pdo_pgsql / readline 全系列接入。

本轮变更：
- 新增依赖包：`packages/dep/gmp/`（GNU MP 6.3.0）、`packages/dep/tidy/`
  （tidy-html5 5.8.0）、`packages/dep/libpq/`（PostgreSQL 18.7，只构建 libpq +
  pg_config，安装 postgres_ext.h / pg_config.h / libpq/libpq-fs.h，合并
  libpgcommon/libpgport 到 libpq.a）；readline 复用已有 `libedit` + `ncurses`。
- PHP 7.4~8.6（8 个系列）各新增 `ext/{gmp,tidy,pgsql,pdo_pgsql,readline}.star`，
  各 `package.toml` 登记依赖线；bundle `[deps]` 增加 `gmp=6.3`、`tidy=5.8`、
  `libpq=18`、`editline=libedit@3.1`、`ncurses=6.5`（含 `php-zts-embed@8.6`）。
- 五个组件默认不加入 `[default_components]`，PHP 默认不编它们，不改变产品签名。
- 修复：GMP configure 在 GCC 15 C23 下设 `CFLAGS=-O2 -std=gnu17`；tidy CMake 4
  需要 `CMAKE_POLICY_VERSION_MINIMUM=3.5`；pdo_pgsql 8.4+ 用 prepare 刷新
  `pgsql_sql_parser.c` 时间戳，避免 phpize 下执行空 RE2C 命令。
- 文档同步：docs/manual/PHP.md、docs/design/PHP-8.6-EXTENSIONS.md、
  docs/plan/PHP-EXTENSIONS.md；单测更新 src/package.rs 组件计数（22→27）与
  tests/static_plan.rs 的 8 系列 × 5 组件 plan 覆盖。

验证结果：
- 所有 8 个系列 × 5 个组件的 `plan` 通过（7.4~8.6，含各自 dep 与 configure 开关）；
- shared 真实构建：`php@7.4`、`php@8.6` 全部 5 个组件编译/加载/基本函数检查通过；
  `php@8.5` 的 pdo_pgsql 编译并进入 PDO::getAvailableDrivers()；8.6 的 tidy 实际解析
  输出 HTML，pgsql / pdo_pgsql 模块加载、`pg_escape_string` 与驱动列表检查通过；
- 8.6 静态折叠（默认 20 个 + 新增 5 个，`-n -m` 可见全部 5 个）编译通过；
- 8.6 最小静态依赖（`--static`，只选 5 个组件）真实链接通过，`ldd bin/php` 不链
  dynamic gmp/tidy/pq/edit，5 个扩展均可用；
- `src/package.rs` 单测、`tests/static_plan.rs` 新测试与原有测试通过。
- `audit php@8.6` 对新组件选项全部有处置；整体 audit 仍因当前 state 未安装
  parallel / ssh2 源码而报预存的两项。

没测：8.0~8.4 只做 plan（shared/static 由 7.4、8.5、8.6 的同类路径覆盖）；
大版本间所有运行时边界用例；真实 PostgreSQL 服务连接。
