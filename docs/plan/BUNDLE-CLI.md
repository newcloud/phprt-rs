# 非默认 Bundle CLI 选择

状态：方案，未实现。

本文只记录待做边界：当前 phprt 按 Bundle 文件里的 `default = true` 选择 Platform Bundle
和 Product Bundle，命令行还不能选择非默认 Bundle。`bundles/` 里的每个 Product Bundle
自带 `default` 字段，加载时只接受匹配当前 `(product, series)` 且 `default = true` 的
那一个；平台层同理只加载 `bundles/platform/` 下的默认 Bundle。

## 待实现

- 为 Platform Bundle 和 Product Bundle 增加命令行选择能力，用户可以显式指定非默认
  Bundle，而不是只走 `default = true` 的声明。
- 明确多个同名默认 Bundle、所选 Bundle 不匹配当前产品 / 系列 / 平台条件时的报错。
- 明确 CLI、配置、state 之间的优先级；选择是否写入 state，以及后续 `install` /
  `add` / `remove` / `update` 是否沿用。
- 明确与 `scheme` / `--lock` 的交互：导出的重建命令是否包含 Bundle 选择，旧方案在
  非默认 Bundle 改动后如何复现。
- 补 CLI 参数、错误信息、`plan` / `list` 展示和测试；字段与行为定案后再同步
  `docs/manual/USER.md`、`docs/design/CONTRACT.md`、`docs/design/PACKAGE-MIGRATION.md`
  和本页对应状态。
