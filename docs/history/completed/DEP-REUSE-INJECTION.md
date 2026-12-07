# 依赖复用状态注入：下载、解压、编译

状态：已完成（2026-12-07，34f13f8）。仅作历史，不再作为实施依据；现行行为见
[manual/USER.md](../../manual/USER.md) §4.2 / §6.5 / §8.1 / §9.1 / §10.4、
[design/DESIGN.md](../../design/DESIGN.md) §5.6–5.8、
[design/DEP-STORE.md](../../design/DEP-STORE.md) §5 / §8。

## 1. 背景

依赖装在内容寻址的共享存储里（[DEP-STORE.md](../../design/DEP-STORE.md)）：
`<opt>/<包名>-<版本>/<build_id>/`，条目完整就直接复用，不重编。

但“复用”目前只发生在编译阶段：下载、解压两段仍然对每个依赖照常执行。
结果是同一个 `install` 里三段口径不一致：

- 下载：`[deps] libzip 1.12.1 ✓ 已存在（1.3 MB）`
- 解压：`[deps] libzip 1.12.1 ✓ 已解压`
- 编译：列表里根本没有 libzip（`src/build.rs` 里 `opt_entry_ready` 成立后直接
  `continue`，节点没有进入 `steps`）

依赖越多，`解压源码（11 个）` 和 `编译并安装（2 个）` 的落差越明显。对已经复用的
依赖，下载和解压都是白做；`--offline` 时压缩包缺失还会因为用不到的源码报错。

## 2. 现状代码路径

| 阶段 | 入口 | 复用判定 |
| --- | --- | --- |
| 下载 | `fetch_sources` → `phprt_download::run` | 没有，只看压缩包缓存 |
| 解压 | `fetch_sources` → `phprt_extract::run` | 没有，只看目录非空 |
| 编译 | `build::run` → `phprt_build::run` | `opt_entry_ready`，成立就 `continue` |

关键事实：判定所需的 `build_id` 只依赖 recipe、工具解析、编译器、构建形态和依赖闭包，
**不读源码树**。`src/flow/` 和 `src/render.rs` 只做字符串渲染；`dep_record` 只拼路径、
版本和命令。唯一读源码目录的是 bundled 组件的 `source_sig()`，与依赖无关。

所以“在解压之前判定”不需要等源码，可以把判定前移。

## 3. 目标与非目标

目标：

1. `plan`（`plan::resolve` + `prepare_order`）之后判定一次，把结果注入下载、解压、
   编译三段；
2. 复用的依赖不下载、不解压、不编译，但三段都要出现，并显示“复用”状态；
3. 三段的口径一致，汇总能看出“实际做了多少、复用了多少”；
4. 不改变阶段顺序、opt 布局、`build_id` 算法、`--static` 语义。

非目标：

- 不在 `plan` 预览里显示复用（预览仍用 `<build_id>` 占位，见 §11）；
- 不把工具的复用判定前移（工具的跳过依据在源码目录的 `.phprt-sig`，必须先解压）；
- 不做跨机器/二进制缓存；
- 不改变 `--downloads` 的“只下载、全量下载”语义：它是用户显式的源码预取，供之后
  离线安装使用；即使依赖已经复用，也要把源码包下载下来（见 §6.1）。

## 4. 方案总览

```text
plan::resolve → prepare_order            （工具版本、编译器已确定）
        │
        ├── --downloads：不判定，全量下载后返回（现有行为，见 §6.1）
        │
        ▼
build::plan（新）                       只读，不写 opt
  按拓扑序走 tools + deps，算 tool-sig 和 dep 的 build_id
  输出 DepPlan：槽 → { entry, ready, artifacts }
        │
        ├── 下载：ready 的依赖跳过，显示 复用（跳过下载）
        ├── 解压：ready 的依赖跳过，显示 复用（跳过解压）
        └── 编译：消费同一份 DepPlan，ready 的依赖压一条“复用”步骤
```

