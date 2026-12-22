# Strip 安装策略与产物处理

状态：方案，未实现。落地后把行为写进 `docs/manual/USER.md`、`docs/design/CONTRACT.md`、
`docs/design/PRODUCT.md` 和 `docs/design/DESIGN.md`，再把本文移到
`docs/history/completed/`。代码与本文冲突时以代码实际行为为准。

## 1. 目标

给 phprt 增加两个相互独立的 Strip 策略：

1. **Build Environment Strip**：作用于 phprt 管理的 Dep 和 Tool。
2. **Product Strip**：作用于 Product、Builtin Extensions 和 External Extensions。

Strip 不属于 Recipe Build Flow。Recipe 不声明 Strip 字段，不要求 Recipe 自己调用
`strip`。Bundle 提供默认策略，CLI 只覆盖两个范围的 `enabled`，Rust Core 根据最终
产物类型选择参数并执行。

核心原则：

- **Strip 是安装实例持续采用的构建策略**，不是一次命令的临时动作。
- 两个范围分别配置、分别保存、分别传递，不合并成一个全局开关。
- Strip 会改变产物内容，因此必须进入对应产物的构建身份。

## 2. 两个独立范围（模型 A）

### 2.1 Build Environment Strip

配置位置：Platform Bundle。

```toml
[build_environment.strip]
enabled = true
strip_executable = "--strip-unneeded"
strip_shared_library = "--strip-unneeded"
strip_static_library = "--strip-debug"
```

作用范围：

- phprt 自行构建和管理的 Dep。
- phprt 自行构建和管理的 Tool。
- Dep / Tool 安装前缀里的可执行文件、共享库、静态库。

不作用范围：

- 系统已经提供、由 phprt 直接使用的 Tool。
- Product。
- Product 的 Extensions。

Dep 和 Tool 共用同一套 Build Environment Strip 策略，不分别增加配置。

### 2.2 Product Strip

配置位置：Product Bundle。

```toml
[build.strip]
enabled = true
strip_executable = "--strip-unneeded"
strip_shared_library = "--strip-unneeded"
strip_static_library = "--strip-debug"
```

作用范围：

- 当前 Product 的安装树。
- Product 的 Builtin Extensions。
- 后续由 phprt 管理安装的 External Extensions。
- 安装树里的运行时库（包括 `deploy_libs` 复制进来的 `.so`）和静态库（如
  `libphp.a`）。

不作用范围：

- Dep。
- Tool。
- 系统库。

Extension 不单独声明 Strip 策略，继承所属 Product 的有效 Product Strip 策略。
Extension 构建过程中使用的 Dep 仍然使用 Build Environment Strip，不继承 Product
Strip。

### 2.3 两个范围互不继承

Product Strip 不继承 Platform Bundle 的 Build Environment Strip，反之亦然。
Platform Bundle 开启 Build Environment Strip 不会让 Product 自动开启 Strip。

## 3. Bundle 字段

两个范围使用相同的一组字段：

| 字段 | 含义 | 默认值 |
| --- | --- | --- |
| `enabled` | 是否执行 Strip | `false` |
| `strip_executable` | 可执行文件使用的 GNU Strip 参数 | `--strip-unneeded` |
| `strip_shared_library` | 共享库使用的 GNU Strip 参数 | `--strip-unneeded` |
| `strip_static_library` | 静态库使用的 GNU Strip 参数 | `--strip-debug` |

- 未写整个表时，该范围关闭。
- 写了表但省略参数时，使用默认参数。
- 参数值是 GNU Strip 选项列表，按空白拆成多个参数；不经过 shell，不做变量展开。
- 第一阶段只支持 GNU Binutils 的 `strip`；不支持 LLVM `llvm-strip`。
- Bundle 直接写 GNU 参数，不额外设计 Rust Enum 到参数的转换层。
- 第一阶段支持的选项是 `--strip-debug`、`--strip-unneeded`、`--strip-all`；写了
  当前 `strip` 不认识的选项直接报错，不静默忽略，也不自动替换。
