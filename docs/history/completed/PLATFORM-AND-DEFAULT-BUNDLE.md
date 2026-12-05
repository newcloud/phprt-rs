# phprt 全局 Bundle、产品默认 Bundle 与平台上下文方案 v6

状态：已完成（2026-12-04，未提交）。仅作历史；现行行为见
[CONTRACT.md](../../design/CONTRACT.md) §1 / §3、[FEATURES.md](../../design/FEATURES.md)
§3.2 / §4、[DESIGN.md](../../design/DESIGN.md) §3 / §6、[PRODUCT.md](../../design/PRODUCT.md)
§4.5、[RECIPES.md](../../manual/RECIPES.md) §1–§2、[USER.md](../../manual/USER.md) §3.5
和 [OCI.md](../../manual/OCI.md) §6 / §9。代码与本文冲突时以代码实际行为为准。

> 后续调整：全局层路径统一为 `recipes/bundles/defaults.toml`，三层配置都放在
> `bundles/` 下；本文其余部分保留落地时的 `recipes/defaults.toml` 写法作为历史记录。

本方案基于当前 `newcloud/phprt-rs` 的 `main` 分支调整。当前代码已有产品系列 Bundle（`src/bundle.rs`）、宿主发行版读取（`src/host_commands.rs`）、OCI 命令转发（`src/buildenv.rs`），以及镜像家族配置（`recipes/images.toml`、`src/image_family.rs`）。本方案新增统一的平台上下文和三层 Bundle，同时明确镜像家族配置与平台条件的关系。

## 1. 要解决的问题

当前默认配置只有两个实际层次：

- `recipes/bundles/<product>/<series>.toml`：产品系列默认值。
- 没有真正实现的跨产品全局默认层；现有 Plan 只计划增加 `recipes/defaults.toml`。

这仍然缺少一个重要层次：**同一产品的所有系列共享的产品默认值**。例如 PHP 8.5、8.6 都使用的依赖默认、组件预设和 domain 默认，不应该在每个系列 Bundle 里重复声明。

平台判断也缺少统一入口：

- `host_commands.rs` 读取 `/etc/os-release`，用于包管理器识别和 `ctx["host"]`。
- `image_family.rs` 读取镜像 rootfs 的 `/etc/os-release`，结合包管理器匹配 `recipes/images.toml` 的 `[families.*]`，并按家族设置写入镜像 rootfs。
- Recipe、版本线、Feature 和 Bundle 还没有统一的平台条件解析与匹配机制。
- 当前仓库没有 `build.rs`，也没有 `PlatformContext`。
- OCI 命令由 `buildenv::maybe_forward` 转发到容器内重新执行；平台条件必须根据真正执行 phprt 的容器环境匹配，不能把宿主发行版传入容器。

## 2. 目标与边界

本次建立三层 Bundle 和一份统一的平台上下文：

1. **全局 Bundle**：跨产品共享的默认值。
2. **产品默认 Bundle**：同一产品跨所有系列共享的默认值。
3. **产品系列 Bundle**：特定产品系列的默认值和覆盖项。

Recipe、Bundle 的平台条件统一使用 `cargo-platform` 的 `Platform` / `Cfg`，不自定义条件表达式语法。phprt 负责提供匹配所需的平台事实，并限制各配置作用域允许使用的 cfg 键。`recipes/images.toml` 的镜像家族匹配仍保留自己的配置语义，只复用统一的 OS Release 解析结果；不能把镜像家族设置改造成 Bundle 的平台条件。

本次不做：

- 不做交叉编译；平台上下文中的 TargetPlatform 只承诺 phprt 当前原生执行平台的 CPU / OS 标识，不承诺最终产物的完整 ABI。
- 不做发行版版本范围比较，`distro_version` 只做字符串相等匹配。
- 不新增第二套平台 DSL，不引入新的平台配置文件。
- 不把 `recipes/images.toml` 的 `[families.*]` 搬进 Bundle，也不改变 `apt_sandbox = "root"` 的行为。
- 不改变 State 数据结构，不实现默认 Feature 的 sticky、`--reset` / `--reinstall` 新语义。
- 不修改 `scheme` 的导出内容。
- 不改变现有 OCI 的同架构 Linux 限制。


## 2.1 v4 已确认的决策（实现时不得重新解释）

- 全局 Bundle 严格只包含 `deps` / `dep_features` 及其 `target` 覆盖；不扩展到产品或组件配置。
- 产品默认 Bundle 可选；缺失就是空层。只有文件存在才做额外的跨系列有效配置校验。
- 产品系列通过全量产品 RecipeMeta 发现；不扫描目录推断，也不写手工 `series` 数组。
- 六个合并阶段按 Global base/platform、Product base/platform、Series base/platform 执行；层级优先级永远是 Series > Product > Global。
- `dep_features` 使用两个不同命名空间：全局按具体包名，产品 / 系列按依赖槽；必须通过 Bindings 映射到具体 package。
- `target` 是 TOML 保留 key，不允许落入 domain 兜底。
- `cargo-platform` 使用当前最新稳定兼容版本；本方案生成时依赖声明为 `cargo-platform = "0.3.3"`，由 Cargo.lock 锁定实际解析版本。项目不声明或维护旧 Rust 工具链兼容性，构建使用最新稳定 Rust 工具链。
- OCI 默认组件只在最终执行环境的 `run_body` 初始化；宿主选择镜像和转发阶段不得写入平台相关默认组件。

## 3. Bundle 文件组织：固定为三层

```text
recipes/
├── defaults.toml                       # 跨产品全局默认
└── bundles/
    ├── php/
    │   ├── defaults.toml               # PHP 所有系列共享的产品默认
    │   ├── 8.5.toml                     # PHP 8.5 系列覆盖
    │   └── 8.6.toml                     # PHP 8.6 系列覆盖
    └── nginx/
        ├── defaults.toml               # nginx 所有系列共享的产品默认
        ├── 1.29.toml
        └── 1.30.toml
```

| 层 | 文件 | 是否必需 | 作用 |
|---|---|---:|---|
| 全局 | `recipes/defaults.toml` | 否 | 所有产品共享的默认配置 |
| 产品 | `recipes/bundles/<product>/defaults.toml` | 否 | 当前产品所有系列共享的默认配置 |
| 系列 | `recipes/bundles/<product>/<series>.toml` | 是 | 当前产品系列的默认值和覆盖项 |

缺少全局 Bundle 或产品默认 Bundle 时，分别按空配置处理；不报错、不警告。

产品默认 Bundle 是**可选层**，不是每个产品必须创建的文件：

- `recipes/bundles/<product>/defaults.toml` 不存在：使用空产品默认配置，不扫描或执行该层的跨系列校验。
- 文件存在：必须验证 `product` 与目录名一致，并对该产品全部已发现系列执行跨系列有效配置校验（见 5.5）。
- 不论产品默认文件是否存在，当前正在使用的产品系列 Bundle 仍然必需，并执行正常的系列校验。
- 不得为了“产品默认层可选”而把缺失的系列 Bundle 也视为可选。

解析模型必须按层区分，不能用一个 `product: Option<String>` 的宽松结构接收所有文件：

```rust
struct GlobalBundle {
    deps: ...,                 // 槽名 -> 版本线
    dep_features: ...,         // 包名 -> Feature 集合
    target: ...,
}

struct ProductBundle {
    product: String,
    component_lines: ...,
    features: ...,
    deps: ...,
    dep_features: ...,         // 槽名 -> Feature 集合
    component_presets: ...,
    default_components: ...,
    domain: ...,
    target: ...,
}

struct SeriesBundle { /* 与 ProductBundle 相同 schema，product 必须匹配 */ }
```

实际实现可以复用内部解析函数和字段类型，但每一层必须有独立的顶层字段白名单。这样全局 Bundle 的 `product`、组件或 domain 配置会在解析时被拒绝，而不是先解析进通用结构再靠后续过滤。

不要新增 `bundles/_global.toml`、`src/defaults.rs` 或另一套配置机制。三层配置统一由 `src/bundle.rs` 加载和合并。

## 4. 三层 Bundle 的职责与字段

### 4.1 全局 Bundle：只放跨产品共用的依赖默认

`recipes/defaults.toml` 只允许：

- `[deps]`：依赖槽 -> 默认版本线，值支持 `线` 或 `包@线`。
- `[dep_features]`：具体包名 -> 默认 Feature 列表。
- `[target."<triple>".deps]` / `[target.'cfg(...)'.deps]`。
- `[target."<triple>".dep_features]` / `[target.'cfg(...)'.dep_features]`。

不允许产品身份、组件版本线、产品 Feature、组件预设、默认组件或 domain 配置。

语义：

- 全局 `[deps]` 是候选默认线；只有当前产品依赖图已经需要该槽时才参与选择，不会自动引入依赖。
- 全局 `[dep_features]` 按具体包名索引；只对最终绑定到该包的依赖生效，不会自动引入依赖。
- 未被当前产品使用的全局槽或包不要求进入当前依赖图，但必须在全仓 Recipe 元数据中存在：`deps` 的 key 必须是已知依赖槽；全局 `dep_features` 的 key 必须匹配 `Kind::Dep` 的具体包 Recipe 名称（不是 catalog 段别名，也不是槽名）。Feature 本身在该包进入最终依赖图时校验，不要求当前产品提前加载它。

