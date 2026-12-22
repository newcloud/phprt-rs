# Strip 安装策略与产物处理

状态：方案，未实现。落地后把行为写进 `docs/manual/USER.md`、`docs/design/CONTRACT.md`、
`docs/design/PRODUCT.md` 和 `docs/design/DESIGN.md`，再把本文移到
`docs/history/completed/`。代码与本文冲突时以代码实际行为为准。

## 1. 目标

给 phprt 增加两个相互独立的 Strip 策略：

1. **Build Environment Strip**：作用于 phprt 管理的 Dep 和 Tool。
2. **Product Strip**：作用于 Product、Builtin Extensions 和 External Extensions。

Strip 不属于 Recipe Build Flow。Recipe 不声明 Strip 字段，不要求 Recipe 自己调用
`strip`。Platform Bundle 提供 Build Environment Strip 的配置，并作为 Product Strip
的默认值；Product Bundle 可以按字段覆盖。CLI 只覆盖两个范围的 `enabled`，Rust Core
根据最终产物类型和实际使用的 Strip 工具选择对应参数并执行。

核心原则：

- **Strip 是安装实例持续采用的构建策略**，不是一次命令的临时动作。
- 两个范围分别配置、分别保存、分别传递，不合并成一个全局开关。
- Platform 向 Product 传播的是默认配置值，不是 Bundle 父子继承关系。
- 不同 Strip 工具使用各自的参数分组，不做参数转换或跨分组回退。
- Strip 会改变产物内容，因此必须进入对应产物的构建身份。

## 2. 两个独立范围（模型 A）

### 2.1 Build Environment Strip

配置位置：Platform Bundle。

```toml
[build_environment.strip]
enabled = true

# GNU Binutils strip
[build_environment.strip.gnu]
strip_executable = "--strip-unneeded"
strip_shared_library = "--strip-unneeded"
strip_static_library = "--strip-debug"
```

说明：

- `build_environment.strip.enabled` 控制基础构建环境是否执行 Strip。
- `gnu` 分组表示 GNU Binutils `strip` 的参数配置；每种工具直接声明自己的实际
  命令行参数，不引入参数抽象。
- 当前只支持 GNU Binutils `strip`，只定义 `gnu` 分组，不支持 LLVM `llvm-strip`。
- 工具类型由 Core 运行时检测，不写死在 Bundle 配置中。

作用范围：

- phprt 自行构建和管理的 Dep。
- phprt 自行构建和管理的 Tool。
- Dep / Tool 安装前缀里的可执行文件、共享库、静态库。

不作用范围：

- 系统已经提供、由 phprt 直接使用的 Tool。
- Product。
- Product 的 Extensions。

Dep 和 Tool 共用同一套 Build Environment Strip 策略，不分别增加配置。

同时，`[build_environment.strip]` 也是 Product Strip 的默认配置来源；Product 没有
声明自己的 Strip 配置时直接使用它，见 §2.3。

### 2.2 Product Strip

配置位置：Product Bundle，使用独立的产品级入口：

```toml
[product_build.strip]
enabled = true

[product_build.strip.gnu]
strip_executable = "--strip-debug"
strip_shared_library = "--strip-debug"
strip_static_library = "--strip-debug"
```

`product_build.strip` 明确表示只影响当前 Product 及其所属组件：

- Product 本身。
- Builtin Extensions。
- 后续由 phprt 管理安装的 External Extensions。
- 安装树里的运行时库（包括 `deploy_libs` 复制进来的 `.so`）和静态库（如
  `libphp.a`）。

不作用范围：

- Dep。
- Tool。
- 系统库。

Product 不声明 `[product_build.strip]` 时，自动使用当前 Platform 的
`[build_environment.strip]` 默认配置。PHP、nginx、GreatSQL 等产品不需要重复声明相同
的 Strip 配置。

Product 声明时按字段覆盖 Platform 默认值：

- Product 未声明的字段继续使用 Platform 默认值。
- Product 声明的字段覆盖 Platform 对应字段。
- Product 的 `enabled` 可以独立覆盖 Platform 的默认启用状态。
- Product 的 `gnu` 分组内字段按字段覆盖 Platform 的 `gnu` 分组。
- Product 覆盖不会反向修改 Platform 配置。
- Product 覆盖不会改变 Dep 和 Tool 的 Build Environment Strip 策略。