- 仓库内随发行版提供的 Bundle 使用上面的安全默认组合。用户在自己的 Bundle 里怎么
  填由用户负责，Core 只负责按字段执行和检查工具是否接受参数。

## 4. CLI

CLI 只覆盖两个范围的 `enabled`，不允许指定底层 GNU Strip 参数。

| 参数 | 作用范围 |
| --- | --- |
| `--strip` / `--no-strip` | Product、Builtin Extensions、External Extensions |
| `--strip-build-environment` / `--no-strip-build-environment` | Dep、phprt 管理的 Tool |

- `install`、`update`、`plan` 接受这两组参数。
- `add`、`remove` 不接受 Strip 参数；它们使用安装实例 `state.json` 里保存的策略。
- `plan` 只预览，不写 state。
- 两组开关相互独立；帮助文本必须写明各自作用范围，不能只写“启用/禁用 Strip”。

## 5. state.json：保存安装实例的有效策略

### 5.1 结构

`ProjectState` 新增一个顶层字段 `strip`，不要放进已有的 `build` 字段；现有
`build` 已经用于 OCI 构建环境（`BuildState`）。

```json
{
  "strip": {
    "product": {
      "enabled": true,
      "strip_executable": "--strip-unneeded",
      "strip_shared_library": "--strip-unneeded",
      "strip_static_library": "--strip-debug"
    },
    "build_environment": {
      "enabled": true,
      "strip_executable": "--strip-unneeded",
      "strip_shared_library": "--strip-unneeded",
      "strip_static_library": "--strip-debug"
    }
  }
}
```

实际文件仍是 `.phprt/<安装目标>-<系列>/state.json`。字段名和序列化方式按现有
State 模型实现，旧 State 没有 `strip` 时按两个范围都关闭处理。

### 5.2 写入与读取

首次安装：

- Product Strip：Product Bundle 的 `[build.strip]`，被 CLI 覆盖后得到有效值。
- Build Environment Strip：Platform Bundle 的 `[build_environment.strip]`，被 CLI
  覆盖后得到有效值。
- 构建成功后把两个有效策略写入 `state.json`；构建失败不写。

后续操作：

- `install` / `update` / `add` / `remove` 优先读取该实例 `state.json` 的 `strip`。
- 后续命令没有传 Strip 参数时，不重新读取 Bundle 默认值。
- Bundle 后续变化不静默改变已经安装实例的 Strip 策略。
- `install --reset` 按当前 Bundle 和 CLI 重新解析，成功后覆盖 `state.json`。
- `install --reinstall` 保留 state 里的 Strip 策略；CLI 显式传入时按 CLI 覆盖。
- `plan` 不写 state；有 state 时用 state 策略，CLI 显式值只用于本次预览。

显式覆盖：

- 后续 `install` / `update` 显式传入 Strip 参数时，视为对该安装实例策略的修改，
  构建成功后更新 `state.json`。
- 不允许同一个安装实例因为不同命令是否传参而形成隐式、不可追踪的策略差异。

## 6. 产物记录与构建身份

State 记录安装实例当前采用的策略；构建记录记录单个产物实际使用的策略和工具。
两者职责不同，不能互相替代。

### 6.1 Dep：`build.json`

`<opt>/<包名>-<版本>-<8 位 build_id>/build.json` 增加 `strip` 段：

```json
{
  "strip": {
    "enabled": true,
    "strip_executable": "--strip-unneeded",
    "strip_shared_library": "--strip-unneeded",
    "strip_static_library": "--strip-debug",
    "tool": "strip",
    "version": "GNU strip 2.45"
  }
}
```

- 未启用时也写 `"enabled": false`，明确记录没有执行 Strip；不写参数和工具版本。
- 启用时记录实际参数、工具名和版本。
- `build.json` 的 sha256 就是 `build_id`，因此策略或工具版本变化会自然产生新的
  opt 条目；旧条目不会被错误复用。