示例：

```toml
# 跨 PHP、nginx 等产品共享的依赖默认。
[deps]
openssl = "3.5"

# 只对最终使用 libjpeg-turbo 的依赖生效。
[dep_features]
libjpeg-turbo = ["simd"]

# Fedora 环境使用特定的依赖默认。
[target.'cfg(all(target_os = "linux", distro = "fedora"))'.deps]
openssl = "3.5"
```

### 4.2 产品默认 Bundle：当前产品的跨系列默认

路径：`recipes/bundles/<product>/defaults.toml`。

允许字段：

- `product`：必需，必须和目录名一致，用于发现路径配置错误。
- 顶层组件版本线：组件名 -> 默认版本线。
- `features`：产品 Feature 默认集合。
- `[deps]`：依赖槽 -> 默认版本线。
- `[dep_features]`：依赖槽 -> 默认 Feature 集合。
- `[component_presets]`：组件预设。
- `[default_components]`：跨系列通用的默认组件。
- 产品 domain 段，如 `[sapi]`、`[thread_safety]`、`[modules]`。
- `[target...]` 仅可覆盖：`deps`、`dep_features`、`default_components`，以及 domain 模块明确列入白名单的字段（当前为 `sapi.default`、`thread_safety.default`、`modules.default`）。

产品默认 Bundle 只放确实适用于该产品多个系列的默认值。只对部分系列成立的组件线、默认组件、Feature 或 domain 值放在对应系列 Bundle，不要为了减少文件重复而把系列差异塞进产品默认。

产品默认 Bundle 的 `dep_features` 与全局层不同：产品层以依赖槽名为 key，而不是 `Kind::Dep` 包名；key 必须是全仓 Recipe 元数据可识别的依赖槽。系列层使用相同的槽名规则。例：

```toml
[dep_features]
jpeg = ["simd"]
```

这里的 `jpeg` 是逻辑依赖槽，不是具体 Provider 包名。实际应用时必须通过本次 `Bindings` 将 `jpeg` 映射到具体包（例如 `libjpeg-turbo`），再将默认 Feature 施加到该包的 Recipe Feature。映射规则见第 6 节。

完整示例（展示产品默认层的所有主要字段及两种平台覆盖）：

```toml
product = "php"

# PHP 各系列共享的依赖线；系列可按自身兼容范围覆盖。
[deps]
zlib = "zlib-ng-compat@2.3"

# 产品层使用依赖槽作为 key；jpeg 最终可能绑定到 libjpeg-turbo。
[dep_features]
jpeg = ["simd"]

[component_presets]
openssl = { features = ["argon2"] }

# 必须适用于所有继承该 defaults 的 PHP 系列。
[default_components]
openssl = { ref = "component_presets.openssl" }
opcache = {}

[sapi]
default = ["cli"]

[thread_safety]
default = "nts"

# 第一个平台覆盖：Fedora 上增加 libcurl 槽的默认 Feature。
[target.'cfg(all(target_os = "linux", distro = "fedora"))'.dep_features]
libcurl = ["ssl"]

# 第二个平台覆盖：aarch64 上增加一个默认组件。
[target.'cfg(target_arch = "aarch64")'.default_components]
openssl = { mode = "static" }
```

该文件是产品层示例；只有当这些默认经过全部 PHP 系列的最终 EffectiveBundle 校验后，才适合放在这里。示例中的产品依赖和默认组件必须在该产品的每个系列中都存在且兼容；若某项配置只适用于部分系列，就把它留在对应系列 Bundle。两个平台表只展示如何在产品层增加平台差异，不代表所有架构都必须采用这些设置。

### 4.3 产品系列 Bundle：只放系列默认和系列覆盖

路径：`recipes/bundles/<product>/<series>.toml`。

保留现有字段和语义，并允许覆盖产品默认 Bundle：

- `product`：必需，必须与当前产品和文件目录一致。
- 顶层组件版本线。
- `features`。
- `[deps]`、`[dep_features]`。
- `[component_presets]`、`[default_components]`。
- 产品 domain 段。
- `[target...]` 仅可覆盖：`deps`、`dep_features`、`default_components`，以及 domain 模块明确列入白名单的字段（当前为 `sapi.default`、`thread_safety.default`、`modules.default`）。

示例：

```toml
product = "php"

# 仅 PHP 8.5 需要或选择不同的版本线。
swoole = "6.2"

[deps]
libcurl = "8.23"

# 仅对 PHP 8.5 增加的默认组件。
[default_components]
opcache = {}

# 本系列覆盖产品默认的线程模型。
[thread_safety]
default = "nts"
```

系列 Bundle 不必复制产品默认 Bundle 已经提供的字段；只声明本系列的新增项和覆盖项。

### 4.4 `recipes/images.toml` 的镜像家族配置保持独立

当前 `recipes/images.toml` 已有：

```toml
[families.debian]
pm = "apt"
id_like = ["debian", "ubuntu"]
reason = """
rootless 用户命名空间只映射了 uid/gid 0，libcontainer 还会写 setgroups=deny。
apt 默认降权到 _apt(42) / nogroup(65534) 做下载沙箱，这两个 id 在命名空间里
没有映射，setgroups / setegid / seteuid 全部失败，apt-get update 直接报错退出。
把 APT::Sandbox::User 设成 root 后 apt 不再降权，下载和装包才能进行；
容器本身仍是 rootless，命令只在用户命名空间内以 uid 0 运行。
"""
apt_sandbox = "root"
```

这部分**需要纳入本次平台上下文改造，但不需要改成 `[target.'cfg(...)']`**。原因是两者解决的问题不同：

- Bundle / Recipe 的平台条件：判断当前构建环境是否满足某个默认配置或软件能力。
- `images.toml [families.*]`：根据镜像 rootfs 的内容识别镜像家族，并执行针对该镜像的环境适配。

`apt_sandbox = "root"` 是镜像 rootfs 的适配动作，不是 PHP / nginx 的构建目标属性，也不是普通默认值。必须继续由 `image_family::apply` 在实例 rootfs 中写入：

```text
etc/apt/apt.conf.d/99phprt-rootless-sandbox
APT::Sandbox::User "root";
```

当前 Debian/Ubuntu 家族的 `pm`、`id_like`、`reason`、`apt_sandbox` 字段及其匹配语义保持不变：

- `pm` 必须匹配镜像实际包管理器。
- `id_like` 与镜像 `/etc/os-release` 的 `ID` + `ID_LIKE` token 集合求交集；列表为空时只按包管理器匹配。这里沿用 family 原有语义：`ID` 也参与 family 的 id_like 识别。
- 这与 Bundle 的 `distro_like` 不同：`distro_like` 只匹配 `ID_LIKE`，`distro` 只匹配 `ID`。不要为了统一表达式而改变 images.toml 的现有匹配行为。
- 同时命中多个 family 仍然报配置冲突。
- 有实际适配设置时 `reason` 仍然必填。
- `apt_sandbox` 当前仍只允许 `root`。

本次只统一 OS Release 的读取和解析：

- 将当前 `host_commands::parse_os_release` 提升 / 迁移为 `platform::OsRelease::parse(text)` 纯解析函数，并提供 `read_current()`、`read_rootfs(rootfs)` 两个读取入口；字段模型使用 `OsRelease` / `OsEnvironment`。
- `PlatformContext` 从当前进程的 `/etc/os-release` 或 `/usr/lib/os-release` 创建 `OsEnvironment`。
- `image_family::Facts::detect(rootfs)` 使用相同的 `OsRelease::read_rootfs(rootfs)` / 解析函数读取镜像 rootfs，再结合 `phprt_buildimages::detect_pm(rootfs)` 得到的包管理器生成 family 匹配事实。
- `host_commands::Env` 接收当前进程已读取的 `OsEnvironment`（以及需要时的 `OsRelease` 显示字段），不再自己重复读取和解析文件；包管理器识别、PATH fallback、安装命令和 `ctx["host"]` 现有语义保持不变。

注意：`PlatformContext` 描述当前正在运行的 phprt 进程；`image_family::Facts` 描述被检查的镜像 rootfs。二者复用 OS Release 解析器，但不能复用同一个环境实例，也不能把宿主 PlatformContext 直接用于镜像 rootfs。

## 5. 三层合并规则

### 5.1 固定合并顺序

每一层先合并自己的基础配置和当前平台命中的条件表，再进入下一层：

```text
1. 全局 Bundle 基础配置
2. 全局 Bundle 匹配的平台覆盖
3. 产品默认 Bundle 基础配置
4. 产品默认 Bundle 匹配的平台覆盖
5. 产品系列 Bundle 基础配置
6. 产品系列 Bundle 匹配的平台覆盖
7. EffectiveBundle
```

优先级固定为：**系列 > 产品 > 全局**。平台表达式是否更具体，不改变层级优先级。

### 5.2 字段合并

