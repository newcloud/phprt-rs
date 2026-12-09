# 2026-12-09 RPATH/RUNPATH 传递性实测

验证 glibc 对 `DT_RPATH` / `DT_RUNPATH` 传递性的行为，作为
`docs/plan/DEPENDENCY-LAYOUT.md` 第 6 节的依据。脚本 `test.sh` 自包含。

## 结果

| 用例 | 设置 | 结果 |
| --- | --- | --- |
| 1 | 入口 `DT_RPATH` + 中间库无 rpath | 传递依赖解析，exit 0 |
| 2 | 入口 `DT_RUNPATH` | 传递依赖 not found，exit 127 |
| 3 | 入口 `DT_RPATH` + 中间库 `RUNPATH=/nonexistent` | 传递依赖 not found（父 RPATH 被截断） |
| 4 | 入口 `DT_RPATH` + 中间库 `RUNPATH` 指向正确目录 | 全解析，exit 0 |

## 结论

- `DT_RPATH` 传递，但会被中间库自带的 rpath/runpath 截断；
- `DT_RUNPATH` 只对直接依赖；
- 中间库自带 runpath 不是错误，指对了就合法（用例 4）。

## 没测

- 中间库带 `DT_RPATH`（非 `DT_RUNPATH`）时是否同样截断父 RPATH，未单独验证。

## 顺带发现

- 链接期解析传递依赖要 `-Wl,-rpath-link`，`-rpath` 只管运行期。