- 升级到带 Strip 的版本后，旧 `build.json` 没有 `strip` 段，会因此产生一次重编；
  这是把策略显式化并纳入构建身份的代价，接受这一点。

### 6.2 Tool：`.phprt-sig`

Tool 没有 `build.json`，使用工作目录里的 `.phprt-sig` / tool signature。启用
Build Environment Strip 时，把 `strip` 策略、工具名和版本写进 tool signature；
关闭时写 `strip=off`。策略变化只重编实际使用该 Tool 的节点。

### 6.3 Product 和 Extension：`.phprt-sig` 与 marker

Product 和 Extension 也没有 `build.json`：

- Product 节点和组件节点把 Product Strip 策略、工具名和版本写进 `.phprt-sig`。
- 产品 marker 的 `inputs` 纳入 Product Strip 策略摘要，保证 `install` / `update`
  的“已装好”判断能感知策略变化。
- Extension 继承 Product Strip，并把实际策略写进自己的 `.phprt-sig`。
- 关闭时同样记录 `strip=off`，避免“没有字段”和“显式关闭”混淆。

### 6.4 记录原则

- 构建记录记录实际执行情况，不只记录 Bundle 声明值。
- Strip 未启用时明确记录未执行。
- Strip 已启用时记录实际参数、工具名和版本。
- 工具绝对路径只用于执行，不写入构建身份；身份记录工具名和版本，避免不同宿主路径
  造成无意义重编。

## 7. Core 执行机制

Strip 由 Rust Core 的统一产物处理机制执行，不进入 Recipe Build Flow。

执行流程：

1. 根据构建对象确定策略来源：Dep / Tool 用 Build Environment Strip；Product /
   Extension 用 Product Strip。
2. 读取有效策略。
3. 判断 `enabled`。
4. 扫描目标安装前缀，识别最终产物类型。
5. 按类型选择参数。
6. 定位 GNU `strip`，获取版本，检查参数兼容性。
7. 执行 Strip。
8. 验证执行结果。
9. 把实际策略和工具信息写入构建记录。

### 7.1 处理范围

| 对象 | 是否处理 | 说明 |
| --- | --- | --- |
| Dep opt 条目 | 是 | 整个安装前缀 |
| phprt 管理的 Tool | 是 | Tool 安装前缀；系统 Tool 不处理 |
| Product 安装树 | 是 | 产品、fold 组件、standalone 组件、扩展、运行时库、静态库 |
| 构建工作区 / 源码目录 | 否 | 不是最终安装产物 |
| 下载缓存 / `backup-*` | 否 | 不是安装产物 |
| system 依赖 / 系统 Tool | 否 | 宿主机文件不属于本次安装输出 |

### 7.2 执行时机

| 场景 | 位置 |
| --- | --- |
| Dep | 节点全部安装命令成功后、写 `build.json` 和提交 opt 条目前 |
| Tool | Tool 安装成功后、写 `.phprt-sig` 前 |
| Product / Extension | 所有构建命令、`deploy_libs`、`post_install` 完成后，`verify` 和写 marker 前 |
| `add` / `update` | 走同一条产品收尾流程；已 stripped 的文件跳过 |
| OCI 构建 | 在容器内执行，使用容器里的 GNU `strip` |

`deploy_libs` 之后处理，是为了覆盖复制进 `lib/phprt` 并重写过 rpath 的最终文件；
`post_install` 之后处理，是为了覆盖安装后动作写进树的文件。`verify` 看到的是最终
产物。

### 7.3 文件类型判断

只处理目标前缀里的普通文件，不跟随符号链接，按 `(dev, ino)` 对硬链接去重。
按文件内容判断，不按扩展名，也不按所在目录判断。