| 字段 | 全局 -> 产品 -> 系列 | 同一层：基础值与平台值 | 同层多个命中平台表 |
|---|---|---|---|
| `deps.<slot>` | 后层覆盖前层 | 平台值覆盖基础值 | 同槽不同值报错 |
| `dep_features` | 按集合合并，保留来源 | 并集 | 并集去重 |
| 顶层组件版本线 | 仅产品、系列；系列覆盖产品 | 不开放平台覆盖 | 不适用 |
| `features` | 产品与系列并集 | 不开放平台覆盖 | 不适用 |
| `component_presets` | 按组件合并；系列字段覆盖产品字段 | 不开放平台覆盖 | 不适用 |
| `default_components` | 按组件和字段合并 | 仅允许显式开放的平台字段覆盖 | `features` / `deps` Feature 并集；`mode` 标量冲突时报错；`ref` 必须相同 |
| `sapi.default` / `modules.default` | 后层整组替换前层列表 | 平台值替换本层基础列表 | 不同列表报错 |
| `thread_safety.default` | 后层覆盖前层 | 平台值覆盖基础值 | 不同值报错 |
| 其他 domain 字段 | 按 domain 模块声明的规则 | 按 domain 模块声明 | 按 domain 模块声明 |

补充规则：

- `deps` 的 key 是依赖槽，值可为 `线` 或 `包@线`；系列值覆盖产品值，产品值覆盖全局值。
- 全局与产品/系列 `dep_features` 的索引方式不同，不能错误地把两张表直接按 key 合并：
  - 全局：具体包名 -> Feature 集合。
  - 产品和系列：依赖槽 -> Feature 集合。
- `component_presets` 按组件名合并：`features` 并集；`deps` 按依赖名合并且 Feature 并集；`mode` 由后层覆盖；`ref` 在 preset 中禁止。
- `default_components` 按组件名合并，但 `ref` 不按普通标量做后层覆盖：当前语法只允许 `ref = "component_presets.<同名组件>"`，同一组件跨层声明时必须指向同一个引用；不同引用报错。`mode` 由后层覆盖；不使用 `ref` 时，inline `features` 并集、`deps` 按依赖名合并且 Feature 并集。
- 若某组件的有效 `default_components` 使用了 `ref`，则该组件在任何层的 `default_components` 声明都不能再提供 inline `features` / `deps`；默认配置从最终合并的 `component_presets.<同名组件>` 取得，允许系列层单独覆盖 `mode`。
- `default_components` 的 `ref` 在三层合并完成后再校验；最终必须指向最终有效配置中的 `component_presets.<同名组件>`，且仍不能与同一项的 `features` / `deps` 同时声明。
- `default_components` 只存在于产品 / 系列层，不存在全局层；因此它的合并是产品 -> 系列两层字段合并。产品默认 Bundle 中的 `default_components` 只应包含所有继承该默认的系列都支持的组件。系列独有的默认组件写入系列 Bundle。
- Domain 不做无条件递归合并。只有 domain 模块明确声明了字段类型和合并规则的字段，才允许出现在平台覆盖表中。当前 `sapi.default` / `modules.default` 作为完整列表由高层替换低层；`thread_safety.default` 作为标量由高层替换低层。
- `default_components` 只提供增加和覆盖，不提供平台条件下的删除操作；产品级默认组件必须适用于该产品所有继承系列，系列专属组件写到系列 Bundle。
- 产品默认 Bundle 是跨系列继承层：未被系列层覆盖的值必须在各系列最终 EffectiveBundle 中有效。加载产品默认 Bundle 时使用全部产品系列的 RecipeMeta 发现并逐系列校验；覆盖后仍不满足某系列的声明必须移到系列 Bundle。
- 不依赖 TOML 声明顺序。

**`default_components` 产品层 -> 系列层最小示例：**

产品默认 Bundle：

```toml
[component_presets]
gd = { features = ["jpeg", "webp"] }

[default_components]
gd = { ref = "component_presets.gd", mode = "shared" }
```

PHP 8.5 系列 Bundle：

```toml
[default_components]
gd = { mode = "static" }
```

最终 `EffectiveBundle`：

```toml
[component_presets]
gd = { features = ["jpeg", "webp"] }

[default_components]
gd = { ref = "component_presets.gd", mode = "static" }
```

也就是说，系列覆盖 `mode`，继承产品层的 `ref`；preset 的 Feature 集合仍来自最终合并后的 `component_presets.gd`。由于当前 `ref` 只能指向同名 preset，跨层 ref 必须一致；如果要给某个系列完全不同的 Feature 集合，应在系列层覆盖 preset，而不是在引用项旁边再写 inline `features` / `deps`。

### 5.3 多个平台条件同时命中

同一层内所有命中的平台表地位相同，不设“triple 比 cfg 优先”或“更具体的 cfg 优先”：

- 明确声明为集合的字段（产品 `features`、`dep_features`、组件 Feature、`default_components` 内的 Feature 集合）去重并集。
- `sapi.default`、`modules.default` 是完整默认选择列表，不是追加集合；同一层多个平台表给出不同列表时报冲突，不做隐式并集。
- 标量值相同则合并为一个值；同一字段出现不同标量值时报错，错误列出字段、冲突值和各自来源表达式。
- 不允许依靠文件顺序决定结果。

非当前平台命中的 `[target...]` 表仍必须完成语法、字段、section、引用和 domain 名称校验；只是不参与当前 EffectiveBundle 的合并。

### 5.4 全局依赖默认的选择优先级

对当前依赖图已经需要的每个槽，按以下顺序确定版本线：

```text
CLI 显式选择
    > State 中已有的显式绑定
    > 产品系列 Bundle
    > 产品默认 Bundle
    > 全局 Bundle
    > Resolver 自动选择
```

全局默认不能引入一个原本不存在的依赖槽。已经有更高优先级来源时，低优先级默认不参与选择。

默认值来源仍应保留在内部结果中，以便错误信息明确指出版本线来自全局、产品还是系列 Bundle。默认线不满足当前产品/组件的兼容约束时，报错并指出来源，不要静默改用另一条线。

### 5.4.1 跨层平台表同时命中时的规则

跨层不因值不同而报冲突，严格按层级覆盖；冲突检查只发生在同一层的多个命中平台表之间。

例如：

```toml
# recipes/defaults.toml
[target.'cfg(target_os = "linux")'.deps]
openssl = "3.0"

# recipes/bundles/php/defaults.toml
[target.'cfg(target_os = "linux")'.deps]
openssl = "3.5"

# recipes/bundles/php/8.5.toml
[target.'cfg(distro = "fedora")'.deps]
openssl = "4.0"
```

结果：

- Fedora Linux：三个条件都命中，系列层最终生效，使用 `openssl = "4.0"`。
- Debian Linux：全局和产品条件命中，产品层覆盖全局，使用 `openssl = "3.5"`。
- 其他不满足 Linux 条件的平台：这些平台表都不参与，按各层基础值和其他匹配条件合并。

上述示例使用当前 `recipes/catalog.toml` 中存在的 OpenSSL 版本线（3.0、3.5、4.0）；产品系列仍必须通过自身 Recipe 的依赖兼容约束。若同一层内两个命中平台表分别给 `openssl = "3.5"` 和 `openssl = "4.0"`，仍按同层标量冲突规则报错；不能用层级覆盖规则掩盖同层冲突。

### 5.5 产品系列发现与产品默认跨系列校验

**唯一发现来源是第一阶段加载出的 `RecipeMeta`，不扫描 Bundle 目录，也不要求维护显式系列列表。**

产品系列由 `recipe::load_meta()` 扫描出的所有产品 RecipeMeta 自动确定。当前 `recipe::product_series()`（`src/recipe.rs`）已存在，但它是「单个 spec 解析成一个系列」的入口（签名 `(metas, catalog, product, spec) -> Result<String>`，按 catalog 归一），不能复用为全系列枚举。新增另一个入口 `recipe::all_product_series()`，与现有函数共存；内部只筛选已加载的 RecipeMeta，不扫描 Bundle 目录：

```rust
pub fn all_product_series(
    metas: &[RecipeMeta],
    product: &str,
) -> Result<Vec<String>>;
```

筛选条件为 `meta.kind == Kind::Product && meta.name == product`，每个非空 `meta.series` 是一个产品系列；结果按 series 字符串排序，并拒绝同一产品出现重复 series metadata。不要在产品 defaults.toml 中增加 `series = [...]`；新增产品系列时，新增产品 Recipe 后会自动进入校验，不需要再修改 defaults.toml。

产品默认文件存在时：

1. 从 `RecipeMeta` 得到该产品全部系列；没有任何系列 metadata 属于配置错误。
2. 对每个已发现系列，加载对应必需的 `bundles/<product>/<series>.toml`。
3. 使用同一份当前 `PlatformContext`，分别合并 Global + Product + 该 Series，生成该系列的 `EffectiveBundle`。
4. 对每个系列的最终有效配置执行只读校验：组件 / 版本线在该系列是否存在且兼容，默认组件是否属于该系列允许的 bundled 组件，产品 Feature / domain / component preset 是否能在该系列解析，依赖默认是否满足该系列产品与默认组件的约束。
5. 只校验当前实际执行平台下命中的 target 配置；本次不做全操作系统矩阵枚举。

跨系列校验检查的是**每个系列最终合并后的配置**，不是孤立地要求产品默认文件里的每个值在所有系列都原样可用。系列层可以覆盖产品层的版本线、依赖线、Feature 集合和 domain 默认；如果覆盖后最终配置对该系列有效，则允许。产品级 `default_components` 没有删除语法，因此产品层新增的默认组件必须在所有继承系列都有效；系列独有默认组件仍写在系列文件。

