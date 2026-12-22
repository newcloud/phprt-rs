# 安装产物 strip 意图

状态：方案，未实现。落地后把行为写进 `docs/manual/USER.md`、`docs/design/CONTRACT.md`、
`docs/design/PRODUCT.md` 和 `docs/design/DESIGN.md`，再把本文移到
`docs/history/completed/`。代码与本文冲突时以代码实际行为为准。

## 1. 目标

给 phprt 增加一个可选的 **strip 意图**：开启后，本次安装落盘的运行时文件尽量去掉
符号表和调试信息，减小安装树和 opt 条目体积。

它和 `--static` 一样，只表达“希望产物是什么样”，不规定每个 recipe 怎么构建：

- 默认关闭，不改变现有构建命令和产物。
- 由 CLI、Product Bundle、Platform Bundle 传递；优先级
  **CLI 显式 > state 记住的显式意图 > Product Bundle > Platform Bundle > 关闭**。
- 执行器在安装输出落盘后，根据实际文件判断是否需要处理、怎么处理；没有必要就跳过。
- 不修改 `configure` / CMake / script 命令，不使用 `make install-strip`、
  `cmake --install --strip` 或 `CMAKE_BUILD_TYPE` 之类的构建参数。

## 2. 三层职责

| 层 | 负责什么 | 不做什么 |
| --- | --- | --- |
| Package / Recipe | 只提供原有的构建方式、安装命令、产物和约束 | 不新增 strip 字段；不声明“是否支持 strip”“是否需要 strip”；不列出例外文件 |
| Bundle / CLI / state | 传递 strip 意图和默认值 | 不按文件、按包配置 strip 命令或例外 |
| 执行器 | 把有效意图落到安装前缀：判断范围、识别文件、选择选项、维护构建身份 | 不出现产品名判断；不改变 recipe 命令 |

静态链接能力依赖每个项目怎么链接，必须由 recipe 声明 `modes`；文件能不能安全地去掉
符号和调试信息，可以从安装后的文件本身判断，规则固定在执行器里，不要求 recipe 参与。

## 3. 意图配置与传递

### 3.1 Bundle 配置

Platform Bundle 和 Product Bundle 都支持同一个表：

```toml
[strip]
enabled = true
```

- 未写 `[strip]` 或未写 `enabled` 都表示“沿用下一层”，不是显式关闭。
- Product Bundle 显式写了 `enabled = false`，覆盖 Platform Bundle 的 `true`。
- 两层都没写时默认关闭。
- 沿用现有 Bundle 分层规则，不在 recipe 或 `source.toml` 中出现。

### 3.2 CLI 与 state

- 新增互斥参数 `--strip` / `--no-strip`，用于本次命令显式覆盖 Bundle 默认值。
- 显式写出的意图和 `--static` 一样记进 state（`default_strip: Option<bool>`，
  `None` 表示没有 CLI 记住的意图）。后续 `add` / `update` 没写参数时继续使用记住的
  意图；`--no-strip` 也作为显式意图记住，用来覆盖 Platform / Product 的 `true`。
- state 不复制 Bundle 默认值；只保存用户显式传递的意图。
- `--downloads`、`plan`、`remove` 不进入安装输出阶段，不执行 strip。

## 4. 处理范围与执行时机

### 4.1 范围

| 对象 | 处理 | 说明 |
| --- | --- | --- |
| 产品安装树 | 是 | 产品本体、fold 组件、standalone 组件、PHP 扩展 `.so`、`deploy_libs` 复制进来的运行时库、树里的 `.a`（如 `libphp.a`） |
| managed dep 的 opt 条目 | 是 | 该依赖前缀下的 `bin/`、`lib/`、`libexec/` 等全部安装文件 |
| bundled 依赖 | 是的子集 | 编进产品树，由产品安装树扫描覆盖，没有独立 opt 条目 |
| system 依赖 | 否 | 宿主机文件不属于本次安装输出 |
| 工具前缀 `.phprt/build/tools` | 否 | 构建缓存，不是产品输出 |
| `{build}` / 工作区 / 下载缓存 / `backup-*` | 否 | 不是安装输出 |

### 4.2 时机

strip 是安装输出阶段，和 `BuildFlow`（autoconf / cmake / script）无关：

| 场景 | 位置 |
| --- | --- |
| managed dep 节点 | 该节点全部安装命令成功后、写入成功记录和提交 opt 条目之前，扫描该节点前缀 |
| 产品及其组件 | 所有构建命令完成后，`deploy_libs`（复制运行时库、`patchelf` 写 rpath）之后，`post_install`、`verify`、写 marker 之前，扫描产品安装树 |
| `add` / `update` | 走同一条产品收尾流程，新增的 `.so` 或重编的文件会被扫描；已 stripped 的文件跳过 |
| OCI 构建 | 整条命令在容器里执行，使用容器里的 `strip`，与编译器来源一致 |

