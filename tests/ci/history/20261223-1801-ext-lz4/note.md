2026-12-23 C2 第 1 项：接入 PECL lz4 0.8.2。

阶段 1 源码分析与依赖：
- 使用 release 资产 `lz4-0.8.2.tgz`（含 lz4 子模块源码），sha256 已核对；
  tag 归档缺少 `lz4/lib/*`，不采用。
- 原 `packages/dep/lz4` 改名为 `packages/dep/liblz4`（`name/id/recipe` 同步），
  避免与扩展名冲突；GreatSQL 槽、bundle、手册与测试引用同步为 `liblz4`。
- configure 选项见同目录 `analysis.md`：`--enable-lz4`、`--with-lz4-includedir`
  为 configure，`--enable-apcu`、`--enable-coverage` 记 ignored；无需 `prepare` 补丁。

阶段 2 落点与验证：
- 新增 `packages/components/php/lz4/{lz4.star,package.toml,source.toml}`；
  `modes = ["static", "shared"]`、`needs = ["liblz4"]`、shared ini `20-lz4.ini`。
- `bundles/product/php/php@7.4..8.6.toml`、`php-full-ext@7.4..8.6.toml` 顶层增加
  `lz4 = "0.8"`；各 bundle `[deps]` 增加 `liblz4 = "1.10"`；`php-full-ext@7.4..8.6`
  默认组件加入 `lz4`；`php-zts-embed@8.6.toml` 顶层线 / `[deps]` 同步。
- 最小安装矩阵 `tests/ci/history/20261223-1801-ext-lz4/test.sh`
  （`--disable-default-component all --component lz4`，shared 与 `--static`）：
  `ALL PASS`，覆盖 7.4～8.6 全部系列；PHP 烟测校验 `extension_loaded('lz4')`、
  `LZ4_VERSION_TEXT = 1.10.0`、`lz4_compress/lz4_uncompress` block、raw、frame 往返；
  shared `lz4.so` 经 `ldd` 解析到树内 `lib/phprt/liblz4.so.1`，static `myphp -n`
  加载通过且 `ldd bin/php` 无 `liblz4` / 树内动态库；state 只记录 `lz4`；重复安装
  命中“方案与本次一致”。
- 构建过程中 `8.6` 的第一次 shared / static 与 `7.4` shared 已分别干净验证，
  其余系列由矩阵脚本从干净安装根构建；`8.4` static 重复安装一度重建（重跑后稳定
  命中“方案与本次一致”）。
- `audit php@8.5` / `php@8.6`：`component:lz4` 的 `--enable-lz4` /
  `--with-lz4-includedir` 为 configure，`--enable-apcu` / `--enable-coverage` 为
  ignored，无未处理或过期项（全仓 audit 仍有既有 redis 等未处理项，与本批无关）。
- 回归：`cargo test --test static_plan --test php_74_package --test php_85_package
  --test php_86_package --test php_full_ext_bundles --test greatsql_package
  --test dep_source` 全部通过（static_plan 39 passed / 1 ignored）；`src/package.rs`
  与 `src/recipe.rs` 中 GreatSQL / FrankenPHP 闭包单测通过。
- 文档：`docs/manual/PHP.md` 扩展矩阵（32 个外部组件、full-ext 67 个扩展）、
  `docs/design/PHP-8.6-EXTENSIONS.md` §3.10、`docs/manual/GREATSQL.md`、
  `docs/design/PACKAGE-MIGRATION.md` 与剩余扩展方案 §1 / §3 / §4 / §5 已更新。

没测 / 已知边界：
- `php-full-ext@8.6` 只做 plan / 默认组件回归，未跑完整 `--static` 安装；
- 未单独跑 ZTS 变体的 lz4 构建（lz4 扩展无 ZTS 专属逻辑；`php-zts-embed@8.6`
  已同步顶层线和依赖并通过 plan 回归）；
- 未重新跑 GreatSQL 8.4 完整安装（只更新槽名与 plan / 相关测试；`dep:liblz4`
  计划通过）；
- `python3 scripts/check-docs.py check` 仍受并行工作区已有断链
  `docs/history/completed/PARENT-CONSTRAINTS.md -> ../../plan/STATIC-LTO.md`
  影响，与本次改动无关。