判定只有一份：下载、解压、编译都读 `DepPlan`，不在编译阶段重新算一遍。否则两处
判定一旦漂移，就会出现“解压跳过了、编译认为要重编”，然后报源码目录不存在。

## 5. 复用判定：`build::plan`

### 5.1 输入

与 `build::run` 相同：`reg`、`order`、`sel`、`build_features`、`Options`。调用点在
`prepare_order` 之后、`fetch_sources` 之前；此时工具解析、编译器档位、构建环境
（host / oci）都已确定。

调用前要先算出两样东西（都是纯计算、无副作用）：

- `build_features`：`plan::with_dep_defaults(...)` 的结果，和 `build::run` 收到的
  完全一致；不能用原始 `features`，否则依赖闭包和 `build_id` 会不同。
  `add` / `remove` 目前在 `fetch_sources` 之后才算，实现时前移即可。
- 构建环境键：`buildenv::signature_key(&project)`。`add` / `remove` 同样在
  `fetch_sources` 之后才算，前移即可。

路径必须和 `build::run` 用同一份口径：`build::run` 会先 `fs::canonicalize(root)`，
再用它拼 tree / opt / build 目录，并把 `{root}` / `{tree}` / `{prefix}` / `{build}`
规范化进 `build.json`。实现时把这段抽成一个共享的 `Paths`（canonical root、tree、
opt dir、build dir），`build::plan` 和 `build::run` 都从它取。否则相对 `--root` 和
绝对 `--root` 可能算出不同的规范化文本，或者产物检查落到错误的当前目录，已有条目
不再命中。

### 5.2 计算

按 `order` 的拓扑序遍历，只处理 `Kind::Tool` 和 `Kind::Dep`：

- 工具：算 `tool_signature`。依赖的 `build.json` 里嵌了 store 工具的签名，
  所以工具必须先算；这部分要和 `build::run` 用同一套 helper（命令渲染、`tool_env`、
  编译器事实），不能复制一份近似逻辑。
- 依赖：算占位前缀下的命令、环境、产物，生成 `build.json`，得到 `build_id`，
  再按真实前缀调用 `opt_entry_ready`（`build.json` 一字不差 + 重 hash 相符 + 产物齐全）。
  `--static` 时的 `<build_id>-static` 视图路径也在这里算好（只算路径，不写视图），
  视图由 `build::run` 统一补建。

这部分全部落在 `src/build.rs` 现有函数上：`dep_build_commands`、`dep_record`、
`build_env`、`ctx`、`opt_entry_ready`。实现时把循环里现在这段（`src/build.rs` 的
dep 分支）提成公用函数，`build::plan` 和 `build::run` 都调用它。

这个前移依赖一个隐含约束：工具签名和依赖签名都不能读源码内容（现在都不读）。
以后如果给工具签名加 `source_sig` 之类的输入，plan 就不能再在下载前算，这条设计
要跟着改。

### 5.3 输出

```text
DepPlan {
  deps: BTreeMap<槽名, PlannedDep>,   // PlannedDep { entry, ready, artifacts }
  tool_sigs: BTreeMap<(名字, 版本), sig>,  // 编译阶段直接复用，避免两次计算
}
```

`build::run` 消费 `DepPlan`：

- 依赖的 `entry.prefix` / `entry.record` / `artifacts` 直接用，不再重算；
- 进入执行前、在 `<opt>/.lock` 内对**每个**依赖再调一次 `opt_entry_ready`：
  - 现在完整 → 压一条 `reuse` 步骤（包括 plan 时还不完整、期间被别的进程建好的）；
  - planned-ready 但现在不完整 → 报错退出（“opt 条目在计划后被删除，重新运行刚才的命令
    会重新下载源码”），不会静默重编，因为源码已经被跳过了；
  - planned-not-ready 且现在仍不完整 → 正常编译（源码已下载/解压）。
- 只要复用（无论 plan 时是否 ready），就要执行 `write_static_view`（`--static` 时）。
  静态视图是派生产物，跳过编译不能连视图一起跳过，否则首次静态复用会缺
  `<build_id>-static`。

