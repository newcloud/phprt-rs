2026-12-25 `mysqli` / `pdo_mysql` 补 `zlib` 依赖验证：修复 mysqlnd 压缩协议
导致的 `bin/php` 声明闭包警告。

范围：
- PHP 7.4～8.6 全部系列的 `ext/mysqli.star`：`needs = ["zlib"]`；
  `ext/pdo_mysql.star`：`needs = ["zlib", component("pdo")]`，并更新
  `--with-zlib-dir` 的 `ignored` 理由。
- 各 `package.toml` 增加 `[components.mysqli.deps]` /
  `[components.pdo_mysql.deps]`，允许 `zlib = ["1.3"]`。
- `docs/manual/PHP.md`、`docs/design/FEATURES.md` 同步依赖声明。

验证结果：
- 7.4～8.6 共 16 个 `plan`（`--disable-default-component all --component
  mysqli|pdo_mysql`）全部带入 `dep:zlib`，见 `analysis.md`。
- 实际安装 3 个用例全部成功且无声明闭包警告：
  - `php@8.2` shared 合并 `xz` / `fastchart` / `mysqlnd_ed25519` /
    `mysqlnd_parsec`：`ldd bin/php` 的 `libz.so.1` 解析到树内
    `lib/phprt`；mysqlnd / xz / fastchart 烟测通过。
  - `php@8.6` shared 仅 `pdo_mysql`：树内 `libz.so.1` 解析正常。
  - `php@7.4` `--static` 仅 `pdo_mysql`：`bin/php` 不动态链接 `libz`，
    `--ri pdo_mysql` 可用（mysqlnd 7.4.33）。
- 脚本见 `test.sh`，详细记录见 `analysis.md`。

边界：
- 未重跑完整 C2 24 用例矩阵、`audit`、上游 PHPT、真实 MariaDB 认证、ZTS
  和 `php-full-ext@8.6` 完整静态安装。
