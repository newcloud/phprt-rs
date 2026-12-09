# 依赖重建时的源码工作区策略

状态：已完成（2026-12-10，工作区改动，未提交）。仅作历史；现行行为见
[docs/design/CONTRACT.md](../../design/CONTRACT.md) 的 dep 字段一节和
[docs/design/DEP-STORE.md](../../design/DEP-STORE.md) 的源码与构建目录一节。

## 1. 问题

依赖的源码目录跨产品、跨变体、跨 `build_id` 共享（`deps/src/<包名>/<stem>`），
解压阶段“目录非空就算解压完成”。构建流程只在 `.phprt-sig` 变化时执行 recipe 声明的
清理命令；`clean = []` 等于直接信任现树。

对“Makefile 不把编译参数当依赖”的项目（典型是 LuaJIT：把 `PREFIX` 编进
`LUA_ROOT`，但 `make install` 不重编对象文件），换 prefix / 链接器后会在新 opt
目录里装出指向旧目录的产物。autoconf 有固定的 `make distclean`、cmake 删独立构建
目录，所以只有 script flow 容易踩到。

结论：这是工具侧的问题——决定重建之后，源码工作区的起点应该由 phprt 保证，不能
把“现树是否干净”交给 recipe 作者记着。

## 2. 声明

`dep(...)` 增加 `rebuild`：

```python
rebuild = "incremental"   # 默认：复用现有源码目录和构建目录
rebuild = "fresh"         # 重建时删除旧源码目录，从下载缓存重新解压
```

- 只给 dep；写在 product / component / tool 上加载报错。
- 取值只接受 `incremental` / `fresh`，其他值报错。
- 不进 `build_id` / `build.json`：它控制工作区生命周期，不改变产物身份。
- 默认 `incremental`，只有明确存在旧源码或构建产物污染风险的项目才声明 `fresh`。

## 3. 行为

- `sources::collect` 把声明写进 `Source.rebuild_fresh`；
- 解压流程对每个 source 判断：命中 `fresh` 且解压目录存在，先 `remove_dir_all`，
  再走原有的“解压到临时目录 → 摊平”流程；
- 复用的依赖不进入解压流程（`reuse` 集合按 `DepPlan` 的 ready 结果计算），
  所以产品重装、依赖已就绪时不会删除共享源码目录；
- `.phprt-sig` 在源码目录里，一起删除，后续构建必然重跑，成功后写回；
- 压缩包保留在下载缓存，不重新下载。

### 3.1 独立构建目录

cmake flow 的 `build_dir` 在 recipe 加载时强制位于 `{build}/` 下（`{build}` 就是
源码目录），所以 `cmake-build*`、CMakeCache、对象文件和生成文件都在源码目录内，
删除源码目录即一并清理，不需要单独定位。

### 3.2 边界

- `fresh` 在解压阶段只执行一次。同一个 dep 的两个变体（shared + static）在同一次
  构建里都要建时，第二个变体看到的仍是第一个变体编过的树；cmake 按 `{variant}`
  分目录所以不受影响，autoconf / script 共用源码树的仍靠各自的 `clean` 或签名变化。
- 删除失败直接报错，不静默继续；解压失败留下不完整目录，下次重新删除再解压。

## 4. 代码触点

| 文件 | 改动 |
| --- | --- |
| `recipes/defs.star` | `dep(rebuild = "incremental")`，取值校验，写进 target |
| `src/recipe.rs` | `Target.rebuild` 字段、`rebuild_fresh()`、只允许 dep 的校验 |
| `crates/source/src/lib.rs` | `Source.rebuild_fresh` |
| `src/sources.rs` | 从 target 传给 source |
| `crates/extract/src/lib.rs` | 命中 `fresh` 时先删目录再解压，日志显示“删除旧源码目录 / 重新解压” |

## 5. 验证

- `crates/extract` 单测：`fresh` 删除旧工作区并重新解压；`incremental` 保留现树。
- `src/recipe.rs` 单测：取值校验、非 dep 使用报错。
- `src/sources.rs` 单测：声明传到 `Source`。
- 端到端：`tests/ci/history/20261210-dep-rebuild-fresh/` 临时给 luajit 声明 `fresh`，
  在源码树放脏标记并删掉 opt 前缀后重装，标记消失、前缀重建、`/lua` 正常；随后
  再一次不重建的 install 不删共享源码目录。

## 6. 没做

- 多变体的每步重解压（见 §3.2）；
- 解压失败后的自动重试（下次运行会重新删除再解压，没有单独的重试逻辑）。