这条复验只允许“升级”：plan 时不全、期间被别的进程建好 → 直接复用（多下的源码
只是浪费）；plan 时 ready、现在被删 → 报错，不会降级去编译。

### 5.4 为什么判定在下载/解压期间不会失效

- 条目内容寻址：另一个构建进程只会删**自己 `build_id`** 的前缀；看到同一条目完整
  就复用，不会动我们判定的条目。
- 同一个 opt 存储上的构建本来就串行（`<opt>/.lock`，`src/build.rs` 的
  `lock_opt_store`）。
- 唯一能删除它的是 `opt gc`（见 §7）。判定不持锁，这段窗口靠执行前复验兜底。

## 6. 三个阶段的注入

### 6.1 下载

**`--downloads` 不进入复用逻辑。** 正常 install / update / add / remove 的下载是内部
步骤，依赖复用了就不需要压缩包；`--downloads` 是用户明确要求“把源码包物化到缓存”，
通常是为了之后断网安装，跳过了就会留下缺口。所以：

- `--downloads` 不调用 `build::plan`（它不进入解压和编译，判定是白算）；
- 下载清单不注入 skip 集合，行为与现在完全一致；
- 过滤只发生在 `!download.downloads` 的正常安装分支，并显式绑定这个条件，
  不依赖“下载阶段默认跳过”的隐式行为。

`fetch_sources` 仍用 `sources::collect` 的完整清单，按 archive 去重后：

- 一个 archive 的所有 source 都复用 → 不下载，显示
  `[deps] libzip 1.12.1 ✓ 复用（跳过下载）`，计入“复用”；
- archive 只要有任一节点不复用（provider / 共享源码段）→ 照常下载，显示现有状态。

`Source` 没有 id；判断一个 source 是否复用时，用 `label == "deps"` + `name`（槽名）
去 `DepPlan.ready` 里查。provider 的 `name` 仍是槽名（如 `zlib`），`unpack_display`
才是具体包名目录（如 `zlib-ng-compat`），两者不要混。

汇总：`下载完成: 0 个，已存在 2 个，复用 9 个`。

这里的“复用 N 个”按 archive 计：下载清单本来就按 archive 去重，provider 或共享源码段
会让一个 archive 服务多个依赖节点，所以这个数字不一定等于依赖节点数。

`phprt_download::run` / `run_outcomes` 加一个 skip 集合（按 archive）；默认空集合，
catalog 更新等现有调用方行为不变。

### 6.2 解压

`phprt_extract::run` 加一个按**相对解压路径**（`Source::unpack_display`）的 skip 集合
和标签：

- 命中 → 不 stat、不创建目录，显示 `[deps] libzip 1.12.1 ✓ 复用（跳过解压）`；
- 其余照旧（目录非空显示“已解压”，否则解压）。

不要用 `Source::unpack` 的绝对 `PathBuf` 做匹配：`sources::collect` 用的是
`cli.root`，plan 可能用 canonical root，两个 `PathBuf` 文本上可能不相等。按
`unpack_display`（相对项目根的路径）或 `(label, name)` 匹配都可以，前者最直接。

汇总：`解压完成: 0 个，已存在 2 个，复用 9 个`。

### 6.3 编译

`crates/build` 的 `Step` 加 `reuse: Option<String>`，`Summary` 加 `reused`：

- `reuse` 步骤不检查工作目录、不写 `.phprt-sig`、不查产物（复用依据是 opt 条目，
  不是源码树签名）；
- 逐行显示 `[deps] openssl 3.5.10 ✓ 已复用`；
- `--static` 且该条目有 `<build_id>-static` 视图时显示 `已复用（静态视图）`；
  视图仍由编译阶段补建（复用条目也要执行 `write_static_view`），不需要源码。

汇总：`编译完成: 1 个，复用 9 个，已构建跳过 1 个`。

### 6.4 完整示例

