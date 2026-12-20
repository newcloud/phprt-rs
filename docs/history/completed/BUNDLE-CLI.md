# 非默认 Platform Bundle CLI 选择

状态：已完成（2026-12-20，本次提交）。仅作历史；现行行为见
[manual/USER.md](../../manual/USER.md)、[design/CONTRACT.md](../../design/CONTRACT.md)、
[design/PRODUCT.md](../../design/PRODUCT.md)。

Product Bundle 的非默认 Tag 已由
[Product Bundle 索引与独立安装实例](<Product Bundle 索引与独立安装实例.md>)
实现：Product Bundle 固定 Header 为 `product` / `series` / `package_name` / `tag`，
通过仓库维护的 Bundle 和安装目标 `target_name@series` 选择，不再按 `default = true`
自动选择。

本方案补齐 Platform Bundle 的非默认 CLI 选择（实现记录见对应提交；现行行为以
manual / design 为准）。

## 实现范围

- 为 Platform Bundle 增加命令行选择能力，用户可以显式指定非默认 Platform Bundle，而不是只走 `default = true` 的声明。
- 明确多个同名默认 Bundle、所选 Bundle 不匹配当前产品 / 系列 / 平台条件时的报错。
- 明确 CLI、配置、state 之间的优先级；选择是否写入 state，以及后续 `install` /
  `add` / `remove` / `update` 是否沿用。
- 明确与 `scheme` / `--lock` 的交互：导出的重建命令是否包含 Platform Bundle 选择，旧方案在
  非默认 Platform Bundle 改动后如何复现。
- 补 CLI 参数、错误信息、`plan` / `list` 展示和测试；字段与行为定案后再同步
  `docs/manual/USER.md`、`docs/design/CONTRACT.md`、`docs/design/PACKAGE-MIGRATION.md`
  和本页对应状态。
