# PECL lz4 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-lz4.yml` 与
`config/pkg/lib/liblz4.yml`，源码缓存位于 `/home/z/testphp/downloads/lz4/` 与
`/home/z/testphp/downloads/liblz4/`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `lz4` 0.8.2（`kjdev/php-ext-lz4`） |
| 上游地址 | `https://github.com/kjdev/php-ext-lz4/releases/download/0.8.2/lz4-0.8.2.tgz` |
| sha256 | `940e2e57e76f997d4f00ec1fb8034f14ff3a785458dfeb6d5e4e491194c3c780` |
| 归档内容 | `package.xml` + `lz4-0.8.2/`；含 lz4 子模块 `lz4/lib/*.c|h` 拷贝 |
| 依赖 | `packages/dep/liblz4` 1.10 / 1.10.0（原 `packages/dep/lz4`） |
| PHP 范围 | 上游 `package.xml` 最低 PHP 5.6；本项目按 7.4～8.6 声明并实测 |

- 注意：GitHub tag 归档（`archive/refs/tags/0.8.2.tar.gz`）不含 `lz4/lib`
  子模块文件，构建会缺 `lz4.h` / `lz4frame.h`；采用 release 资产
  `lz4-0.8.2.tgz`（内含子模块源码）。不依赖 `prepare` 填补子模块。
- 依赖改名：扩展名 `lz4` 与旧 dep 包 / 槽同名会触发 Package id、catalog 源码段和
  bundle 顶层/`[deps]` 冲突；按 `libzstd` / `libbrotli` / `libprotobuf` 先例把
  `packages/dep/lz4` 改名为 `packages/dep/liblz4`（`name/id = "liblz4"`，recipe
  `liblz4.star`），并同步 GreatSQL 的 `need("liblz4")`、`{dep:liblz4}`、
  `packages/product/greatsql/package.toml`、`bundles/product/greatsql/greatsql@8.4.toml`、
  `docs/manual/GREATSQL.md` 与相关测试。
- 上游 `config.m4` 选项：
  - `--enable-lz4`：启用扩展（`configure`）；
  - `--with-lz4-includedir=DIR`：指定头文件 / 库前缀；配方传
    `--with-lz4-includedir={dep:liblz4}`，走树内 `liblz4`，不编译源码包自带拷贝；
  - `--enable-apcu`：可选 APCu 序列化器集成，不要求 APCu 组件，记 `ignored`；
  - `--enable-coverage`：代码覆盖率调试开关，记 `ignored`。
- 上游源码本身按 PHP 5.6+ 处理 `ZEND_MODULE_API_NO` / `PHP_MAJOR_VERSION`，
  `ZEND_TSRMLS_CACHE_DEFINE()` 仅在 `ZTS && COMPILE_DL_LZ4` 时定义；7.4～8.6 均无需
  `prepare` 补丁，shared 与 static fold 都可直接编译。

## 落点

- 新增 `packages/components/php/lz4/{lz4.star,package.toml,source.toml}`：
  `modes = ["static", "shared"]`、`needs = ["liblz4"]`、
  `tools = [tool("autoconf", min = "2.68")]`，shared ini `20-lz4.ini`。
- 所有 `bundles/product/php/php@7.4.toml`～`php@8.6.toml` 顶层增加
  `lz4 = "0.8"`，`[deps]` 增加 `liblz4 = "1.10"`；
  `php-full-ext@7.4.toml`～`php-full-ext@8.6.toml` 同样增加顶层线与依赖，并在
  `[default_components]` 增加 `lz4 = {}`；`php-zts-embed@8.6.toml` 增加顶层线与依赖。
- `tests/static_plan.rs` 新增 `component_dependencies_plan_lz4`，覆盖 7.4～8.6 的
  shared / `--static` 计划、`dep:liblz4` 变体、`needs`、configure 参数、ini / fold。
- 更新 `tests/php_74_package.rs`（可用外部组件 23→24）、`tests/php_85_package.rs`、
  `tests/php_86_package.rs`、`tests/php_full_ext_bundles.rs`（各 full-ext 默认组件数
  +1）、`tests/greatsql_package.rs`、`tests/dep_source.rs` 与 `src/{package,recipe}.rs`
  中受 dep 改名影响的测试。

## 配置处置与限制

- `lz4`：`--enable-lz4`、`--with-lz4-includedir` 为 configure；`--enable-apcu`、
  `--enable-coverage` 为 ignored。
- 扩展 compat 为 7.4～8.6；依赖 `liblz4` 允许线 1.10。
- GreatSQL 的 lz4 槽改名为 `liblz4`：`--dep 'liblz4=source:managed'` /
  `'liblz4=source:system'`，默认仍 bundled。

## 日志路径

- 矩阵验证：`tests/ci/history/20261223-1801-ext-lz4/test.sh`，运行日志位于
  `/tmp/opencode/lz4-matrix-logs/`（每系列每模式 `*-plan.log` / `*-install.log` /
  `*-smoke.log` / `*-repeat.log`，以及 `audit-8.5.log` / `audit-8.6.log`）。
- 首轮手工干净安装：`/tmp/opencode/lz4-logs/install-74-shared.log`、
  `install-86-shared.log`、`install-86-static.log`。
- 构建根：`/home/z/testphp/build`；依赖安装根：`/tmp/opencode/lz4-opt`。
