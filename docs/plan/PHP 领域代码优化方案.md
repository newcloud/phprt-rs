# PHP 领域代码优化方案

状态：方案，未实现。

本文只针对 PHP 领域的 Rust 代码，目标是让 phprt 作为 PHP 工具做到**可靠、可控、可解释**。
Package / Bundle 数据侧的优化见 [PHP 领域 Package 与 Bundle 优化方案](<PHP 领域 Package 与 Bundle 优化方案.md>)。

与已有方案的关系：

- [固定范式基础重构](固定范式基础重构.md) 负责 lib + bin、单一 Plan、执行边界、拆分 `build.rs`。
  本文不重复这些内容，只在依赖处引用它的阶段。
- 本文不做 core / 入口 的物理拆分，不做 pgrt，不改 Recipe / Bundle 数据格式。

## 1. 定位约束

phprt 面向需要定制 PHP、愿意花编译时间、但要求结果可预期的用户。代码优化按以下顺序取舍：

1. 用户能知道系统处于什么状态（没有隐式行为）；
2. 失败时能直接定位原因；
3. 同样的输入得到同样的结果；
4. 维护者改一处不会影响无关命令。

性能优化（如减少 `clone()`）不在本文范围：耗时集中在编译 PHP 和依赖，Rust 侧开销可以忽略。

## 2. 现状与问题

数据来自 2026-12 对 `src/` 的静态统计（`wc -l`、`grep`、按函数起止行估算），未运行测试。

### 2.1 大函数与大文件

| 位置 | 规模 | 问题 |
| --- | --- | --- |
| `src/main.rs::run_body` | 约 2640 行 | install / update / add / remove 等命令的执行流程在同一函数里，靠 `matches!(&cli.cmd, ...)` 推导出的 `reinstall`、`reset`、`force`、`backup` 等布尔值分岔 |
| `src/bundle.rs::build_spec` | 约 1830 行 | 解析、合并、校验混在一起 |
| `src/main.rs::plan_root` | 约 1000 行 | 同上 |
| `src/build.rs` | 7528 行，非测试约 4500 行 | 见固定范式基础重构 P2 |
| `src/recipe.rs` | 7412 行，非测试约 5900 行 | Starlark 绑定、校验、渲染混在一起 |

后果：改一个命令容易影响其他命令；布尔组合没法单独测试；新维护者难以找到某个行为的实现位置。

### 2.2 命令语义与用户预期不一致

以下行为记录在项目 AGENTS.md 中，实施前要逐条复核当前代码：

| 编号 | 现象 | 破坏的承诺 |
| --- | --- | --- |
| S1 | `add` 只改方案，`install` 才编译 | 用户以为加了扩展，实际没生效 |
| S2 | `install --component` 不写 state，下次安装就没了 | 安装结果和记录不一致 |
| S3 | `remove` 只删 `*.ini`，`.so` 和 `build/` 留着 | 用户以为删了，安装树里还在 |
| S4 | `--root` 默认 `.`，在项目子目录运行会另建一份 `.phprt` | 状态分散，用户不知道用的是哪一份 |

旧版的 `--recipes` 和 `recipes/catalog.toml` 已被 `packages/` 与 `bundles/` 取代，
资源目录由 `--resources` / `phprt.toml` 的 `resources` 指定，不再列为问题。

### 2.3 并发与一致性

- `src/state.rs` 写文件用"先写 tmp 再 rename"，单次写入是原子的。
- `src/` 里没有项目级文件锁，只有 `crates/buildimages` 有 OCI 实例锁（固定范式基础重构 P6）。
  两个 `phprt install` 同时作用于同一个 `--root` 时，state 的"读、改、写"会互相覆盖，`build/` 会被同时写入。

### 2.4 PHP 专属逻辑写死在 Rust 里

`src/` 中 "php" 字样出现次数：`main.rs` 182、`build.rs` 160、`package.rs` 133、`bundle.rs` 127、
`marker.rs` 79、`layout.rs` 65。其中一部分是工具名，一部分是 PHP 专属行为（php.ini、`myphp` 入口、
扩展 ini 编号、extension_dir）。专属行为写在 Rust 里时，用户无法从 recipe 看到它，
违背"不是黑箱"的要求。

### 2.5 可解释性不足

`plan` 能列出会编什么，但不能回答"为什么选这个版本"。版本选择的原因（哪个组件的约束、
哪条 Bundle 默认线）只存在于求解器内部。

## 3. 目标

- 每条命令执行后，用户能说清安装树、state、lock 处于什么状态，三者一致。
- `install` 执行前，用户能看到计划摘要，并能追问每个版本选择的原因。
- 失败时报错包含：组件、阶段、完整命令、日志路径。
- 同一项目同一时间只有一个进程能修改状态。
- PHP 专属行为都能在 recipe 或 profile 里找到。

## 4. 方案

### C1：项目级排他锁

