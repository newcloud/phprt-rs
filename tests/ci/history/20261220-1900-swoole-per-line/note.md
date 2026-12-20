# 2026-12-20 Swoole 按版本线分 Recipe（单组件包）

本轮把 `packages/components/php/swoole/swoole.star` 中按 `self["line"]` 分支的构建
逻辑拆成 5 份独立 Star：`swoole-4.8.star` / `swoole-5.1.star` / `swoole-6.0.star` /
`swoole-6.2.star` / `swoole-6.3.star`。仍是单个组件包 `swoole`，相同的 `source.toml`、
组件名、state key、下载缓存、`27-swoole.ini`、`swoole.so` 和 Bundle 顶层写法；
`bundles/` 无任何改动。

## 改动

- `src/package.rs`：`Package.recipe` 变为可选（component 包可省略）；`[compat.<线>]`
  新增可选 `recipe`；component 省略顶层 `recipe` 时要求每条 compat 线都有 `recipe`；
  路径校验与顶层 recipe 相同；新增 `Package::recipe_for_line` / `recipe_path`。
- `src/recipe.rs`：组件目标加载按选中版本线取实际 Recipe，用于声明求值、诊断路径、
  默认 mode 与 validate；`load_package_targets` 的未选中外部组件也按兼容线取 Recipe；
  产品 / dep / tool 仍使用顶层 Recipe。
- `packages/components/php/swoole/`：`package.toml` 逐线写 `recipe = "swoole-<线>.star"`；
  `source.toml` 不变；删除旧的单文件 `swoole.star`。
- 框架通用能力保留：external fold `source_path` 覆盖复制目标（`src/build.rs`）；
  `plan::resolve` 拒绝同一方案里提供相同 `modules` 或相同 `ini` 名的组件
  （`src/plan.rs`）。
- 测试：`src/package.rs` 覆盖逐线 Recipe、顶层默认回落、缺线报错、非 component
  必填顶层 recipe 和路径越界；`tests/static_plan.rs` 覆盖 4.8 / 5.1 / 6.2 / 6.3 的
  Star 选择与不兼容线拒绝；`src/build.rs`、`src/plan.rs` 覆盖保留的框架能力。
- 文档：`docs/design/CONTRACT.md` §4.2 / §5、`docs/design/ADD-RECIPE.md`、
  `docs/agents/EXAMPLES.md`、`docs/manual/RECIPES.md`、`docs/manual/USER.md`、
  `docs/agents/VALIDATION.md`、`docs/design/PHP-8.6-EXTENSIONS.md` §3.8、
  `docs/plan/SWOOLE.md`；方案归档到
  `docs/history/completed/SWOOLE-PER-LINE-RECIPES.md`。

## 验证结果

- `cargo test --workspace`：全部通过（含 471 个 bin 单测及全部集成测试、
  `static_plan`、`php_*_package`）。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `python3 scripts/check-docs.py check`：`docs links ok`。
- `python3 scripts/check-bundles.py`：通过；`git diff -- bundles/` 为空。
- plan 矩阵（plan-only）：`7.4 8.0 8.1 8.2 8.3 8.4 8.5` 全部 `PASS`。
- `audit php@<系列>` 7.4～8.5 默认线全部 `audited=true`、`missing=[]`、`stale=[]`；
  用临时 bundle 将 8.5 默认线指向 6.3 时 6.3 也 `audited=true`、`missing=[]`、
  `stale=[]`。
- 8.5 shared 真实构建（`swoole` 默认 6.2，`tests/ci/php-ext-matrix.sh --series 8.5
  --matrix '8.5:swoole'`）：`ALL PASS: 8.5`，产出 `swoole.so` 与
  `etc/conf.d/27-swoole.ini`，`php -m` 和 Swoole 烟测通过。
- 8.5 static fold 真实构建（`STATIC=1` 同上命令）：`ALL PASS: 8.5`，静态折叠到
  `ext/swoole`，`php -m` 和 Swoole 烟测通过。

## phprtv3 项目内 add / remove swoole

- `php@7.4`：`add swoole --force` → shared，加载 `swoole` 4.8.13；`remove` 删掉
  `swoole.so` 与 `27-swoole.ini`，`show` 回到 available，state 无绑定。
- `php@8.0`：add → shared 5.1.8；remove 删掉同样两个产物并恢复 state。
- `php@8.2`：add → shared 6.0.2；remove 删掉同样两个产物并恢复 state。
- `php@8.5`：add → static 6.2.7，重建 PHP 后 `./myphp-8.5 -m` 有 `swoole`；
  remove 需要重建 static PHP，首次在链接阶段失败：
  `libmemcached.a(options.cc.o): undefined reference to __gxx_personality_v0`。
  原因是 static libmemcached 是 C++ 库，启用 swoole 时 PHP 因 C++ 扩展自动加
  `-lstdc++`，移除 swoole 后没有 C++ 扩展就缺 libstdc++。已在
  `packages/components/php/memcached/memcached.star` 加 `env = {"LIBS": "-lstdc++"}`
  （与 ldap 预先往 LIBS 末尾放依赖一致），重跑 remove 成功重建 PHP、删除产物并
  恢复 state，`./myphp-8.5 -m` 不再有 `swoole`，show 回到 available。
- `php@8.6`：`add swoole --force` 按预期失败：`error: 未知组件 component:swoole`。