产品默认文件不存在时，直接使用空产品层；跳过上述额外的产品层跨系列 pass，但当前目标系列仍执行正常的 EffectiveBundle / Resolver 校验。

上述跨系列 pass 只验证当前实际执行环境（当前 PlatformContext）命中的配置，不声称一次加载就验证所有发行版 / 架构组合。某个 `[target...]` 分支只会在对应环境运行时被合并和校验；其他平台的条件表仍完成静态语法、字段白名单和引用形式检查，但其依赖兼容性需在该平台实际执行时验证。不要为了本次方案引入全平台矩阵求解。

实现可以在 RecipeMeta 中补充当前校验所需的声明索引（例如产品 Feature 名称、产品 domain 段名、组件 Feature 名称和 needs 名称）；这些信息优先从 `eval_meta()` 已经取得的 `TARGET` metadata 提取，不为跨系列校验重新执行构建或网络操作。

## 6. 依赖默认 Feature 的来源语义

`EffectiveBundle` 必须保留默认 Feature 的来源，不能只保留去重后的 Feature 名称。

| 来源 | 索引 | 性质 | 不可用时 |
|---|---|---|---|
| 全局 Bundle | 具体包名 | 推荐默认 | warning，并跳过该 Feature |
| 产品默认 Bundle | 依赖槽 | 产品明确要求 | error |
| 产品系列 Bundle | 依赖槽 | 系列明确要求 | error |
| CLI / 用户已有选择 | 按现有选择模型 | 用户明确选择 | error |

映射必须在 `bind.rs` 中显式实现，不能依赖两个 map 的 key 偶然相同。建议固定为以下契约：

```rust
pub enum BundleLayer {
    Global,
    Product,
    Series,
}

pub struct DepFeatureDefault {
    pub feature: String,
    pub source: BundleLayer,
    pub source_file: PathBuf,
}

pub fn resolve_dep_feature_defaults(
    bundle: &EffectiveBundle,
    bindings: &Bindings,
) -> BTreeMap<String, BTreeMap<String, DepFeatureDefault>>;
```

返回值第一层 key 是**具体 package 名**，第二层 key 是 Feature 名；`Bindings.lines` 的 key 是依赖槽，`BoundLine.package` 是实际 Provider 包名。

映射流程固定为：

1. 全局默认：`global.dep_features[package]` 直接落到该 package。
2. 产品默认：遍历 `product.dep_features[slot]`，通过 `bindings.lines[slot].package` 映射到具体 package。
3. 系列默认：同样通过 `bindings.lines[slot].package` 映射到具体 package。
4. 若多个槽映射到同一 package，合并它们的 Feature 集合并保留来源；同名 Feature 只保留优先级最高的 Bundle 来源语义。
5. 没有绑定的槽不应用默认 Feature；已绑定但未进入最终依赖闭包的 package 不会被 Plan 应用。
6. 该函数只负责 Bundle 默认，不接收 CLI / State；CLI / State 中用户明确选择的依赖 Feature 继续沿现有 Selection / ProjectState 路径传递，在 Plan 应用阶段与默认值合并，并具有高于所有 Bundle 层的优先级。

`plan::resolve` 必须接收这个 map（例如增加 `dep_feature_defaults` 参数），在实际访问 `dep:<package>` 节点时才消费该 package 的默认 Feature；因此不使用“所有绑定包”冒充“最终依赖图”。默认 Feature 自身引入的 `needs` 仍由现有依赖闭包流程继续解析。未被最终闭包访问的 package 的默认 Feature 不参与可用性检查，也不产生 warning。

应用规则：

- 只对已绑定且进入最终依赖图的依赖生效，不创建依赖。
- 先根据绑定结果得到 `slot -> package`，再分别应用全局包名默认和产品/系列槽默认。
- 产品默认与系列默认按集合并集；系列重复声明同一 Feature 不产生重复项。产品层和系列层的 Feature 都是“默认启用”，系列层没有隐式关闭产品默认 Feature 的语法；如果某系列不能启用某个产品默认 Feature，该 Feature 不应放在产品默认层。
- 同一 Feature 同时来自全局和产品/系列时，按产品/系列的明确要求处理；不可用时报错。
- 平台支持性、Feature 是否存在及 `requires.commands` 仍由 Recipe 和统一 Feature 可用性流程检查。
- 将当前 `feature_available() -> Result<()>` 调整为能区分“Recipe 配置错误”和“Feature 在当前环境不可用”的结果，例如 `Result<FeatureAvailability>`；Unavailable 必须携带原因，不能只返回普通错误字符串。
- 调用方按来源决定结果：全局默认 Unavailable -> warning 并跳过；产品 / 系列默认 Unavailable -> error；CLI / State 用户明确选择 Unavailable -> error。Recipe 引用不存在的依赖、非法条件等配置错误始终是 error。
- Plan 应用阶段把显式用户选择与 Bundle 默认合并；同一 Feature 多来源时先去重并保留最高优先级来源：显式用户选择 > 系列 > 产品 > 全局；只检查 / 应用一次，按最高优先级来源决定不可用策略。`resolve_dep_feature_defaults()` 本身只处理三种 Bundle 来源，不负责收集 CLI / State。
- 本次不改变现有 State 中依赖 Feature 的持久化、重装和 reset 行为；已有依赖是否重新应用默认值仍按现状处理。

## 7. PlatformContext：统一描述当前实际执行环境

### 7.1 数据模型

新增 `src/platform.rs`，提供只读平台事实和纯 OS Release 解析：

```rust
pub struct PlatformContext {
    pub target: TargetPlatform,
    pub os: OsEnvironment,
}

pub struct TargetPlatform {
    /// phprt 编译时的 target triple；第一版只支持原生构建。
    pub triple: String,
    /// 只包含本方案白名单允许暴露的 cfg 项。
    pub cfgs: Vec<cargo_platform::Cfg>,
}

pub struct OsEnvironment {
    pub id: Option<String>,
    pub version_id: Option<String>,
    pub id_like: Vec<String>,
    /// 只用于 host_commands 的人类可读发行版标签，不参与 cfg 匹配。
    pub name: Option<String>,
    pub pretty_name: Option<String>,
}

/// 从指定 os-release 文本解析出的原始发行版事实。
pub struct OsRelease {
    pub id: Option<String>,
    pub version_id: Option<String>,
    pub id_like: Vec<String>,
    // NAME / PRETTY_NAME 等显示字段按需保留，不参与 cfg 匹配。
}
```

职责边界：

- `TargetPlatform` 描述 phprt 编译目标及本方案允许使用的原生 CPU / OS cfg。**它不承诺描述最终产物的完整 ABI。**
- `OsEnvironment` 描述当前 phprt 进程所在 rootfs 的发行版事实。
- `OsRelease` 是纯解析数据，可从当前系统文件或指定镜像 rootfs 文件创建。建议读取接口返回 `Result<Option<OsRelease>>`：两个候选文件都不存在时为 `Ok(None)`，非 NotFound 的读取错误向上传递。`OsEnvironment` 从 `OsRelease` 提取 ID / VERSION_ID / ID_LIKE，并保留 `NAME` / `PRETTY_NAME` 供现有宿主提示使用。
- `PlatformContext` 只提供事实和统一匹配入口，不决定默认值、不选择版本线、不解释产品 domain。
- Bundle、Recipe、Resolver、Feature 检查共用同一份当前进程 `PlatformContext`。

### 7.2 TargetPlatform 的来源和承诺范围

当前仓库没有 `build.rs`。新增 `build.rs`，从 Cargo 提供的 `TARGET` 和 `CARGO_CFG_TARGET_*` 读取 phprt 编译目标，生成运行时可用的 triple 与 cfg 列表。

第一版从 Cargo 环境变量生成以下稳定且本方案确实需要的键（`target_family` 按 Cargo 提供的每个 family token 分别生成）：

- `target_arch`
- `target_os`
- `target_family`
- `target_pointer_width`
- `target_endian`
- `unix` / `windows`

不开放 `target_env`、`target_vendor`、`target_feature`、`target_abi` 等容易被误解为最终软件工具链 / ABI 能力的键。也不开放 `debug_assertions`、`test`、`feature`、`proc_macro`、`panic`、`target_has_atomic` 等 phprt 自身的开发或编译状态。

第一版不支持交叉编译；phprt 的编译 triple 用作当前原生构建平台的架构 / OS 标识。OCI 仍受现有同架构 Linux 限制，容器改变 `OsEnvironment`，不改变本方案定义的原生 CPU / OS 条件。**精确 triple 匹配只表示 phprt 的原生编译 triple，不代表容器内部 C 工具链或最终产物的 ABI 保证。**

如果以后支持交叉编译或可配置目标工具链，必须单独引入明确的 BuildTarget / ToolchainTarget，不能继续把 phprt binary target 当作最终软件目标。

### 7.3 OsEnvironment 的来源

当前进程按顺序读取：

1. `/etc/os-release`
2. 文件不存在时回退 `/usr/lib/os-release`

将标准字段解析为：

- `ID` -> `id`，小写，如 `fedora`、`debian`、`ubuntu`。
- `VERSION_ID` -> `version_id`，按原字符串保存，如 `43`、`12`。
- `ID_LIKE` -> `id_like`，按空白拆分为小写 token，如 `rhel`、`debian`。
- `NAME` / `PRETTY_NAME` -> 显示字段；只供 `host_commands` 保持现有提示名称，不参与 cfg。

