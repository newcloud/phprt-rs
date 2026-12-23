# GCC 的 LTO（Fedora 43 方式，任务 1）

状态：已完成（2026-12-23，任务 1）。现行行为见 [USER.md](../../manual/USER.md)、
[CONTRACT.md](../../design/CONTRACT.md) 和 [TOOLS.md](../../design/TOOLS.md)；
任务 2（添加 Clang）与任务 3（Clang LTO）仍见
[CLANG-LTO.md](../../plan/CLANG-LTO.md)。

## 原任务 1 方案与验收记录

目标：不引入 Clang、不引入 `--toolchain`，让默认的现有 GCC 构建支持 Fedora 43 方式的
LTO。改动集中在 LTO 总开关、GCC 配方、注入、Strip 和身份。**首批只以 nginx 做构建／
运行验收；PHP 的 LTO 不在任务 1 范围**（原因和处理见下面的 PHP 小节）。

范围：

- **可行性确认**：先用现有 Fedora 43 实测事实做小范围验证（`-flto=auto
  -ffat-lto-objects`、GCC 链接自动加载 `liblto_plugin.so`、`brp-strip-lto`），确认当前
  phprt 的 Flow、静态库和安装后处理能承载。
- **开关**：Platform Bundle `[toolchain.lto] enabled`，`fedora43.toml` 默认 `true`、
  `debian13.toml` 默认 `false`，未写按 `false`。Product Bundle 允许
  `[product_build.lto] enabled` 覆盖平台默认；解析优先级 CLI > state > Product Bundle >
  Platform Bundle > 关闭。CLI `--lto` / `--no-lto`，state 顶层 `lto.enabled`，接收命令、
  `--reinstall` / `--reset`、`scheme` 导出全部按 §6.1 的 Strip 对齐规则实现。`plan`
  显示有效值、模式和来源（CLI / state / Product Bundle / Platform Bundle）。
- **GCC 配方**：`packages/toolchain.toml` 增加 `[compilers.gcc.lto]`：`compile =
  ["-flto=auto", "-ffat-lto-objects"]`、`link = []`、`archive_tool = "gcc-ar"`、
  `allowed_linkers = ["system", "bfd", "mold"]`（以任务内实测清单为准）。虽然本任务只有 GCC，读取配方
  时仍按“编译器族 → `[compilers.<族>.lto]`”取，参数结构同时定义编译注入、链接注入、
  归档工具和 Linker 校验四类通道，避免任务 3 改查询和注入机制。
- **作用范围**：LTO 参数注入所有参与构建的目标节点（产品、依赖、组件、扩展），不作用于
  构建期工具。LTO 专用 strip 只作用于不再参与链接的最终产物/最终安装树；实现首期选择
  在 LTO 开启时跳过 `.a` 静态库的普通 strip（避免移除依赖的 `.gnu.lto`），可执行文件
  和共享库仍正常 strip；不再套用原有 GNU 静态库参数。后续若要实现
  `brp-strip-lto` 式专用 stripped，只移动不会影响后续链接的产物。
- **平台/架构例外**：Fedora 43 在 `riscv64` 关闭 LTO。需要能表达这一平台条件并在
  `plan` 显示原因（Platform Bundle 的 target 条件覆盖 LTO 默认值，或能力表 LTO 条目
  按架构适用）；不能在 `riscv64` 上错误地注入 GCC LTO 参数。
- **非 GCC 环境**：本任务没有编译器选择，仍沿用 `CC` / `CXX` 和默认 `gcc`。若探测到
  实际默认编译器不是 GCC（例如用户把 `CC` 设为 clang），开启 LTO 时按“该族没有 LTO
  配方”明确报错并提示 `--no-lto`，不能把 GCC 参数发给 clang。
- **最小 LTO 约束入口**：为 PHP recipe 的“不支持全局 LTO”约束提供最小的声明和解析
  校验（命中请求即报错）；完整的编译器族 / 版本兼容声明 DSL 仍归任务 2，不在本任务
  提前展开。
- **身份**：实际 LTO 开关、配方参数、编译器版本和插件版本进入 `build.json`、依赖
  `build_id`、产品 marker 和缓存键；关闭/开启 LTO 的产物不复用缓存。旧 state 没有
  `lto` 的已安装实例按关闭处理。

#### PHP 不在任务 1 的 LTO 验收范围

- Zend / PHP 在 LTO 下会报错，不能把它当作普通 GCC 产品套用 `fedora43` 的全局 LTO。
  static-php-cli 的实践（其 performance 文档与 Issue #838）是：Unix 默认不开 LTO；
  需要时只对 **PHP 核心和源码树内扩展** 做限定范围的 LTO，保持**单一编译器族**并使用
  **一致的 `-flto=thin`**（其工具链是 Clang/Zig），依赖库和跨编译器族不混入，不做
  全局开关；GCC 使用 global registers 时 LTO 也失败。
- 因此任务 1 为所有 PHP Product Bundle 写 `[product_build.lto] enabled = false`，让
  Fedora 43 的默认开启不影响现有 PHP 构建。`plan` 应显示“product override”。同时
  PHP recipe 声明“不支持全局 / Fedora 式 LTO”的兼容性约束；用户显式加 `--lto` 时在
  解析期报错，不进入 Zend 编译，不静默生成有问题的二进制。