```text
下载完成: 0 个，已存在 2 个，复用 9 个

解压源码（按构建顺序，11 个）
  [tool] patchelf 0.19.3           ✓ 已解压
  [deps] openssl 3.5.10            ✓ 复用（跳过解压）
  [deps] libcurl 8.23.0            ✓ 复用（跳过解压）
  ...
  [product] php 8.5.13             ✓ 已解压
解压完成: 0 个，已存在 2 个，复用 9 个

编译并安装（按构建顺序，11 个）
  [tool] patchelf 0.19.3           ✓ 已构建
  [deps] openssl 3.5.10            ✓ 已复用
  [deps] libcurl 8.23.0            ✓ 已复用
  ...
  [product] php 8.5.13             ✓ 完成
编译完成: 1 个，复用 9 个，已构建跳过 1 个
```

## 7. 并发、锁与 gc

- 判定放在 `lock_build_dir` 之后（同一构建目录上的 install 已经串行），但**不拿**
  `<opt>/.lock`。下载可能很久，拿锁会把共享同一个全局 opt 的其他 install 堵住。
- 判定结果对其他构建进程稳定（§5.4）；执行前在 `<opt>/.lock` 内复验，兜住 gc 或
  手动删除。
- 锁顺序不变：构建目录锁 → opt 锁。
- **顺带修已有的隐患**：`opt gc` 现在不拿 `<opt>/.lock`（`src/opt.rs`），可能在构建
  往前缀里写文件时把条目删掉。让 gc 也拿这把锁，至少和构建串行。
- 但 gc 补锁**不能**消除“判定 → 下载/解压 → 构建”这段窗口：判定和下载都不持锁，
  gc 仍可能删掉还没有被任何已装树引用的 planned 条目。所以 §5.3 的复验报错仍然是
  兜底；文档不承诺 `opt gc` 可以和 `install` 随意并发。
- 不引入“判定时持锁到构建结束”的方案：收益只是省掉一个手动 GC 竞态，代价是下载和
  解压全程独占共享存储。

## 8. 代码触点

| 文件 | 改动 |
| --- | --- |
| `src/build.rs` | 抽共享 `Paths`（canonical root / tree / opt / build 目录）和 dep 记录的公用计算；新增 `pub fn plan(...) -> DepPlan`；`build::run` 接 `DepPlan`；`reuse` 步骤；`opt_entry_ready` 复验与 `write_static_view` |
| `src/main.rs` | install / update / add / remove：把 `build_features`、构建环境键提前；`prepare_order` 后、`fetch_sources` 前调 `build::plan`；把 `DepPlan` 传进 `fetch_sources` 和 `build::run`；`--downloads` 不判定 |
| `crates/download` | `Options` 加复用 archive 集合（只有正常安装传入，`--downloads` 不传）；命中显示 `复用（跳过下载）`，汇总加 `reused` |
| `crates/extract` | `run` 加复用 `unpack_display` 集合；命中显示 `复用（跳过解压）`，汇总加 `reused` |
| `crates/build` | `Step.reuse`、`Summary.reused`；`run` 先判 reuse，不执行命令 |
| `src/opt.rs` | `gc_in` 拿 `<opt>/.lock` |

`sources::collect`、`layout`、`build.json` 内容、`.phprt-deps.json` 都不改。

## 9. 文档同步（实施后）

| 文档 | 内容 |
| --- | --- |
| `manual/USER.md` | §4.2 install 流程（判定时点）；§6.5 下载/解压/编译输出；§8 下载清单与跳过；§9 解压状态与汇总；§10.4 跳过与重编；`--offline` 说明 |
| `design/DESIGN.md` | §5.6 下载、§5.7 解压、§5.8 编译：复用判定在下载/解压之前，三段读同一份结果 |
| `design/DEP-STORE.md` | §2.1、§5 判定在下载/解压之前、构建消费同一结果；§8 并发与 gc 锁 |
| `docs/README.md` | 本方案从“未实现方案”移除或转 `history/completed/` |

实现完成后把本文件转成 `design/` 里的正式章节（或 `history/completed/`），
按仓库惯例只保留一份现行描述。

## 10. 测试与验收

单元：

