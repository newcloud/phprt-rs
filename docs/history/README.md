# 开发历史

`docs/history/` 只放开发历史，**不进发行包**。发行包只带 `manual/`、`design/`、
`agents/` 和全局入口 `docs/README.md`；`plan/`、`history/` 都不分发。
全局索引见 [../README.md](../README.md)。

## 1. 目录含义

| 目录 | 放什么 | 文首状态 |
| --- | --- | --- |
| [`completed/`](completed/) | 整篇已经落地的方案 | 「状态：已完成（日期，commit）。仅作历史；现行行为见 X。」 |
| [`notes/`](notes/) | 一次性验证记录、设计走查 | 「一次性记录，不作实施依据；现行行为见 X。」 |

`history/` 不是现行文档。与 `manual/`、`design/`、`agents/` 冲突时，以现行文档为准。
已完成方案只解释当时怎么设计和验证，不再作为实施依据。

## 2. 不要放什么

- **未实现的方案**放 [`../plan/`](../plan/)，文首写「状态：方案，未实现。」；
  不要提前放进 `history/completed/`。
- **已放弃的方案**直接删除，不在 `history/` 保留「已废弃」「以前支持」之类的说明。
- 现行行为不要只写在历史里；落地时必须同步写进 `manual/`、`design/` 或 `agents/`。

## 3. 归档规则

方案整篇落地后：

1. 把现行行为写进 `manual/`、`design/` 或 `agents/`，并更新 `docs/README.md` 索引；
2. 从 `plan/` 移到 `completed/`，把文首改成已完成状态，写清日期、commit 和现行文档入口；
3. 不再修改历史正文去描述新行为；后续变更写进现行文档。

只落地一部分时，已落地行为并入现行文档，`plan/` 只保留未完成部分，不把过时做法留在
方案正文里当现状。整篇都不再执行的旧写法才放进 `notes/`，并明确标注「旧做法，不再执行」。

文首状态的完整规则和迁移步骤见
[completed/DOCS-RESTRUCTURE.md](completed/DOCS-RESTRUCTURE.md) 第 6 节。