- 在内部目录（默认 `.phprt`）上取 `flock(LOCK_EX | LOCK_NB)`，会修改状态的命令（install / update / add / remove / reset）都要先拿锁。
- 拿不到锁直接报错：说明另一个进程的 PID 和命令，不等待。
- 只读命令（list / show / plan / audit）不拿锁。
- 锁文件位置、全局模式下的位置写进 `docs/design/` 对应文档。

改动范围小，不依赖其他项，最先做。

### C2：按命令拆分 `run_body`

1. 新增 `RunIntent`：由 `Cmd` 一次性转换出 reinstall、reset、backup、force 等选项，转换函数单独测试。
2. 新增 `RunContext`：平台、并行数、Go 环境、依赖布局检查等各命令共用的准备步骤。
3. 每个命令一个函数：`run_install`、`run_update`、`run_add`、`run_remove`，只接收 `RunIntent` 和 `RunContext`。
4. 拆分只搬代码，不改行为；每拆出一个命令单独提交，跑 `cargo test --workspace` 和
   固定范式基础重构阶段 0 的基线对比。

`plan_root`、`build_spec` 按同样方式拆成"解析、合并、校验"几个阶段函数。

依赖：固定范式基础重构阶段 1（lib + bin）完成后做更顺手，但不强制。

### C3：修正命令语义（S1–S4）

每一项都会改变用户可见的行为，逐项和用户确认后实施。下面只给建议方向：

| 编号 | 建议 | 需确认 |
| --- | --- | --- |
| S1 | `add` 改完方案后输出明确提示（"已写入方案，执行 install 生效"），或提供让 `add` 直接安装的选项 | 保留两步还是合并 |
| S2 | `install --component` 要么写 state，要么在输出里明确标出"本次为临时安装，不记录" | 选哪一种 |
| S3 | `remove` 同时删除该组件的 `.so` 和对应构建目录，或提供单独的 clean 命令 | 删除范围 |
| S4 | 向上查找已有的内部目录，找到就用；找不到才在当前目录新建，并提示路径 | 是否向上查找 |

### C4：PHP 专属行为移入 recipe

1. 盘点 2.4 中的出现位置，分成三类：工具名和路径（保留在 Rust，集中到一处常量）、
   PHP 专属行为（移入 `_profile.star` 或产品 recipe）、通用机制（保留）。
2. 第二类按 [PRODUCT.md](../design/PRODUCT.md) 的原则迁移：Rust 只保留机制，行为写在 profile 里。
3. 每迁移一项，构建产物和 ini 输出与迁移前一致。

先只产出盘点清单，清单确认后再迁移。

### C5：plan 的可解释性

1. 求解器在选定每个版本时记录原因：来源（Bundle 默认线、用户指定、组件约束）和约束链。
2. `plan` 默认输出摘要：新编、复用、跳过的组件数量和名称。
3. 新增查看单个选择原因的方式（形式待定，例如 `plan --why openssl`）。
4. `install` 执行前显示同样的摘要。是否需要用户确认，与 C3 一起定。

依赖：固定范式基础重构阶段 2（单一 Plan），否则展示和执行可能不一致。

### C6：失败报告

- 构建失败时统一输出：组件名、版本、阶段（下载 / 解压 / configure / make / install / 后处理）、
  失败命令、日志文件路径、日志最后若干行。
- 先核实 `crates/build` 现有输出覆盖了哪些字段，只补缺的部分。
- 依赖：固定范式基础重构阶段 3（执行边界），由 BuildEvent 承载这些字段。

## 5. 阶段与顺序

| 顺序 | 项 | 行为变化 | 前置 |
| --- | --- | --- | --- |
| 1 | C1 项目锁 | 并发时报错 | 无 |
| 2 | C2 拆分 `run_body` | 无 | 建议先做基础重构阶段 1 |
| 3 | C4 盘点清单 | 无（只产出文档） | 无 |
| 4 | C3 命令语义 | 有，逐项确认 | C2 |
| 5 | C5 plan 可解释性 | 输出增加 | 基础重构阶段 2 |
| 6 | C6 失败报告 | 输出增加 | 基础重构阶段 3 |
| 7 | C4 迁移 | 无，产物一致 | C4 清单确认 |

## 6. 验收

- 每项完成后 `cargo test --workspace` 通过。
- 无行为变化的项：与固定范式基础重构阶段 0 的基线对比，`plan` 输出、`.phprt-sig`、state 和关键产物一致。
- C1：两个终端同时执行 install，后启动的一个立即报错并给出另一个进程的信息。
- C3：每个修正项补一条集成测试，覆盖修正前的问题场景。
- C5：对 `php@8.5` 默认方案，每个 dep 都能输出选择原因。

## 7. 不做

- 不减少 `clone()` 等微观优化。
- 不拆 core / 入口 crate，不做 pgrt。
- 不做二进制缓存。
- 不改 Package / Bundle 数据格式（见另一份方案）。

## 8. 文档同步

- C1：`docs/design/` 中描述内部目录的文档、`docs/manual/USER.md`。
- C3：`docs/manual/USER.md` 对应命令章节，以及项目 AGENTS.md 中记录的坑。
- C5、C6：`docs/manual/USER.md` 的输出说明。
- 完成后本文移入 `docs/history/completed/`。