- `build::plan`：临时 opt 里放完整/缺 `build.json`/缺产物的条目，判定分别为
  ready / not-ready；同一输入两次得到相同 `build_id`。
- `crates/download`：skip 集合命中时不调用传输、不校验缓存文件，计入 `reused`。
- `crates/extract`：skip 命中时目录保持不存在，计入 `reused`。
- `crates/build`：`reuse` 步骤不创建 cwd、不写 `.phprt-sig`，汇总计数正确。

真实构建（`/tmp/opencode/phprt-full` 或本机项目）：

1. `install php@8.6 --static`，再 `install php@8.5 --static`：
   三段都显示 9 条复用，`build/logs` 里没有新的 `dep-*.log`。
2. 用 `--reinstall`（或改一个 configure 参数）强制重编，同时 `rm -rf <build-dir>/deps`：
   依赖仍然不解压、不编译，产品正常构建。直接重跑会命中 UpToDate 提前退出，
   验证不到这条路径。
3. 删掉一个 opt 条目后强制重编：只有该依赖重新进入下载清单（压缩包可能还在缓存，
   显示“已存在”）、解压、编译，其余仍复用。
4. 清空 `downloads/` 下的依赖压缩包（保留产品和工具），`--reinstall --offline` 重跑：
   依赖复用时安装成功，且没有依赖的下载 / 解压 / 编译输出。
5. `--downloads` 与复用解耦（三条一起验）：
   - 依赖全部复用、清空依赖压缩包后执行 `--downloads`：压缩包必须重新下载，
     输出不出现“复用”，不进入解压 / 编译，也不写 state；
   - 同一状态执行 `--downloads --offline`，只清依赖压缩包、保留产品和工具包：
     必须失败，证明没有把 opt 条目当作“已经下载”；
   - 同一状态走正常 install（强制重编）：依赖显示“复用（跳过下载）”，
     证明两套语义确实分开。
6. 相对 `--root` 验收：在项目目录里用 `--root .` 跑一次，再在别处用绝对 `--root`
   强制重编跑同一次安装，两边应命中同一批 opt 条目（防止 canonical root 口径不一致）。
7. 至少跑一次 `add`（例如 `add php@8.5 xdebug`）：复用依赖在三段都显示状态，
   没有重新下载 / 解压 / 编译。
8. 静态链接验收：`readelf -d <tree>/bin/php | grep NEEDED` 不含依赖 `.so`。
9. `opt gc` 与构建并发：在构建阶段启动 gc，它应等待而不是删正在用的条目；
   判定→下载这段窗口仍可能被 gc 撞上，按 §7 的复验报错处理。

## 11. 未做的部分 / 开放问题

- **plan 预览显示复用**：`plan` / `plan --json` 仍用 `<build_id>` 占位。真正的复用
  预览需要完整构建环境，和 DEP-STORE §10 的“plan 预览真实 build_id”是同一件事。
- **pending 引用文件**：另一个思路是判定后写一份临时关系文件，让 gc 把 planned
  build_id 当作被引用，从而不依赖复验。文件会引入清理和崩溃残留语义，暂不采用。
- **`--downloads` 跳过复用（明确不做）**：保持全量下载。它的用途是预取源码，
  跳过会让“只下载”变成“什么都不下”，也会破坏“缓存空时 `--downloads --offline`
  必须失败”的现有契约。
- **工具复用前移**：工具签名要读到源码目录或已安装前缀的 `.phprt-installed`，
  不在本轮范围。

## 12. 实施顺序（确认后）

1. 先把 root / tree / opt / build 目录的口径统一成共享 `Paths`，再抽公用计算，新增
   `build::plan`，补单元测试；确认 `plan` 和 `build::run` 算出的 `build_id` 逐槽相等。
2. 下载 / 解压注入 skip 集合与显示、汇总；`--downloads` 分支保持全量下载、不传
   skip 集合。
3. `build::run` 消费 `DepPlan`，加 `reuse` 步骤与汇总；执行前复验。
4. `opt gc` 补锁。
5. 同步文档，跑 §10 的真实构建验收，提交并推送。