Extension 不单独声明 Strip 策略，继承所属 Product 的有效 Product Strip 策略。
Extension 构建过程中使用的 Dep 仍然使用 Build Environment Strip，不继承 Product
Strip。

### 2.3 两个有效策略独立，Product 默认值由 Platform 传播

Build Environment Strip 和 Product Strip 是两个独立的有效策略，分别保存、分别
传递，不能混成一个全局开关。它们的关系是默认值传播：

- Build Environment Strip 的有效值只来自 Platform 的
  `[build_environment.strip]`（以及 CLI 对 `enabled` 的覆盖）。
- Product Strip 的有效值先取 Platform 的 `[build_environment.strip]` 默认值，再用
  Product 的 `[product_build.strip]` 做字段级覆盖，最后用 CLI 对 `enabled` 覆盖。
- 这里的配置传递只是默认值传播，不是 Bundle 继承，不建立 Platform Bundle 与
  Product Bundle 的父子关系。
- Product 的覆盖不会反向影响 Platform，也不会改变 Dep / Tool 的 Strip 策略。

## 3. Bundle 字段

两个配置入口使用相同的结构：一个 `enabled`，以及工具参数分组。当前只有 GNU
Binutils `strip` 的 `gnu` 分组，声明三种产物类型各自的命令行参数：

| 字段 | 含义 | 默认值 |
| --- | --- | --- |
| `enabled` | 是否执行 Strip | `false` |
| `gnu.strip_executable` | 可执行文件使用的参数 | `--strip-unneeded` |
| `gnu.strip_shared_library` | 共享库使用的参数 | `--strip-unneeded` |
| `gnu.strip_static_library` | 静态库使用的参数 | `--strip-debug` |

工具分组：

| 实际使用工具 | 对应配置分组 |
| --- | --- |
| GNU Binutils `strip` | `strip.gnu` |

规则：

- Platform 未写 `[build_environment.strip]` 时，Build Environment Strip 关闭；
  Product 未写 `[product_build.strip]` 时，使用 Platform 的 `[build_environment.strip]`
  默认值。
- 写了表但省略参数时，使用 `gnu` 分组的默认参数。
- 当前只识别并执行 `gnu` 分组；出现未知工具分组时应明确报错，不能静默忽略。
- 参数值是 GNU `strip` 的选项列表，按空白拆成多个参数；不经过 shell，不做变量展开。
- 不引入 Rust Enum 到参数的转换层。
- 当前支持的 GNU 选项是 `--strip-debug`、`--strip-unneeded`、`--strip-all`；
  写了当前 `strip` 不认识的选项直接报错，不静默忽略，也不自动替换。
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
      "tool": "gnu",
      "gnu": {
        "strip_executable": "--strip-debug",
        "strip_shared_library": "--strip-debug",
        "strip_static_library": "--strip-debug"
      }
    },
    "build_environment": {
      "enabled": true,
      "tool": "gnu",
      "gnu": {
        "strip_executable": "--strip-unneeded",
        "strip_shared_library": "--strip-unneeded",
        "strip_static_library": "--strip-debug"
      }
    }
  }
}
```

实际文件仍是 `.phprt/<安装目标>-<系列>/state.json`。字段名和序列化方式按现有
State 模型实现，旧 State 没有 `strip` 时按两个范围都关闭处理。每个范围保存实际选定
的 Strip 工具 `tool`（当前固定为 `gnu`）和对应的参数分组；当前只保存 `gnu` 分组。

### 5.2 写入与读取

首次安装：

- Build Environment Strip：取 Platform Bundle 的
  `[build_environment.strip]`，再用 CLI 的 `enabled` 覆盖。
- Product Strip：先取 Platform Bundle 的 `[build_environment.strip]` 作为默认值，
  再用 Product Bundle 的 `[product_build.strip]` 做字段级覆盖，最后用 CLI 的
  `enabled` 覆盖。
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
    "tool": "gnu"
  }
}
```

- 未启用时也写 `"enabled": false`，明确记录没有执行 Strip；不写参数和工具。
- 启用时记录实际参数和实际 Strip 工具（当前为 `gnu`）。
- `build.json` 的 sha256 就是 `build_id`，因此策略或工具类型变化会自然产生新的
  opt 条目；旧条目不会被错误复用。