`ID_LIKE` 按完整 token 匹配，不使用字符串包含匹配。包管理器类型不能代替发行版身份：`apt` 不等于 Debian/Ubuntu，`dnf` 不等于 Fedora/RHEL。

缺失字段处理：

- `/etc/os-release` 和 `/usr/lib/os-release` 都不存在（均为 NotFound）：当前发行版事实为空；纯 Target Platform 条件仍可使用。若文件存在但因权限或其他 I/O 错误无法读取，直接返回错误，不得静默降级为空环境。
- 表达式引用 `distro` 且没有有效 `ID`：报错，指出无法识别当前发行版。`ID` 是发行版身份条件的基础字段；如果表达式只引用 `distro_version` / `distro_like`，不因 `ID` 缺失额外报错。
- `distro` 的报错与它在表达式中的位置无关：出现在 `not(...)` / `any(...)` / `all(...)` 内部同样报错，不降级为「谓词按 false 参与取反」。
- `VERSION_ID` 缺失或为空：不生成 `distro_version` cfg 项，不报全局错误。该谓词按普通 cfg 语义匹配失败。
- `ID_LIKE` 缺失或为空：不生成任何 `distro_like` cfg 项，不报全局错误。该谓词按普通 cfg 语义匹配失败。
- `distro_version` / `distro_like` 这类可选字段不预扫描强制要求存在；`all` / `any` / `not` 对它们遵循 cfg 布尔语义，缺失谓词为 false，外层 `not(...)` 正常取反。

`VERSION_ID` 第一版只做字符串相等，不支持 `>=` / `<` 或版本范围。

### 7.4 OCI 必须使用容器自己的 OsEnvironment

当前 `main::run` 在正常命令进入 `run_body` 前会调用 `buildenv::maybe_forward`。需要 OCI 构建的命令会在容器内重新执行 `/phprt`。因此：

- 原生执行：在宿主实际执行进程中创建 PlatformContext。
- OCI 转发执行：容器内的 phprt 进程创建自己的 PlatformContext，读取容器 `/etc/os-release`。
- 不从宿主向容器传递发行版 ID，不用宿主 Fedora/Debian 信息匹配容器条件。
- 不因为 `--image` / `--instance` 一概禁止发行版条件；命令在容器内执行时按容器发行版正常匹配。
- `buildenv` 只负责选择 / 准备 OCI 环境和执行位置切换，不创建宿主 PlatformContext 供容器复用。

### 7.5 统一匹配入口

`PlatformContext` 提供统一条件匹配方法，内部把表达式解析为 `cargo_platform::Platform`，使用当前 `TargetPlatform.cfgs` 与 `OsEnvironment` 生成的自定义 cfg 项匹配。

- `[target.<triple>]` 使用 `Platform::Name`，只与 `TargetPlatform.triple` 精确匹配。
- `[target.'cfg(...)']`、Recipe `PLATFORM`、`LINES.platform` 和 `requires.platform` 使用 `Platform::Cfg`。
- 对表达式做 key 白名单校验时递归检查整个 CfgExpr，不允许通过 `not()` 或 `any()` 绕过白名单。
- 缺失的可选 OS 字段不生成对应 Cfg；`not` / `all` / `any` 仍按 cargo-platform 的标准布尔语义计算。

## 8. 平台条件语法与作用域

### 8.1 统一使用 cargo-platform

根 `Cargo.toml` 使用 `cargo-platform = "0.3.3"`（本方案生成时的当前稳定版本）。使用当前稳定 API，不为了维持旧 Rust 工具链而选择旧版本。后续按正常依赖升级流程更新依赖并提交对应 Cargo.lock。

**Rust 工具链策略：** phprt 的开发和发布构建使用最新稳定 Rust 工具链（当前项目容器构建环境已使用 Rust 1.100）。开发者不需要维护旧工具链兼容性，本方案不新增 `rust-version`，也不增加最低 Rust 版本 CI job。Rust 版本是构建工具链要求，不是 phprt 的运行时依赖；`cargo-platform` 作为 Rust crate 会在编译时链接进程序，其 crate 版本可能影响编译结果和依赖图，但不会要求用户运行 phprt 时安装 Rust。

Cargo.toml 写法：

```toml
[dependencies]
cargo-platform = "0.3.3"
```

不要为了该依赖新增 `rust-version`，也不要增加旧 Rust 版本最低兼容 CI job。CI、开发容器和发布构建统一使用最新稳定 Rust 工具链。当前 `.github/workflows/ci.yml` 只在推送 `v*` tag 时打包发版，不运行测试；本方案不新增 CI 测试 job。依赖版本由仓库 Cargo.lock 锁定，本地验收执行 `cargo check --workspace --locked`、`cargo test --workspace --locked` 和 `cargo clippy --workspace --all-targets --locked -- -D warnings`。依赖升级走独立更新流程，升级后运行完整 check/test/clippy 并提交锁文件；不得运行 `cargo update` 自动改写 Cargo.lock。

支持：

- 精确 triple：`x86_64-unknown-linux-gnu`。
- Cargo 风格 cfg：`cfg(target_os = "linux")`、`cfg(all(...))`、`cfg(any(...))`、`cfg(not(...))`。

`cargo-platform` 负责解析和匹配；phprt 负责按作用域检查允许的键名，并构造当前 cfg 值。自定义发行版 cfg 仍然使用同一个表达式语法，不另建 DSL。

### 8.2 条件键白名单

| 使用位置 | 允许的键 |
|---|---|
| Recipe `PLATFORM`、`LINES.<line>.platform`、`Feature.requires.platform` | `target_arch`、`target_os`、`target_family`、`target_pointer_width`、`target_endian`、`unix`、`windows` |
| 全局 Bundle `[target...]` | 上述 Target 键 + `distro`、`distro_version`、`distro_like` |
| 产品默认 Bundle `[target...]` | 同上 |
| 产品系列 Bundle `[target...]` | 同上 |

发行版键：

- `distro = "fedora"`：只匹配 `ID`。
- `distro_version = "43"`：只匹配 `VERSION_ID` 的原字符串。
- `distro_like = "rhel"`：与 `ID_LIKE` 拆分出的 token 匹配，不把 `ID` 混入 `ID_LIKE`。

拒绝 `target_env`、`target_vendor`、`target_feature`、`target_abi`、`test`、`debug_assertions`、`feature`、`proc_macro`、`panic`、`target_has_atomic` 和其他未知键。语法合法但超出当前作用域白名单，也必须报错。

Recipe 的平台声明只描述上游软件 / Feature 的原生目标支持范围，不声明发行版差异。Recipe 仍可通过现有 `ctx["host"]` 读取构建环境信息；发行版默认策略留给 Bundle。

### 8.3 Bundle TOML 示例

```toml
# 精确匹配 phprt 的原生编译 triple
[target."x86_64-unknown-linux-gnu".deps]
openssl = "3.5"

# cfg + distro 自定义键
[target.'cfg(all(target_os = "linux", distro = "fedora"))'.dep_features]
libjpeg-turbo = ["simd"]

# ID_LIKE 中存在 rhel token 时匹配
[target.'cfg(distro_like = "rhel")'.deps]
openssl = "3.5"
```

## 9. Recipe 平台能力与现有 Starlark 声明方式

增加并解析三种 Recipe 平台声明：

| 声明 | 作用范围 |
|---|---|
| 顶层 `PLATFORM` | 整个 Recipe |
| `LINES.<line>.platform` | 指定版本线 |
| `Feature.requires.platform` | 指定 Feature |

沿用当前 Recipe 的 Starlark 字典声明和 `feature()` 构造函数，不增加独立 DSL，不要求新增 `platform()` 构造函数。

示例：

```python
# 整个 recipe 只支持 Linux
PLATFORM = 'cfg(target_os = "linux")'

# 版本线单独声明平台限制；现有 product / deps 字段保持原结构
LINES = {
    "1.0": {
        "platform": 'cfg(target_arch = "x86_64")',
        "product": ["8.5", "8.6"],
        "openssl": ["3.5", "4.0"],
    },
}

TARGET = component(
    name = "demo",
    product = "php",
    modes = {"shared": mode("standalone")},
    features = {
        "simd": feature(
            configure = ["--enable-simd"],
            requires = {
                "product": ["8.5", "8.6"],
                "platform": 'cfg(target_arch = "x86_64")',
            },
        ),
    },
)
```

实际文件中继续使用当前项目既有的 `TARGET = product(...) / component(...) / dep(...) / tool_target(...)` 声明；上例只展示需要新增的 metadata 字段，不要求改写已有 Recipe 主体。

实现要求：

- `recipes/defs.star` 中 `feature()` 的 `requires` 文档增加 `platform` 字段。现有构造函数返回字典，无需为该字段额外设计构造器。
- Rust `Requires` 增加 `platform: Option<String>` 或等价字段；解析后交给 PlatformContext 匹配。
- `eval_meta` / Recipe 第一阶段 metadata 读取顶层 `PLATFORM`，并保存到 `RecipeMeta`。
- `parse_lines` 对 `platform` 特殊处理，不能把它误解析成依赖名；原有 `product` 和依赖线列表语义保持不变。
- `Feature.requires.platform` 随 Feature 定义保留到 `Target.features`。
- 三者只允许第 8.2 节的 Target 键，不允许 distro 键。