| 文件事实 | 处理 |
| --- | --- |
| 非 ELF、非 ar 普通文件（脚本、配置、ini、头文件、证书、文本） | 跳过 |
| ELF `ET_EXEC` | 使用 `strip_executable` |
| ELF `ET_DYN` 且带 `PT_INTERP` 或 `DF_1_PIE` | 使用 `strip_executable` |
| ELF `ET_DYN`，没有解释器 / PIE 标记 | 使用 `strip_shared_library` |
| ELF `ET_REL`（`.o`、重定位对象） | 跳过 |
| 非 thin 的 ar 静态库 | 使用 `strip_static_library` |
| thin archive（`!<thin>\n`） | 跳过 |
| 符号链接、目录、设备文件等 | 跳过 |
| 已 stripped 或没有可去除的符号 / 调试段 | 跳过 |

补充规则：

- ELF 必须保留 `.dynsym`、`.dynamic`、`DT_NEEDED` / `DT_SONAME` / `DT_RPATH` /
  `DT_RUNPATH`、`.note.gnu.build-id` 和其他 allocated note。
- 静态库按归档处理，默认 `--strip-debug` 只删调试信息，保留符号表和 LTO 段；
  不能把静态库当成普通 ELF 处理。
- 不处理 LTO 中间产物和 `.o`。
- 不生成 `.gnu_debuglink`，也不创建 debuginfo 目录；phprt 没有独立的 debuginfo 存储。
- 第一版不额外删除 `.comment` 和非 allocated `.note`；以后有实测收益再单独设计。
- 判定为需要处理的文件上执行失败时，带文件路径和 stderr 报错并中止，不能把该节点
  当作成功；跳过的文件不报错。
- 只扫描本次安装前缀，拒绝空路径、`/` 和越出允许前缀的路径。

### 7.4 GNU Strip 定位与兼容性

- 只支持 GNU Binutils `strip`，不支持 LLVM `llvm-strip`。
- 宿主构建使用 PATH 里的 GNU `strip`；OCI 构建使用容器里的 GNU `strip`。
- 执行前读取 `strip --version`，确认是 GNU Binutils，并记录工具名和版本。
- 检查 Bundle 声明的参数是否被当前 `strip` 支持；不支持时明确报错，不静默忽略，
  不自动替换参数。
- 宿主缺 `strip` 时沿用现有缺命令提示机制；容器里按现有包映射自动安装，需要补
  binutils / `strip` 的命令映射。

## 8. 后续 add / remove

### 8.1 add

`add` 不重新读取 Bundle 默认值，直接使用安装实例 `state.json`：

- 新增 Extension 使用 Product Strip。
- 构建过程中新增的 Dep 使用 Build Environment Strip。
- 新增的 phprt 管理 Tool 使用 Build Environment Strip。
- 系统 Tool 不处理。

已有 Dep 被复用时，按 `build.json` 的构建身份判断；Strip 策略或工具版本不一致时
不能直接复用。

### 8.2 remove

`remove` 通常只删除组件，不需要重新执行 Strip。它不能改变安装实例保存的 Strip
策略；如果 remove 过程涉及其他产物的重建或重新安装，仍从 `state.json` 读取策略。

### 8.3 显式修改策略

`add` / `remove` 第一阶段不接受 Strip 参数。要修改已安装实例的策略，使用
`install` / `update` 的显式参数，成功后写回 `state.json`；或者用
`install --reset` 按当前 Bundle 重新解析。

## 9. 不在本次范围

- LLVM `llvm-strip`。
- Recipe 自定义 Strip Step。
- Extension 独立 Strip 配置。
- CLI 指定 GNU Strip 的具体参数。
- Toolchain 统一设计。
- 与 Strip 无关的构建流程重构。
- `.comment` / 非 allocated `.note` 清理。
- debuginfo 包、`.gnu_debuglink`、mini debuginfo。

## 10. 落地改动点

- `src/bundle.rs`：解析 Platform 的 `[build_environment.strip]` 和 Product 的
  `[build.strip]`，两个范围独立。
- `src/state.rs`：新增 `StripPolicy` / `StripState` 和顶层 `strip` 字段，处理旧
  State 缺失字段的迁移。