- 升级到带 Strip 的版本后，旧 `build.json` 没有 `strip` 段，会因此产生一次重编；
  这是把策略显式化并纳入构建身份的代价，接受这一点。

### 6.2 Tool：`.phprt-sig`

Tool 没有 `build.json`，使用工作目录里的 `.phprt-sig` / tool signature。启用
Build Environment Strip 时，把 `strip` 策略和 Strip 工具类型（当前为 `gnu`）
写进 tool signature；关闭时写 `strip=off`。策略变化只重编实际使用该 Tool 的节点。

### 6.3 Product 和 Extension：`.phprt-sig` 与 marker

Product 和 Extension 也没有 `build.json`：

- Product 节点和组件节点把 Product Strip 策略和 Strip 工具类型（当前为 `gnu`）
  写进 `.phprt-sig`。
- 产品 marker 的 `inputs` 纳入 Product Strip 策略摘要，保证 `install` / `update`
  的“已装好”判断能感知策略变化。
- Extension 继承 Product Strip，并把实际策略写进自己的 `.phprt-sig`。
- 关闭时同样记录 `strip=off`，避免“没有字段”和“显式关闭”混淆。

### 6.4 记录原则

- 构建记录记录实际执行情况，不只记录 Bundle 声明值。
- Strip 未启用时明确记录未执行。
- Strip 已启用时记录实际参数和 Strip 工具类型（当前为 `gnu`）。
- 工具绝对路径只用于执行，不写入构建身份；身份只记录策略和工具类型，避免不同宿主
  路径造成无意义重编。

## 7. Core 执行机制

Strip 由 Rust Core 的统一产物处理机制执行，不进入 Recipe Build Flow。

执行流程：

1. 根据构建对象确定策略来源：Dep / Tool 用 Build Environment Strip；Product /
   Extension 用 Product Strip。
2. 读取有效策略。
3. 判断 `enabled`。
4. 定位实际使用的 Strip 工具，确认工具类型。
5. 按实际工具选择对应配置分组（当前为 `gnu`）。
6. 扫描目标安装前缀，识别最终产物类型。
7. 按文件类型从该工具分组选择参数。
8. 检查参数兼容性，执行 Strip。
9. 验证执行结果。
10. 把实际策略和工具类型写入构建记录。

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

### 7.4 Strip 工具定位、分组与兼容性

- 当前只支持 GNU Binutils `strip`，不支持 LLVM `llvm-strip`。
- 宿主构建使用 PATH 里的 `strip`；OCI 构建使用容器里的 `strip`。
- 执行前读取 `strip --version`，确认是 GNU Binutils，并记录 Strip 工具类型
  （当前为 `gnu`）；不记录工具版本。
- 当前只读取 `strip.gnu` 分组；实际工具不支持或参数不被当前工具支持时明确报错，
  不静默忽略，不自动替换参数。
- 宿主缺 `strip` 时沿用现有缺命令提示机制；容器里按现有包映射自动安装，需要补
  binutils / `strip` 的命令映射。

## 8. 后续 add / remove

### 8.1 add

`add` 不重新读取 Bundle 默认值，直接使用安装实例 `state.json`：

- 新增 Extension 使用 Product Strip。
- 构建过程中新增的 Dep 使用 Build Environment Strip。
- 新增的 phprt 管理 Tool 使用 Build Environment Strip。
- 系统 Tool 不处理。

已有 Dep 被复用时，按 `build.json` 的构建身份判断；Strip 策略或工具类型不一致时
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
  `[product_build.strip]`；两个有效策略独立，Product 按字段覆盖 Platform 默认值；
  工具参数按 `gnu` 分组解析。
- `src/state.rs`：新增按工具分组的 `StripPolicy` / `StripState` 和顶层 `strip`
  字段，处理旧 State 缺失字段的迁移。
- `src/main.rs`：两组 CLI 参数；解析 Build Environment Strip 和 Product Strip
  有效策略；`install` / `update` 成功后写 state；`plan` 只预览。
- 新增 `src/strip.rs`：Strip 工具定位、类型和参数检查、按实际工具选择配置分组、
  前缀扫描、ELF / ar 分类、硬链接去重、执行和错误上报。