顺序放在 `deploy_libs` 之后，是为了覆盖复制进 `lib/phprt` 和重写过 rpath 的最终文件；
放在 `verify` 之前，是为了让验证面对最终产物。`patchelf` 写出的动态段和 rpath 必须经过
验收确认不被 strip 破坏。

## 5. 必要性判断

“有必要”分两层：节点是否在范围内，以及单个文件是否值得处理。

### 5.1 传递时

- 意图关闭：不扫描任何东西，构建身份不变。
- 意图开启但对象不在 §4.1 范围（工具、构建目录、缓存、备份、system 依赖）：直接跳过。
- 解析阶段能确定没有构建 / 安装步骤的纯数据节点：跳过，不因 strip 意图生成新变体。
- 会产生安装前缀的 managed dep 和产品树：进入输出阶段。构建前无法仅凭声明判断
  产物里是否刚好没有可 strip 的文件，所以节点身份按策略确定，不在构建后反推。

### 5.2 文件扫描时

扫描只遍历目标前缀里的普通文件，不跟随符号链接，按 `(dev, ino)` 对硬链接去重。
按文件内容判断，不按扩展名：

| 文件事实 | 动作 |
| --- | --- |
| 非 ELF、非 ar 普通文件（脚本、配置、ini、头文件、证书、文本） | 跳过 |
| ELF `ET_EXEC` / `ET_DYN`（可执行文件、PIE、共享库）且存在可去除的符号 / 调试段 | `strip --strip-unneeded` |
| ELF `ET_EXEC` / `ET_DYN` 已经 stripped 或没有可去除内容 | 跳过 |
| 非 thin 的 ar 静态库（`.a`）且成员存在调试段 | 对归档执行 `strip --strip-debug` |
| 静态库成员没有调试段 | 跳过 |
| ELF `ET_REL`（`.o`、重定位对象） | 跳过 |
| thin archive（`!<thin>\n`） | 跳过 |
| 符号链接、目录、设备文件等 | 跳过 |

具体约束：

- ELF 必须保留 `.dynsym`、`.dynamic`、`DT_NEEDED` / `DT_SONAME` / `DT_RPATH` /
  `DT_RUNPATH`、`.note.gnu.build-id` 和其他 allocated note；这些由 binutils 保证，
  验收时用 `readelf` 核对。
- 静态库只删调试信息，**保留符号表和 LTO 段**，保证后续静态链接（`libphp.a`、
  dep 的 `.a`）仍然可用；不能用 plain `strip` 或 `--strip-unneeded` 处理归档。
- 不生成 `.gnu_debuglink`，也不创建 debuginfo 目录：phprt 没有独立的 debuginfo 存储，
  不能留下指向不存在文件的链接。
- 第一版不额外删除 `.comment` 和非 allocated `.note`；以后有实测收益再单独设计。
- 判定为需要处理的文件上 `strip` 失败时，带文件路径和 stderr 报错并中止，不能静默跳过，
  也不能把该节点当作成功。跳过的文件不报错。
- 只扫描本次安装前缀；拒绝空路径、`/` 和越出允许前缀的路径。

## 6. 发行版对照与取舍

Fedora 43 的 PHP / nginx / curl / libzip / libtiff 等 spec 在 `%install` 里不写
strip，由 RPM 在安装后统一处理整个 buildroot：

- 开启 debuginfo 时：`find-debuginfo.sh` 用 `eu-strip` 拆出调试信息到
  `/usr/lib/debug`，原文件保留 `.gnu_debuglink`。
- 未开启 debuginfo 时：`brp-strip` 用 `strip -g` 处理未 strip 的 ELF；
  `brp-strip-static-archive` 用 `strip -g` 处理静态库；`brp-strip-comment-note`
  清 `.comment` 和未分配 `.note`。
- 脚本按文件内容分类，注意硬链接、硬编码的跳过路径和 `RPM_BUILD_ROOT` 安全边界。

本方案借鉴的部分：

- **安装后对目录统一后处理**，不依赖 `make install-strip` / CMake strip 参数，autoconf、
  cmake、script 三种 flow 自然一致。
- **按文件事实分类**：可执行 / 共享库和静态库用不同选项，静态库保留链接符号。
- **保护动态链接和 notes**，硬链接去重，只处理本次安装前缀。

不照搬的部分：

- 不学 `strip -g` 的 fallback：它只删调试段、保留 `.symtab`，文件仍不是 stripped。
  目标是减小安装体积，用 `--strip-unneeded` / `--strip-debug` 才真正去掉。
- 不拆 debuginfo、不加 `.gnu_debuglink`：没有调试包存储。
- 不默认删除 LTO 段：静态库以后可能被支持 LTO 的节点消费。
- 不用 shell 管道拼 `file | sed | xargs`：直接读魔数和 ELF / ar 结构，避免文件名和
  解析问题。