检查时机：

- 产品 Recipe 的 `PLATFORM`：加载产品 metadata 后立即检查；不支持时直接报错。
- 组件 / 依赖 Recipe 的 `PLATFORM`：在最终依赖图形成后检查，只检查真正进入最终图的节点；预加载 Recipe 不应触发错误。
- 工具 Recipe 的 `PLATFORM`：工具实际被解析使用时检查。
- `LINES.<line>.platform`：自动选线前先排除不支持的版本线，再进行现有兼容约束求交；CLI / State / Bundle 明确指定了不支持的线时直接报错，不静默换线。
- `Feature.requires.platform`：进入 Feature 可用性检查；用户明确选择不可用 Feature 时给出平台原因，自动默认 Feature 按来源执行 warning / error 规则，`audit` 展示平台不可用原因。

`RecipeMeta` 第一阶段必须带出顶层 `PLATFORM` 和每条 `LINES.platform`，因为当前 `bind::resolve` 选线早于完整 `Registry` 构建。

## 10. EffectiveBundle、State 初始化与 OCI 时序

三层 Bundle 合并为一个 `EffectiveBundle`。Resolver 和后续流程不再分别读取某一层文件。

`EffectiveBundle` 至少包含：

- 产品标识和有效组件版本线。
- 产品 Feature 集合及来源。
- 合并后的依赖槽默认线及其来源（全局 / 产品 / 系列）。
- `dep_features` 必须保留三个独立命名空间，不能把 key 不同的表直接合成一个 map：
  - `global_dep_features: BTreeMap<PackageName, FeatureSet>`；
  - `product_dep_features: BTreeMap<DependencySlot, FeatureSet>`；
  - `series_dep_features: BTreeMap<DependencySlot, FeatureSet>`。
  每个 Feature 项同时保留 `BundleLayer` 和来源文件。
- 合并后的 `component_presets`、`default_components` 和 domain 默认值。

主流程：

```text
main::run
  ├─ 解析 CLI / config / recipes 路径
  ├─ buildenv::maybe_forward
  │    ├─ 准备 OCI image / instance
  │    ├─ 对 instance rootfs 执行 image_family 匹配和 apt_sandbox 等适配
  │    └─ 如需 OCI，在容器内重新执行 phprt
  └─ run_body（只在最终实际执行环境中继续）
       ├─ 创建唯一 PlatformContext
       ├─ 加载 Catalog、RecipeMeta
       ├─ 加载 recipes/defaults.toml（缺失为空）
       ├─ 加载 bundles/<product>/defaults.toml（缺失为空）
       ├─ 加载 bundles/<product>/<series>.toml（必需）
       ├─ 合并当前系列三层，生成 EffectiveBundle
       ├─ 若产品 defaults.toml 存在：按全部产品 RecipeMeta 发现系列，逐系列合并并校验最终 EffectiveBundle
       ├─ 校验当前系列有效 default_components
       ├─ 首次初始化默认组件 State（使用当前系列 EffectiveBundle）
       ├─ bind::resolve（使用 EffectiveBundle + PlatformContext）
       ├─ bind::resolve_dep_feature_defaults（使用 EffectiveBundle + Bindings）
       ├─ recipe::load_targets / Registry（使用同一 PlatformContext）
       ├─ 校验默认组件、domain、Feature
       └─ plan::resolve（消费 dep_feature_defaults，只作用于最终依赖闭包并检查 Recipe 平台能力）
```

### 10.1 默认组件只能在最终执行环境中初始化

当前 `src/buildenv.rs` 的 `seed_default_components` 在 OCI 转发前加载系列 Bundle 并写入 State。三层 Bundle 加入平台条件后，这个时序会产生错误：宿主 Debian 可能先把默认组件写入 State，而真正执行构建的容器是 Fedora，反之亦然。

必须调整：

- 移除 `buildenv::seed_default_components` 的独立 Bundle 加载。`buildenv.rs` 不允许自行创建或合并 EffectiveBundle。
- 当前 `src/buildenv.rs` 至少有两处提前 seed：`BuildimagesCmd::Use` 处理分支，以及 `maybe_forward` 为 OCI 命令准备 State 的分支。两处都必须删除默认组件写入；保留镜像选择、BuildState 记录、rootfs 家族适配和命令转发。
- `buildimages use` 只记录构建环境选择，不负责初始化产品默认组件；如果项目尚未 active，保存后仍保持 `active = false`，`components` 不因平台条件而提前写入。
- `buildenv::maybe_forward` 在宿主准备好 OCI 实例后，不得根据宿主平台条件写入默认组件；如果需要记录 build selection，可以保存 `project.build`，但不得把项目标记为已初始化。
- 目前 `main::run_body` 已有首次方案从 Bundle `default_components` 初始化 State 的逻辑（`seeded_defaults` 分支）。应将这一现有入口改为使用 EffectiveBundle，而不是另造一套初始化流程。
- 第一次真正执行产品命令时，`maybe_forward` 完成后才进入最终执行环境的 `run_body`：在读取当前环境 PlatformContext、加载 EffectiveBundle 后，先使用产品 `RecipeMeta.bundled` 和组件 RecipeMeta 校验有效 `default_components`，再初始化默认组件 State。不能等 Registry 建好后才校验，因为求解流程需要默认组件先进入 selected 集合。
- 原生模式和 OCI 模式同样走 `run_body` 的同一初始化入口。
- 已有 active State 继续以 State 为准；本次不改变已有 State 的 sticky / reset / reinstall 语义。

必须覆盖的场景：宿主 Debian、OCI Fedora，且只有 Fedora 的 `[target]` 条件增加某个默认组件；最终只允许在容器中的 `run_body` 按 Fedora 条件初始化该组件。

### 10.2 镜像家族设置与 Bundle 条件先后关系

OCI 准备阶段先在宿主解包 / 检查镜像 rootfs，按 `images.toml [families.*]` 匹配镜像家族，并将 `apt_sandbox = "root"` 等配置应用到实例 rootfs；然后启动容器内 phprt。容器内 PlatformContext 再读取容器实际的 `/etc/os-release`，供 Bundle / Recipe cfg 判断。

这两个判断都基于目标镜像的发行版事实，但作用不同：family matcher 决定是否需要修改镜像 rootfs；PlatformContext 决定当前产品默认配置和 Recipe 能力。不得用 family 名称替代 `distro` cfg，也不得用 Bundle 平台条件替代 `apt_sandbox` 适配。

`buildenv::seed_default_components` 或其他默认组件初始化逻辑必须使用同一个 `EffectiveBundle`，不能内部重新加载某一层 Bundle。

## 11. 先完成 build.rs 最小原型，再进行模块接入

当前仓库没有 `build.rs`。不要直接在所有模块里并行实现平台条件；先用一个很小的原型确认 Cargo 构建信息能稳定生成运行时需要的数据结构。

原型要求：

1. 新增根目录 `build.rs`，读取 `TARGET`、`CARGO_CFG_TARGET_ARCH`、`CARGO_CFG_TARGET_OS`、`CARGO_CFG_TARGET_FAMILY`、`CARGO_CFG_TARGET_POINTER_WIDTH`、`CARGO_CFG_TARGET_ENDIAN`、`CARGO_CFG_UNIX`、`CARGO_CFG_WINDOWS`。
2. 仅保留第 7.2 节白名单字段；不导出 `target_env`、`target_vendor` 或开发构建 cfg。
3. 通过 `OUT_DIR/phprt_target.rs` 输出简单 Rust 常量，例如 `TARGET_TRIPLE: &str` 和 `TARGET_CFGS: &[(&str, Option<&str>)]`；`None` 表示 `Cfg::Name`，`Some(value)` 表示 `Cfg::KeyPair`。字符串必须正确转义，family 按逗号 / token 拆分。
4. `src/platform.rs` 使用 `include!(concat!(env!("OUT_DIR"), "/phprt_target.rs"))` 或等价方式将生成结果转为正式 `TargetPlatform`。build.rs 不负责解析 cfg 表达式，也不读取 OS Release；对读取的 Cargo 环境变量声明 `cargo:rerun-if-env-changed`。
5. 用测试确认 triple、每个键值 cfg、unix/windows name cfg 与生成文件一致；确认 build script 不读取运行时 `/etc/os-release`。
6. 原型通过 `cargo check` 后，再实现 OsEnvironment / cfg matcher 和 Bundle 接入；不得把 Cargo build script 的输出与运行时探测混成同一职责。

## 12. 代码改造范围

