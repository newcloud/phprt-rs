# install 的 `--reinstall` / `--reset`

一次性记录，不作实施依据；现行行为见 [USER.md §4.7](../../manual/USER.md#force-boundary)、
[GLOSSARY.md](../../GLOSSARY.md)。

记录 2026-12-03 把 `install --force` 拆成 `--reinstall` / `--reset` 的原因、命名依据
和验证结果。落地提交待上传后补；改动本身以代码和现行文档为准。

## 1. 问题

用户看到 `install nginx@1.31 --force` 时，会把它理解成“按当前 bundle 重新安装”。
实际行为是按 `state.json` 里记录的旧方案和版本线重装：旧项目把 `zlib` 固定在
`1.3` 后，即使 bundle 已经默认 `zlib = "zlib-ng-compat@2.3"`，`--force` 仍然装
`zlib 1.3.2`。

同时，`--force` 这个名字只表达“强行执行”，不表达“按已装方案重装”，也不表达
“忽略旧配置”。用户还要知道 state 是什么，才能猜出两者的区别。

## 2. 命名依据

| 项目 | 参数 | 含义 |
| --- | --- | --- |
| apt / dnf / pip | `--reinstall` / `--force-reinstall` | 重装同一套 |
| Helm | `--reset-values` | 忽略上次的值，回到 chart 默认值 |
| Terraform | `init -reconfigure` | 忽略已保存的配置重新配置 |
| CMake | `--fresh` | 删除缓存，从零配置 |

最终选：

- `--reinstall`：和包管理器一致，表示“按现在装着的这套重装”；
- `--reset`：直接说“回到默认配置”，比 `--fresh` / `--reconfigure` 更少术语。

`--force` 不再用于 `install`，只保留在 `add` / `remove` / `buildimages`，继续表示
跳过一致性检查和覆盖确认。

## 3. 行为

| 命令 | 方案来源 | 旧安装树 |
| --- | --- | --- |
| `install <产品>@<系列>` | 已装方案；没有则 bundle 默认 | 已一致时不动 |
| `install <产品>@<系列> --reinstall` | 已装方案和版本线 | 改名备份后重装 |
| `install <产品>@<系列> --reset` | 当前 bundle 默认 + 命令行参数 | 改名备份后重装 |
| `install <产品>@<系列> --lock` | 已装方案 + state 记录的实际补丁 | 按判定矩阵 |

`--reset` 丢掉 `state.components`、`state.deps`、`state.bindings`、`state.sections`、
`thread_safety` 和 `configure`；保留产品补丁（`installed_version`）、产品输入和构建
环境。也就是 `add` 加进来的组件、之前的 `--sapi` / `--modules` / `--configure` 选择
都会回到默认值。

参数互斥：`--reinstall` 不能和 `--reset` 同用；`--reset` 不能和 `--lock` 同用。

## 4. 验证

用临时 root 写一份旧 state（nginx 1.31，`zlib 1.3`），只跑到上游补丁检查的提示：

```text
$ phprt install nginx@1.31 --reinstall
  zlib 1.3        已装 1.3.2

$ phprt install nginx@1.31 --reset
  zlib-ng 2.3     本地 2.3.3
```

`--reinstall --reset`、`--reset --lock`、`install --force` 都报参数错误。完整脚本和
记录在 [`tests/ci/history/20261202-2357-install-flags/`](../../../tests/ci/history/20261202-2357-install-flags/)。

`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、
`cargo build --workspace --release` 和 `scripts/check-docs.py check` 通过。

没测：真正跑一次完整的 `--reset` 安装；PHP 的 `--sapi` / 已加组件清理只有 state
单元测试覆盖。

## 5. 相关改动

- `src/main.rs`：`install` 新增 `reinstall` / `reset`，`reset` 在加载 state 后清空
  保存的选择；
- `src/state.rs`：新增 `ProjectState::reset_to_defaults`；
- `src/marker.rs`、`src/buildenv.rs`：提示和镜像切换参数从 `--force` 改成
  `--reinstall`；
- `docs/manual/USER.md`、`docs/GLOSSARY.md` 及 PHP / nginx / OCI 手册同步；
- `tests/plan_lock.rs`：round-trip 测试改用 `plan --lock` 作基准，避免 catalog 补丁
  前进后与锁定结果不一致。