- 任务 1 **不支持** PHP 的 LTO；PHP 的限定范围 LTO（含所需的上游补丁、SAPI 开关和
  构建流程）作为独立方案在 Clang 与 Clang LTO 之后再评估，不塞进本任务。

#### 任务 1 的测试方案（先 nginx）

测试对象与镜像：

- 产品用 `nginx@1.29`（当前默认系列），依赖闭包至少覆盖 `openssl`、`pcre2`、
  `zlib`（`zlib-ng-compat`）、`libxcrypt`、`luajit`、`libbrotli`；需要验证包内
  `nginx` 本体与这些依赖都经过目标节点注入，工具节点不注入。
- 集成测试在 Fedora 43 与 Debian 13 的 OCI 构建镜像里各跑一遍，确保一个默认开启、
  一个默认关闭，不依赖作者本机环境。

单元／契约测试：

1. **配置解析与优先级**：`[toolchain.lto]`、`[product_build.lto]` 的合法字段、未知
   字段、类型错误；`fedora43` 默认 on、`debian13` 默认 off、未写 off；PHP Product
   Bundle 覆盖 off 优先于平台；CLI `--lto` / `--no-lto` 覆盖 state，state 覆盖 Product
   Bundle，再覆盖 Platform Bundle；`--lto` 与 `--no-lto` 互斥。
2. **生命周期**：`install` / `update` / `plan` 接收开关；`add` / `remove` 不接收并沿用
   state；首次安装写入 state；`--reinstall` 保留、`--reset` 重取 Bundle 默认；旧 state
   无 `lto` 时已安装实例按 off、未安装实例按 Bundle 默认；`scheme` / `scheme --lock`
   导出显式 `--lto` 或 `--no-lto`。
3. **注入与身份**：目标节点 C / C++ 环境都带 GCC 配方参数；构建期工具不注入；
   `link = []` 时 GCC 驱动仍能链接 LTO 对象；`plan --json` / `show` 输出有效值、来源；
   LTO 开/关、参数或编译器版本改变会改变 `build_id`、marker、`build.json` 和缓存键。
4. **非 GCC / 架构条件**：用临时 recipe 把默认 `CC` 指向 clang（或测试桩探测结果），加
   `--lto` 预期报“没有该族 LTO 配方”并提示 `--no-lto`，加 `--no-lto` 正常构建；
   `riscv64` 条件下 fedora43 的有效 LTO 为 off 且 `plan` 说明来源，不能注入 GCC 参数。
5. **Strip 处理**：用 `fat` 的 `.o` / `.a` 夹具验证 LTO 专用 strip 只移除
   `.gnu.lto*` / `.gnu.debuglto*` 等段并保留原生代码；普通 ELF strip 行为不变；若执行
   专用 strip，验证不会提前剥掉后续还要参与最终链接的依赖 `.a`。

nginx 集成验收：

| 场景 | 命令 / 环境 | 通过判据 |
| --- | --- | --- |
| Fedora 43 默认开启 | `phprt plan nginx@1.29`、`phprt install nginx@1.29` | plan 显示 LTO 来自 Platform Bundle；编译日志含 `-flto=auto -ffat-lto-objects`；构建树中间 `.o` / `.a` 有 `.gnu.lto` 段；最终 `sbin/nginx -V` 成功，现有 nginx 运行检查通过（启动、请求响应、模块输出） |
| Fedora 43 关闭 | 同一树 `phprt install nginx@1.29 --no-lto` 或新目录安装 | 编译和链接不含 LTO 参数；state 记录关闭；产物可运行；`plan` 显示 CLI/state 来源 |
| Debian 13 默认关闭 | `phprt install nginx@1.29` | 不注入 LTO，与改造前一致；`--lto` 能开启并构建成功（覆盖非 Fedora 的 GCC 版本） |
| 切换与缓存 | 在 LTO 开/关之间切换，重复 `plan` / `install --reinstall` / `--reset` | 配置变化触发重建且不复用另一 LTO 状态的缓存；`--reinstall` 保留原开关，`--reset` 采用 Bundle 默认；重复构建 up-to-date |
| 导出与旧 state | `scheme`、删除/保留旧 state 字段后重跑 | 导出带显式开关且可重新执行；旧已安装 state 按 off 处理不误开 LTO |
| PHP 回归（非 LTO 验收） | Fedora 43 上 `phprt plan php@8.5`、`phprt install php@8.5`；再试 `--lto` | 默认 plan 显示 PHP Product Bundle 覆盖为 off；不注入 LTO；现有 PHP 构建/`php -v` 通过；显式 `--lto` 在解析期报“不支持全局 LTO”并指向后续限定范围方案 |

验收：

- 上述 nginx 集成场景全部通过；`fedora43` 默认 GCC LTO 的最终链接确实由 GCC 加载
  LTO 插件并消费依赖的 LTO 对象（看构建日志与对象段），不是只编译带参数却从未用上。
- `debian13` 默认行为与改造前一致；开关、state、导出、重装/重置和缓存隔离全部通过。
- PHP 在 Fedora 43 默认下不因任务 1 的 LTO 变成不可安装；PHP 限定范围 LTO 不在本任务
  验收项内。
