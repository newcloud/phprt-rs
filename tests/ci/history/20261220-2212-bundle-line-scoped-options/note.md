2026-12-20 22:12 Bundle 统一选择范围 Options DSL 完整验收。

本轮变更：
- 新增 `src/options.rs`：作用域键、来源记录、Options 集合表达式跨层合并纯函数。
- `src/bundle.rs` / `scripts/check-bundles.py`：实现 `[product]`、`[components]`、
  `[component_options.<组件>."<作用域>"]`、`[dep_options.<槽>."<包@包线>"]` 新布局；
  拒绝旧 `[dep_features]` / `[dep_variants]` / `[component_presets]`、顶层裸 Header /
  组件线 / `features` 及 `[default_components]` 内联 Options；强制
  `[default_components]` 为文件最后一个表；增加全量离选校验与 `phprt audit` 接入。
- `src/state.rs`：State v12，旧组件条目迁移为 `migrated` 快照并保留显式空集合 `[]`；
  按作用域匹配 Options，换组件线 / Provider 后不继承并在同步后清理。
- `src/main.rs` / `src/plan.rs` / `src/recipe.rs` / `src/bind.rs` / `src/build.rs`：
  多阶段求解收敛与循环触发链诊断、Provider / pin 作用域匹配、默认 feature 策略与
  激活 Options 能力校验。
- 全部 in-tree Platform / Product Bundle 迁移到新布局；`tests/bundle_options.rs`
  新增 14 个端到端回归测试；同步更新 `docs/`、`AGENTS.md`，现行方案归档到
  `docs/history/completed/BUNDLE-LINE-SCOPED-OPTIONS.md`。
- 修复 `tests/recipe_smoke.rs` 读取新 `[product]` 表头。

验证结果：
- 执行 `tests/ci/history/20261220-2212-bundle-line-scoped-options/test.sh`，结果
  `EXIT:0`，日志 `/tmp/opencode/bundle-options-validation.log`。
- `cargo fmt --all -- --check` 通过。
- `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- `cargo test --workspace` 全部通过（含 468 个单元测试与各集成测试）。
- `cargo test --workspace -- --include-ignored` 全部通过（含 5 个 `#[ignore]` 慢测试：
  全系列 domain / opcache / recipe_smoke 及坏 recipe 完整加载）。
- `cargo build --workspace --release` 通过。
- `python3 scripts/check-docs.py check`、`python3 scripts/check-bundles.py`、
  `git diff --check` 全部通过。

测试脚本：同目录 `test.sh`。

没测：
- 未执行真实 PHP 扩展编译/安装的完整构建矩阵；本次验收覆盖解析、合并、求解、
  State 迁移、离选校验和仓库 Bundle 校验。