- `src/build.rs`：Dep / Tool 安装后处理；Product 收尾在 `deploy_libs` 和
  `post_install` 之后、`verify` 之前；把策略写进 `build.json` / `.phprt-sig` /
  marker inputs。
- `src/marker.rs`：产品 marker 的 `inputs` 纳入 Product Strip 策略摘要。
- `packages/images.toml`：容器缺命令映射补充 binutils / `strip`（如现有映射未覆盖）。

## 11. 验收

### 11.1 初次安装与 Platform 默认传递

Platform Bundle 配置：

```toml
[build_environment.strip]
enabled = true

[build_environment.strip.gnu]
strip_executable = "--strip-unneeded"
strip_shared_library = "--strip-unneeded"
strip_static_library = "--strip-debug"
```

Product Bundle 不声明 `[product_build.strip]`：

- Product 及组件自动使用 Platform 的 Strip 默认配置。
- Dep 和 phprt 管理的 Tool 使用 Build Environment Strip。
- 两种有效策略写入 PHP `state.json`，Product 的 state 中包含从 Platform 传播来的
  `enabled` 和 `gnu` 参数。
- 各产物记录实际执行情况。

### 11.2 Product 覆盖 Platform 默认值

Product Bundle 增加：

```toml
[product_build.strip]
enabled = false

[product_build.strip.gnu]
strip_executable = "--strip-debug"
```

检查：

- Product 及组件不执行 Strip（`enabled` 被 Product 覆盖）。
- Product 未声明的 `strip_shared_library` / `strip_static_library` 继续使用 Platform
  默认值。
- Product 声明的 `strip_executable` 覆盖 Platform 对应字段。
- Platform 配置和 Dep / Tool 的 Build Environment Strip 不被反向修改。
- 新安装实例按覆盖后的有效策略写入 state。

### 11.3 CLI 关闭 Product Strip

```bash
phprt install php@8.6 --no-strip
```

检查：

- PHP 和扩展不执行 Strip。
- 后续 `add` 继承关闭状态。
- Dep / Tool 仍按 Platform Bundle 的 Build Environment Strip 执行。

### 11.4 后续 add

```bash
phprt add php-redis
```

检查：

- 自动读取 PHP 的 `state.json`。
- Extension 继承 Product Strip。
- 新 Dep / Tool 继承 Build Environment Strip。
- 不重新读取 Bundle 默认值覆盖已有状态。

### 11.5 Bundle 变化

已安装 PHP 后修改 Platform 或 Product Bundle 的 Strip 默认值：

- 已安装实例的 state 不被静默修改。
- 后续 `add` 沿用原策略。
- `install --reset` 才按新 Bundle 重新解析。
- 新安装实例使用新 Bundle 默认值。

### 11.6 构建身份

分别改变：

- `enabled`。
- `strip_executable`。
- `strip_shared_library`。
- `strip_static_library`。
- Strip 工具类型（`gnu`）。

检查对应的 `build.json` / `.phprt-sig` / marker inputs 是否变化，旧产物是否被正确
拒绝复用。

### 11.7 文件类型与产物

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

### 11.8 失败与兼容性

- 使用当前 GNU `strip` 不支持的参数：明确报错，不静默跳过，不自动替换。
- 使用未知工具分组：明确报错，不静默忽略。
- 实际工具与配置分组不匹配或分组缺失：明确报错。
- `strip` 执行失败：构建不标记成功，不保存未按策略处理的产物。
- 旧 State 没有 `strip` 字段：按两个范围关闭处理，不崩溃。
- `cargo fmt --all`、`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## 12. 文档同步

落地后更新：

- `docs/manual/USER.md`：两组 CLI 参数、Platform `[build_environment.strip]` 与
  Product `[product_build.strip]` 配置、默认值传播与字段级覆盖、state 生命周期、
  `--reset` 语义和重建行为。
- `docs/design/CONTRACT.md`：Bundle 字段、工具参数分组、两个独立有效策略、
  Dep `build.json` 字段。
- `docs/design/PRODUCT.md`：Product / Extension 的 `.phprt-sig`、marker inputs、
  安装收尾阶段。
- `docs/design/DESIGN.md`：Strip 执行器模块和安装输出流程。
- `docs/README.md`：把本文从“未实现方案”移到已完成索引或删除。