| 文件 | 改造要求 |
|---|---|
| `Cargo.toml` / `Cargo.lock` | 增加 `cargo-platform = "0.3.3"`（本方案生成时当前稳定版本）并更新锁文件；本地验收用 `--locked` 校验锁文件，不执行 `cargo update`；不新增 `rust-version` 或旧 Rust 兼容 CI；构建环境使用最新稳定 Rust |
| `build.rs` | 新增；第一步先完成最小原型，从 Cargo 提供的 `TARGET` / `CARGO_CFG_TARGET_*` 生成 `OUT_DIR/phprt_target.rs`，输出 triple 和白名单 cfg 常量；`src/platform.rs` 通过 `include!` 构建 `TargetPlatform`。确认生成结构与运行时结构一致后再接入 Bundle / Recipe |
| `src/main.rs` | 注册 `mod platform`；在 `maybe_forward` 之后创建/传递 PlatformContext；加载三层 Bundle 并生成 EffectiveBundle |
| `src/platform.rs` | 新增；TargetPlatform、OsRelease / OsEnvironment / PlatformContext、OS Release 统一解析、cfg 解析/匹配、作用域白名单及错误信息 |
| `src/bundle.rs` | 支持全局/产品/系列三种 Bundle 层；把 `target` 作为保留 key 显式解析（禁止 domain 兜底）；解析 target 表；执行三层合并；生成 EffectiveBundle；合并后校验引用；从 RecipeMeta 自动发现全部产品系列并校验产品默认的每个系列最终配置 |
| `src/host_commands.rs` | 将 `Env::load` 改为接收当前 `OsEnvironment`（例如 `Env::load(recipes, &platform.os)`）；保留 Pm 检测、PATH fallback、包名映射和现有 `ctx["host"]` 行为，不再独立读取一份发行版信息 |
| `src/image_family.rs` | Facts 从指定镜像 rootfs 读取共享 OsRelease 解析结果，再结合 `detect_pm` 匹配现有 `[families.*]`；保留 family 匹配、reason、apt_sandbox 与 apply 行为 |
| `recipes/images.toml` | `[families.*]` 结构和 `apt_sandbox = "root"` 保持；更新注释，说明它是镜像 rootfs 适配规则，不是 Bundle 平台表达式 |
| `recipes/defs.star` | 更新 `feature()` 的 `requires.platform` 说明；不增加平台 DSL 构造器 |
| `src/recipe.rs` | `RecipeMeta` / `LineMeta` 保存 Recipe 与版本线平台声明；Feature 保存 `requires.platform`；`feature_available` 改为返回带原因的 Available / Unavailable 结果；`load_targets` 使用传入的平台上下文 |
| `src/bind.rs` | 输入改为 EffectiveBundle；版本线平台过滤；显式绑定与三层默认按既定优先级处理；实现 `resolve_dep_feature_defaults(bundle, bindings)`，把产品 / 系列的槽名 Feature 默认映射到 `BoundLine.package`，并保留来源 |
| `src/plan.rs` | 接收 `dep_feature_defaults`，只在依赖闭包实际访问 package 节点时应用来源化默认 Feature；同时对最终依赖图中的产品、组件、依赖和工具检查 Recipe 平台能力 |
| `src/audit.rs` | Feature 可用性使用统一平台匹配器，并展示平台不可用原因 |
| `src/buildenv.rs` | 保留 OCI 镜像家族探测和 rootfs apply；删除 `BuildimagesCmd::Use` 和 `maybe_forward` 中两处转发 / 选择环境前的 `seed_default_components`；只保存 build 选择，不提前把 State 设为 active；默认组件由最终执行环境的 `main::run_body` 根据 EffectiveBundle 初始化 |

不要新增另一套全局 defaults 模块；不要让 `bundle.rs`、`bind.rs`、`recipe.rs` 各自读取 `/etc/os-release` 或自行判断平台。

### 12.1 代码层面的明确匹配点（实施时逐项落实）

以下不是新的设计，而是把当前代码结构与本方案承诺逐项对齐。实现时不得只完成数据结构而遗漏现有调用路径。

| 项目 | 当前代码状态 / 位置 | 必须实现的行为 | 实施要求 |
|---|---|---|---|
| `target` 显式解析 | `src/bundle.rs` 当前没有专门 `target` 分支，未知 table 会进入 domain fallback | `target` 是保留 key，不能成为 domain | 在顶层 key 分派中增加独立 `target` 分支，位置必须在 domain fallback 之前；收集并解析 `[target.*]` 表，再进入统一合并流程 |
| 全局 `dep_features` 包名校验 | 当前 `Bundle::load` 对 key 的校验偏向已知依赖槽，未区分全局包名与产品/系列槽名 | Global key 是 `Kind::Dep` 的具体 Provider package；Product/Series key 是依赖 slot | Global 解析时对照 Catalog / RecipeMeta 中 `Kind::Dep` 的 Provider 名校验；Product/Series 继续按 slot 校验；错误指出来源文件与 key |
| 产品默认层可选与跨系列校验 | `seed_default_components` 当前在 `maybe_forward` 调用；`main.rs` 有 `default_components` 合法性检查 | 产品 defaults 缺失为空层；存在时必须验证该产品全部已发现系列的最终 EffectiveBundle | 加载时 NotFound 才按空层；文件存在时调用 `recipe::all_product_series()`（新增；现有 `product_series` 是单 spec 解析入口，不复用），对每个系列合并 Global + Product + Series 并校验；当前系列正常校验始终执行 |
| `dep_features` 显式映射 | `src/bind.rs` 当前没有 `resolve_dep_feature_defaults` | Global package key 与 Product/Series slot key 最终统一映射为 package key | 新增第 6 节所定义的 `bind::resolve_dep_feature_defaults(bundle, bindings)`；`plan::resolve` 仅在实际访问 `dep:<package>` 节点时消费结果 |
| cfg 白名单递归校验 | `cargo-platform` 负责语法解析，但不替 phprt 决定每个作用域允许哪些 key | 每个 cfg 节点都必须受作用域白名单约束 | 在 target 表解析阶段递归遍历 `Cfg::All` / `Cfg::Any` / `Cfg::Not` / `Cfg::Value`；逐个检查 key，禁止通过 `not` / `any` / `all` 嵌套绕过白名单 |
| `distro` 条件的 ID 前置检查 | 当前 `host_commands.rs` 读取 OS Release 并把 ID 放入 Env，没有统一 distro 条件校验 | 只有表达式实际引用 `distro` 时才要求有效 ID；缺失时报告“无法识别当前发行版” | 在 `PlatformContext::check_distro` 或 target 条件匹配入口检查 `OsEnvironment.id`；不要因普通 target 条件或 `distro_version` / `distro_like` 的可选字段缺失而误报 |
| OCI 默认组件 State 时序 | `seed_default_components` 当前在 `maybe_forward` 与 `BuildimagesCmd::Use` 路径被调用 | 只能在最终执行环境的 `run_body` 基于 EffectiveBundle 初始化 | 删除 `buildenv.rs` 两处提前 seed；`maybe_forward` 只负责 OCI 准备、rootfs family 适配和转发，不写默认组件、不提前将 State 标记为 active |
| 统一平台诊断 | 现有错误可能沿用各模块旧格式 | false、缺失 distro ID、表达式语法错误 / 未知 key 使用第 13 节模板 | 在 `src/platform.rs` 集中构造诊断上下文；`src/audit.rs` 展示同一诊断，不在调用点重新拼接不同格式 |

实施顺序建议：先完成 `platform.rs` / `build.rs` 原型与 cfg 白名单校验；再完成 Bundle 的 `target` 独立解析和三层合并；随后实现 Bindings 映射与 Plan 消费；最后迁移 OCI State 初始化入口。这样不会让 Bundle 合并、Feature 映射和 OCI 时序同时依赖尚未稳定的平台接口。

## 13. 解析与错误要求

- 三种 Bundle 文件都必须严格拒绝未知顶层字段、未知 target 子段和未知 target 键。
- 全局 Bundle 不允许出现 `product`、顶层组件线、产品 Feature、`component_presets`、`default_components`、domain 等产品字段。全局 `deps` key 必须是已知依赖槽；全局 `dep_features` key 必须是已知 `Kind::Dep` Recipe 包名。产品 / 系列 `dep_features` key 必须是已知依赖槽。
- 可选文件只把 NotFound 视为空配置；权限错误、读取错误、TOML 语法错误和 schema 错误必须原样报错。
- 产品默认和系列 Bundle 的 `product` 必须与目录及当前目标产品一致。
- 所有 target 表都先解析、检查字段和 cfg 白名单，再决定是否匹配；不匹配不代表可以跳过配置错误。
- `target` 是保留字段，必须在 `src/bundle.rs` 的顶层 key 分派中作为独立分支处理，不能被解析为普通产品 domain。
- 当前 `src/bundle.rs` 的解析逻辑对 `product` / `features` / `deps` / `component_presets` / `default_components` 有专门分支，但其他 TOML table 会进入 domain 兜底；因此新增 `target` 分支必须放在 domain 兜底之前。当前代码里的旧字段 `targets` 继续报“已改名为 [sapi]”，不能把 `targets` 与新的 `target` 混为一谈。
- 增加回归测试：合法 `[target.'cfg(...)'.deps]` 进入平台条件解析；`target` 不出现在 `Bundle.domain`；未知 target 内容报 target 专属错误。
- 目标表达式语法错误时，错误包含文件路径和表名。
- 多个平台表冲突时，错误包含冲突字段、各个值及其表达式来源。
- `distro` 条件引用时没有有效 `ID`，报错说明无法识别发行版（无论出现在表达式哪一层，含 `not` / `any` / `all` 内部）；`VERSION_ID` / `ID_LIKE` 缺失按 cfg 项不存在处理，不因可选字段缺失报错。
- `images.toml [families.*]` 的 pm / id_like 冲突仍按 family 配置错误报告；不得把 family 未匹配当成 PlatformContext 的 distro 条件错误。
- 产品/系列默认值引入不存在的组件、依赖槽或 Feature 时，错误指出具体来源文件和字段。