- `src/main.rs`：两组 CLI 参数；解析有效策略；`install` / `update` 成功后写 state；
  `plan` 只预览。
- 新增 `src/strip.rs`：GNU `strip` 定位、版本和参数检查、前缀扫描、ELF / ar 分类、
  硬链接去重、执行和错误上报。
- `src/build.rs`：Dep / Tool 安装后处理；Product 收尾在 `deploy_libs` 和
  `post_install` 之后、`verify` 之前；把策略写进 `build.json` / `.phprt-sig` /
  marker inputs。
- `src/marker.rs`：产品 marker 的 `inputs` 纳入 Product Strip 策略摘要。
- `packages/images.toml`：容器缺命令映射补充 binutils / `strip`（如现有映射未覆盖）。

## 11. 验收

### 11.1 初次安装

```bash
phprt install php@8.6 --strip --strip-build-environment
```

检查：

- PHP 及组件使用 Product Strip。
- Dep 和 phprt 管理的 Tool 使用 Build Environment Strip。
- 两种策略写入 PHP `state.json`。
- 各产物记录实际执行情况。

### 11.2 关闭 Product Strip

```bash
phprt install php@8.6 --no-strip
```

检查：

- PHP 和扩展不执行 Strip。
- 后续 `add` 继承关闭状态。
- Dep / Tool 仍按 Platform Bundle 的 Build Environment Strip 执行。

### 11.3 后续 add

```bash
phprt add php-redis
```

检查：

- 自动读取 PHP 的 `state.json`。
- Extension 继承 Product Strip。
- 新 Dep / Tool 继承 Build Environment Strip。
- 不重新读取 Bundle 默认值覆盖已有状态。

### 11.4 Bundle 变化

已安装 PHP 后修改 Product Bundle 的 Strip 默认值：

- 已安装实例的 state 不被静默修改。
- 后续 `add` 沿用原策略。
- `install --reset` 才按新 Bundle 重新解析。
- 新安装实例使用新 Bundle 默认值。

### 11.5 构建身份

分别改变：

- `enabled`。
- `strip_executable`。
- `strip_shared_library`。
- `strip_static_library`。
- GNU `strip` 版本。

检查对应的 `build.json` / `.phprt-sig` / marker inputs 是否变化，旧产物是否被正确
拒绝复用。

### 11.6 文件类型与产物

- ELF 可执行文件、PIE、共享库分别命中对应参数。
- 静态库仍保留符号表，能完成静态链接（`libphp.a`、`--static`）。
- 非 ELF、脚本、配置、头文件、证书不处理。
- `.o`、thin archive、符号链接跳过。
- 已 stripped 的文件再次执行收尾时跳过。
- 硬链接只处理一次。
- 处理后的 ELF 保留 `.dynsym`、动态段、SONAME、RPATH 和 `.note.gnu.build-id`。
- FrankenPHP 这类已经 `-w -s` 的产物被识别为已 stripped 并跳过。
- autoconf、cmake、script 三种 Flow 都走同一套收尾。
- OCI 构建使用容器内的 `strip`。

### 11.7 失败与兼容性

- 使用当前 GNU `strip` 不支持的参数：明确报错，不静默跳过，不自动替换。
- `strip` 执行失败：构建不标记成功，不保存未按策略处理的产物。
- 旧 State 没有 `strip` 字段：按两个范围关闭处理，不崩溃。
- `cargo fmt --all`、`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## 12. 文档同步

落地后更新：

- `docs/manual/USER.md`：两组 CLI 参数、Bundle 配置、state 生命周期、`--reset`
  语义和重建行为。
- `docs/design/CONTRACT.md`：Bundle 字段、两个独立范围、Dep `build.json` 字段。
- `docs/design/PRODUCT.md`：Product / Extension 的 `.phprt-sig`、marker inputs、
  安装收尾阶段。
- `docs/design/DESIGN.md`：Strip 执行器模块和安装输出流程。
- `docs/README.md`：把本文从“未实现方案”移到已完成索引或删除。