## 7. 构建身份与复用

### 7.1 managed dep 的 opt 条目

- 策略用版本化标识（初版 `"strip": "v1"`），关闭时**不写这个字段**，保证现有未 strip
  的 `build.json` 和 `build_id` 不变。
- 开启时写进 dep 的 `build.json`，因此得到独立的 opt 条目和 `build_id`；不同 strip
  意图的产品不会互相复用对方的 dep 条目，都开启时仍可共享。
- 策略版本变化时 `build_id` 随之变化，不会误复用旧算法处理的条目。
- 文件扫描时全部跳过（例如纯数据或本来已 stripped）不改变节点身份：`build_id` 在构建
  前就要决定安装路径，不能依赖构建结果。代价是可能多一个内容相同的条目，换取身份稳定。
- strip 必须在条目提交之前完成；失败的条目不写成功记录、不算可复用。

### 7.2 产品安装树

- 有效 strip 策略进入产品构建签名和 marker 的 `inputs`。
- 开启 / 关闭切换会触发对应的重建或更新判断：开启后得到 stripped 树；关闭后不能靠
  扫描把已删除的符号恢复，需要按签名变化重编。已经 stripped 的树再次执行收尾时，
  文件级判断会全部跳过，保持幂等。
- state 不保存有效策略本身；有效值每次由 CLI / state 记住的显式意图 / 当前 Bundle 解析。

## 8. 工具与错误处理

- 只有有效意图开启时才需要 `strip`。优先使用当前构建环境 PATH 里的 binutils `strip`，
  与编译器保持一致；OCI 构建使用容器里的工具。
- 宿主缺 `strip` 时沿用现有缺命令提示机制；容器里按现有包映射自动安装（需要补
  `strip` / binutils 的命令映射）。
- 不引入 `file`、`eu-strip`、`objcopy` 等额外依赖；ELF / ar 判定用 Rust 读取文件头或
  现有 `goblin` 解析。

## 9. 不做与后续

- 不做调试信息包、debuglink、mini debuginfo。
- 不处理工具前缀、下载缓存、工作区、备份和 system 依赖。
- 不给 recipe 增加 strip 声明或按文件例外；需要保留符号的特殊产物目前没有识别到。
  真出现时再按约束模型讨论，不在执行器里写产品特判。
- `.comment` / 非 allocated `.note` 清理和 LTO 段清理暂不做。

## 10. 落地改动点

- `src/bundle.rs`：解析 Platform / Product Bundle 的 `[strip] enabled`，做分层覆盖。
- `src/main.rs` / `src/state.rs`：CLI `--strip` / `--no-strip`，state 记录显式意图，
  解析有效策略并传给构建 / 计划。
- 新增执行器模块（如 `src/strip.rs`）：前缀扫描、硬链接去重、ELF / ar 分类、调用
  `strip`、错误上报。
- `src/build.rs`：dep 节点安装后处理并写入 `build.json`；产品收尾在 `deploy_libs` 后
  执行，策略进入产品签名和 marker inputs；覆盖 `add` / `update`。
- `packages/images.toml`：容器缺命令映射补充 binutils / strip（如现有映射未覆盖）。

## 11. 验收与文档同步

验收要点：

- 默认关闭时，现有 `build.json`、`build_id`、产品签名和产物不变，旧 opt 条目继续复用。
- 开启后：ELF 文件 `file` 为 stripped、无 `.symtab` / `.debug_*`；`nm -D` 仍有动态符号；
  `readelf -d` 的 NEEDED / SONAME / RPATH 不变；`.a` 仍保留符号表并能完成静态链接。
- 覆盖三种 flow：autoconf（PHP）、cmake（依赖库 / GreatSQL）、script（FrankenPHP）；
  FrankenPHP 已 `-w -s` 时应直接跳过。静态 `libphp.a`、`--static` 静态链接验收通过。
- 优先级：CLI 显式 > state 记住的意图 > Product > Platform > 关闭；Product `false`
  能覆盖 Platform `true`。
- `add` / `update` 后再次收尾幂等；重复 `install` 不重复处理已 stripped 文件。
- strip 失败时中止并保留具体路径与 stderr；OCI 构建使用容器内 `strip`。
- 运行 `cargo fmt --all`、`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings`。

落地后同步更新：

- `docs/manual/USER.md`：CLI 参数、`[strip]` 配置、优先级、构建身份与重建行为。
- `docs/design/CONTRACT.md`：Bundle 字段、意图解析和 dep `build.json` 字段。
- `docs/design/PRODUCT.md`：安装收尾阶段、产品签名 / marker 输入。
- `docs/design/DESIGN.md`：执行器模块和安装输出流程。
- `docs/README.md`：把本文从“未实现方案”移到已完成索引或删除。