统一诊断格式：

**平台条件为 false：**

```text
component:swoole 不支持当前平台：
  声明：PLATFORM = `cfg(target_os = "macos")`
  当前平台：x86_64-unknown-linux-gnu（target_os=linux，target_arch=x86_64）
  发行版：ID=debian VERSION_ID=13 ID_LIKE=debian
  来源：recipes/components/swoole.star
```

**发行版身份必需但无法识别：**

```text
无法识别当前发行版：`/etc/os-release`（或 `/usr/lib/os-release`）缺失有效 `ID`。
  无法判断平台条件：`distro = "fedora"`
  已检查：/etc/os-release、/usr/lib/os-release
  当前 Target：x86_64-unknown-linux-gnu
  来源：recipes/bundles/php/8.5.toml [target.'cfg(distro = "fedora")']
```

**表达式语法错误或 cfg key 不在白名单：**

```text
recipes/components/swoole.star: PLATFORM 平台表达式不合法：未知 cfg key `target_env`
  表达式：`cfg(target_env = "gnu")`
  当前作用域允许：target_arch、target_os、target_family、target_pointer_width、target_endian、unix、windows
```

`LINES.<line>.platform` 和 `Feature.requires.platform` 诊断沿用相同布局，只替换声明字段名和目标 ID。所有平台诊断必须包括：目标、声明字段、表达式、当前平台事实和来源文件 / Bundle 表名。`VERSION_ID` / `ID_LIKE` 缺失属于可选 cfg 缺失，不生成上述“发行版 ID 无法识别”错误；相应谓词按普通 cfg false 处理。

## 14. 必要验证

只验证本方案引入的行为，不扩展无关测试：

1. **三层继承**：全局 -> 产品 -> 系列的默认线优先级正确；系列可以覆盖产品，产品可以覆盖全局；显式 CLI/State 选择优先于 Bundle。
2. **产品级复用**：同一产品两个系列都继承 `bundles/<product>/defaults.toml`，系列差异只从各自系列文件读取。
3. **Feature 来源**：全局默认不可用是 warning；产品或系列默认不可用是 error；同一 Feature 多来源只应用一次，但保留较强来源语义。
4. **平台匹配**：triple、`cfg(all/any/not)`、Target Platform 键和 distro 自定义键均能匹配；未知键和作用域越界报错。
5. **OCI 环境**：原生执行读取宿主发行版；通过现有转发路径执行时读取容器发行版；不能把宿主 distro 带入容器结果。
6. **Recipe 平台限制**：自动选线过滤不支持的线；显式指定不支持的线报错；未进入最终依赖图的 Recipe 不触发顶层平台错误。
7. **Bundle 校验**：非匹配 target 表仍校验语法和字段；同层多个命中表的集合并集和标量冲突规则正确；`target` 是保留字段，不进入 domain；当前产品 defaults 缺失时按空层处理，不执行该层跨系列 pass。
8. **产品系列发现**：产品默认文件存在时，系列从所有产品 RecipeMeta 自动发现；新增产品 Recipe 系列会自动纳入校验；不依赖 Bundle 目录扫描结果或手工 series 列表；逐系列校验合并后的 EffectiveBundle。
9. **dep_features 映射**：全局包名直接映射；产品 / 系列通过 `Bindings.lines[slot].package` 映射；provider 包、多个槽映射同一 package、未绑定槽和未进入最终依赖图的 package 均按第 6 节规则处理。
10. **default_components 产品 / 系列字段合并**：全局 Bundle 出现该字段必须报错；产品层 preset/ref 存在时，系列层可覆盖 mode；ref 同名 coalesce；inline features/deps 集合并集；ref 与 inline features/deps 冲突时报错。
11. **Rust 工具链与锁文件**：使用最新稳定 Rust 工具链；Cargo.toml 使用 `cargo-platform = "0.3.3"`（本方案生成时当前稳定版本）；本地验收使用 `--locked` 对锁文件校验，不执行 `cargo update`；不新增 rust-version 或旧工具链兼容性 CI（现有 `ci.yml` 仍只在 `v*` tag 打包，不跑测试）。
12. **平台错误消息**：false、发行版 ID 缺失、表达式语法错误 / 未知 key 均符合第 13 节模板。
13. **build.rs 原型**：生成目标平台常量可被 `platform.rs` include 并构造 TargetPlatform；不读取 OS Release。
14. **images.toml 兼容**：现有 `[families.debian]` 仍按 pm + ID / ID_LIKE 匹配；`apt_sandbox = "root"` 仍在实例 rootfs 写入原配置；family matcher 和 PlatformContext 使用同一 OS Release 解析器，但各自读取自己的 rootfs。
15. **OCI 默认组件时序**：宿主 Debian、容器 Fedora 且仅 Fedora target 条件增加默认组件时，`buildimages use` 保存 build 选择后 State 仍保持 `active = false` 且不写入组件；宿主 `maybe_forward` 也不提前 seed；只有容器内 `run_body` 使用 Fedora PlatformContext / EffectiveBundle 初始化该组件。之后同一个项目已有 active State 时继续按 State，不因再次转发而重新 seed。原生模式仍由宿主 `run_body` 初始化。
16. **可选 OS 字段**：VERSION_ID / ID_LIKE 缺失时不报错；对应 cfg 谓词为 false，`not(...)` 按标准 cfg 语义取反；`distro` 引用（含 `not` / `any` / `all` 内部）在 `ID` 缺失时报错而不是取反。

## 15. 风险与实施约束

| 风险 | 可能后果 | 处理要求 |
|---|---|---|
| `cargo-platform` 后续稳定版本更新 | 新版本 API 或依赖变化可能导致编译失败 | 本地验收始终用 Cargo.lock 和 `--locked` 校验；依赖升级通过独立更新流程进行，升级后运行完整 check/test/clippy 并提交锁文件。不要让任何 CI 自动更新锁文件，也不因此退回固定旧版本或维护旧 Rust 工具链 |
| `target` 未被显式解析 | `target` 被当成 domain，造成配置被误解析、忽略或产生无关冲突 | 必须先实现 `bundle.rs` 独立分支，再实现 target 合并；不得先依赖 domain fallback 后补救 |
| 全局与产品/系列 `dep_features` 命名空间混淆 | 默认 Feature 可能不生效，或错误应用到其他 Provider | Global 始终按 package 名；Product/Series 始终按 slot；只在 `resolve_dep_feature_defaults` 中通过 `Bindings.lines[slot].package` 显式映射；Plan 按最终依赖闭包消费 |
| OCI 时序残留提前 seed | 宿主平台条件可能污染容器 State | 删除 `BuildimagesCmd::Use` 和 `maybe_forward` 中全部提前 seed；只允许最终执行环境的 `run_body` 初始化 |
| 产品默认跨系列校验耗时 | 产品系列较多时，加载 defaults 需要逐系列校验 | **不得缩小校验范围**：产品 defaults 文件存在时，必须校验全部已发现系列。可对纯校验结果做缓存，但缓存键必须覆盖配置内容、RecipeMeta / Catalog 版本及当前 PlatformContext；缓存失效后仍须完整校验。不得改成只检查当前系列或 active 系列 |
| 平台错误文案不一致 | 同一类配置错误在不同入口显示不同信息 | 以第 13 节三种模板为基准，由统一平台诊断构造函数生成；`audit.rs` 复用诊断，不自行定义另一套文案 |

性能边界：产品默认层跨系列校验遍历的是该产品全部已发现系列，但每个系列只按当前实际 `PlatformContext` 合并命中的 target 表；不枚举所有发行版 / 架构组合。缓存只能减少重复计算，不能改变“全部系列”这一正确性要求。

## 16. 落地后同步文档

实现完成后再同步现有文档，不在本次 Plan 阶段改设计文档：

- `docs/design/CONTRACT.md`：三层 Bundle 的职责、文件路径和合并顺序。
- `docs/design/FEATURES.md`：默认 Feature 来源、索引方式和 warning/error 规则。
- `docs/design/ADD-RECIPE.md`：Recipe `PLATFORM`、`LINES.platform`、`requires.platform`。
- `docs/design/DESIGN.md`：PlatformContext、实际执行环境检测和加载流程。
- `docs/design/OCI.md` 或现有 OCI 设计文档：镜像 family 匹配、OsRelease 解析复用、apt_sandbox rootfs 适配与容器内平台上下文的边界。
- `docs/manual/OCI.md`：说明 `images.toml [families.*]` 的 rootfs 适配行为和 apt_sandbox 原因。
- `docs/design/PRODUCT.md`：产品默认 Bundle、系列覆盖和 domain 字段合并规则。
- `docs/manual/RECIPES.md`：三层 Bundle 与平台条件的 TOML 示例。
- `docs/manual/USER.md`：平台条件错误和默认值来源说明。

完成后把本 Plan 移到 `docs/history/completed/` 并更新 `docs/README.md` 索引。

## 17. 参考

- `cargo-platform 0.3.3` API：<https://docs.rs/cargo-platform/0.3.3/cargo_platform/>。
- 当前 crates.io 最新稳定版本查询：<https://docs.rs/crate/cargo-platform/latest>。
- Cargo `rust-version` 语义（本方案不新增该字段）：<https://doc.rust-lang.org/cargo/reference/rust-version.html>。
