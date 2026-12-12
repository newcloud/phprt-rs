2026-12-12 11:45 `--component` 一个参数里用 `;` 写多个组件

测试：仓库内 `plan php@8.5`，不构建。脚本见同目录 `test.sh`。

目标：M1/M2 要求「一个参数内用 `;` 切多 Spec，多个重复参数与单参数多 `;` 结果一致」，
但 `--component` 仍被 `preparse_with(..., false)` 拦成单组件。

改动：
- `recipe::preparse` 允许多组件；新增 `preparse_single`（`add` 用）保留「一次只加一个」。
- `Selection::parse` 去掉多组件的拦截，`parse_scheme` 直接复用它。
- `main.rs` 按命令选：`add` 走 `preparse_single`，其余走 `preparse`。
- 文档：USER.md 解析规则（`--component` / 位置列表 / `--dep` 都能用 `;`，`add` 单组件）、
  DESIGN.md 第 8 节不变量。

结果：
- `--component 'curl=mode:shared;gd=feature:[jpeg,webp]'` 与两条 `--component`
  的 `plan` 输出逐字相同。
- `--component 'swoole=version:6.2;gd=feature:[jpeg]'` 正常。
- `add php@8.5 'swoole=mode:shared;openssl=mode:shared'` 仍报「一次只能指定一个组件」。
- `cargo test --workspace` / `cargo clippy --workspace --all-targets -- -D warnings` /
  `cargo fmt --check` 全绿。

没测：
- 没有跑真实 `install` / `add` 构建；只验证了解析与 plan。
- 位置方案列表和 `--component` 混用的报错路径（两者本来就互斥）。

可能问题：
- `docs/plan/统一 Spec DSL 重构开发计划.md` 是未落地草稿，里面的 `--component '...;...'`
  示例现在才真的能跑；该文档按规则应删除或并入已归档方案。
