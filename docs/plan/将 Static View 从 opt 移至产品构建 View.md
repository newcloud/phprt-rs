# 将 Static View 从 opt 移至产品构建 View

状态：方案，未实现。

## 1. 背景

phprt 已经把依赖构建和产品构建分开：依赖装在共享 `opt` 里，按 `build_id` 寻址，
产品只引用条目。当前实现把静态链接视图也放在 `opt`，和真实条目同级：

```text
.phprt/opt/
├── libzip-4af25fb8/
└── libzip-4af25fb8-static/
```

相关代码：

- `src/build.rs` 的 `DepEntry` 保存真实前缀和 `static_view`，`link_prefix()` 在两者
  之间选择。
- `static_view_path()` 把视图放在真实条目旁边。
- `write_static_view()` 建头文件、pkg-config 和 `.a` 的软链。
- `src/opt.rs` 的 GC 用 `strip_suffix("-static")` 把视图当作条目的附属保留。

这些行为本身是自洽的：GC 有锁、引用判断正确，视图不参与 `build_id`，也不进
`.phprt-deps.json`。本方案不是修 bug，而是把“不可变的依赖实例”和“可重建的产品
构建投影”分开存放，让 `opt` 回到只有真实条目的语义。

代价是视图不再按条目跨产品复用。视图只是一组软链，构建时重建成本低；全局模式下
`opt` 和 build 目录本来就都跨项目共享，移动后共享范围不变。

## 2. 目标布局

```text
.phprt/
├── opt/
│   ├── libzip-4af25fb8/
│   │   ├── build.json
│   │   ├── include/
│   │   └── lib/
│   │       ├── libzip.so
│   │       └── libzip.a
│   └── ...
│
└── build/
    └── build-php@8.5/                  # product_build_root()
        ├── views/
        │   └── static/
        │       └── deps/
        │           ├── libzip-4af25fb8/
        │           │   ├── include -> <opt>/libzip-4af25fb8/include
        │           │   └── lib/
        │           │       └── libzip.a -> <opt>/libzip-4af25fb8/lib/libzip.a
        │           └── ...
        ├── php/php-8.5.13/             # 产品构建树
        └── pkgconfig/                  # pkg-config 包装脚本
```

View 根目录按**产品系列**，不按补丁版本：

- 同一 root 的构建由 `<build-dir>/.lock` 串行（`lock_build_dir()`），不会有两个版本
  同时构建。
- 每个系列只有一棵已安装树；旧补丁重装时改名备份。视图每次构建重新准备。
- 按补丁版本分会在升级后留下没人清理的旧视图，而本方案不新增 View 的 GC。
- 全局模式下 build 目录跨项目共享，按版本也隔离不了不同项目。

路径不要写死，也不要拿 `layout::build_dir_name()` 当完整路径：它只返回配置的目录名
（本地 `.phprt/build`，全局 `~/phprtbuild`，可能是绝对路径）。新增
`layout::product_view_root(product)`，返回 `<product_build_root>/views`，在
`Paths::resolve` 里算好挂到 `Paths` 上；拼路径沿用现有的 `root.join(...)` 语义，
绝对构建目录也能正确解析。

View 内部保留每个依赖独立的前缀，不把所有依赖的头文件、库和 pkg-config 合并成一个
公共目录。这样 `CPPFLAGS`、`LDFLAGS` 和 `PKG_CONFIG_PATH` 仍然分别指向不同依赖前缀，
不会因为文件重名冲突。

## 3. 生成方式

View 由 phprt 的产品构建流程统一准备，不由依赖 recipe 创建。

1. `build::plan` 已经解析出本次产品的完整依赖集合及每个依赖的真实 `DepEntry`。
2. `build::run` 在执行构建步骤之前，根据 `opts.static_link` 和每个依赖的构建形态算出
   本次需要哪些投影，只计算路径和要暴露的 artifacts，不写文件。
3. `build::run` 准备当前产品系列的 View：删掉不属于本次依赖集合的旧条目，补齐缺失的
   软链。
4. 产品及组件构建使用 View 里的对应前缀；依赖自己的构建继续用真实前缀。

链接偏好与视图的对应关系：

| 情况 | 依赖形态 | 产品链接时使用 |
| --- | --- | --- |
| 动态构建 | `shared` / `static+shared` | 真实前缀 |
| `--static` + `static+shared` | `static+shared` | 静态视图（只含 `.a`） |
| `--static` + `static` | `static` | 真实前缀（条目本身只有 `.a`） |
| `--static` + 全局只有 `shared` | 实际已退回 `static` | 真实前缀（条目只有 `.a`） |

最后一行是现有规则（`src/main.rs` 的 `dep_preference`、`DEP-STORE.md` §6）：
`--static` 需要 `.a`，全局只配 `shared` 时会把依赖形态退回 `static`，所以不存在
“`--static` 但依赖仍是 `shared`”的组合。

投影内容沿用当前 `write_static_view()` 的文件选择逻辑：

- `include`、`bin`：软链到真实条目。
- `lib/pkgconfig`、`share/pkgconfig`：软链到真实目录。
- `lib/`：只建产物清单里的 `.a` 软链；不暴露 `.so` / `.la`。
- 不复制真实文件。
- 只使用本次已解析的依赖实例和 recipe 声明的 artifacts，不扫描整个 `opt` 推断依赖。

## 4. 修改 build.rs 的职责

### 4.1 DepEntry

`DepEntry` 只表示真实依赖实例：

- `package`
- `version`
- `prefix`
- `build_id`
- `record`

移除 `static_view` 和 `link_prefix()`。

### 4.2 ViewPlan

在 `build::run` 里用 `paths`、`plan.deps` 和 `opts.static_link` 算一份本次构建的
View 规划即可，不必塞进 `DepPlan`：`DepPlan` 的用途是下载前的复用判定，View 只和
执行阶段有关。规划内容至少包括：

- 产品系列的 View 根目录；
- 每个需要投影的依赖名、对应的真实条目和视图路径；
- 每个依赖要暴露的 artifacts。

`build::plan` 不写文件；`build::run` 负责实际生成。

### 4.3 替换现有前缀选择

**产品和组件的 build_env**

当前通过 `link_prefixes` 生成 `CPPFLAGS`、`LDFLAGS`、`PKG_CONFIG_PATH`、
`LD_LIBRARY_PATH`。静态链接时，对需要静态投影的依赖使用 View 前缀；其他依赖仍使用
真实前缀。

**ctx_deps**

`{dep:名字}` 的语义保持不变：产品和组件在静态链接时使用对应的 View 前缀，动态链接
时使用真实前缀。实现上从 View 规划取路径，不再从 `DepEntry` 取。

**pkg-config 包装脚本**

`write_pkgconfig_wrapper()` 当前通过 `entry.link_prefix()` 判断哪些依赖需要追加
`--static`。改成使用本次构建解析出的实际链接前缀。

已实测：`pkg-config --variable=pcfiledir` 返回的是通过 `PKG_CONFIG_PATH` 找到的
软链路径，不是 realpath；所以 `.pc` 仍然来自真实目录时，按 View 前缀匹配的现有
逻辑继续成立。

保留包装脚本的作用和逻辑，不重新设计 pkg-config 处理机制。`.pc` 文件仍然使用真实
依赖提供的元数据；`pkg-config --static` 只补齐静态链接的私有依赖，静态库的选择仍由
View 的 `-L` 路径实现。

### 4.4 依赖自身构建和运行时部署

- 依赖之间互相构建时固定使用真实前缀，不受产品的链接偏好影响。
- `deploy_libs()` 等运行时库整理逻辑继续使用真实依赖前缀，不从 View 部署。
- 产品的 `.phprt-deps.json` 继续只记录真实依赖的 `package`、`version` 和
  `build_id`，不记录 View 路径。

### 4.5 复用提示

复用依赖仍然显示 `✓ 已复用（静态视图）`：View 规划里已经知道每个依赖是否需要投影，
按依赖名判断即可。不要因为改成整次构建统一准备就把提示降级成 `已复用`，这是对用户
可见的输出。

## 5. View 的生命周期

View 是产品构建过程的派生产物。

- 每次执行产品构建时，按当前依赖集合重新准备对应产品系列的 View。
- 只重建当前产品系列的 View 根目录：删掉不属于本次依赖集合的旧条目，不影响其他
  产品系列。
- 动态构建不生成 View；已有的视图可以保留，下一次静态构建会重建。
- 依赖升级、更换 `build_id` 或修改依赖集合后，重新生成 View。
- 删除 View 不影响 `opt`。
- 删除或清理真实依赖时，不需要单独维护 View 的引用关系。

创建和删除 View 在 `build::run` 里进行。生产流程中调用 `build::run` 时已经持有
build 锁，`build::run` 自己持有 opt 锁，沿用现有锁顺序，不与依赖构建、GC 并发修改。

旧版本已经生成在 `opt` 里的 `*-static` 目录不在构建路径里单独删除：新代码不再读取
它们，它们就是普通孤儿，由 `opt gc` 按第 6 节清理。这样只有一套清理机制，避免
“构建发现就删”和“GC 删”重复。

## 6. 修改 opt.rs

- `opt` 里只识别和维护真实依赖实例。
- 删除 GC 里的 `strip_suffix("-static")`，不再为静态视图计算引用关系。
- 旧布局遗留的 `*-static` 目录没有对应的关系记录，会作为孤儿被 `opt gc` 删掉；
  不需要额外代码。
- `.phprt-deps.json` 仍然只用于判断真实依赖是否被产品引用。
- 不新增 View 的 GC 或依赖引用记录机制。

## 7. 文档同步

实现时更新：

- `docs/design/DEP-STORE.md`
  - 目录布局示例：`opt` 只留真实条目，View 放到产品构建根下。
  - §2.1 说明 View 在 build 目录里、按系列组织。
  - §6 改写链接偏好与静态视图的位置。
  - §8 改写 GC：不再保留 `*-static`，遗留视图按孤儿清理。
  - §9 代码触点补上 View 规划。
- `docs/manual/USER.md`
  - `--static` 的说明和静态视图路径（原来写“同目录的 `<条目名>-static`”）。
  - 依赖前缀和构建环境路径的说明。
  - `opt gc` 关于静态视图的描述。
  - 复用提示的说明保持 `已复用（静态视图）` 不变。
- `docs/GLOSSARY.md`
  - 更新“静态链接视图”的定义，不再写 `<条目名>-static`。
- `docs/README.md`
  - 在本方案实现后按约定从 `plan/` 移到 `history/completed/`，并更新索引。

## 8. 本次不修改的内容

1. 不改变 `--static` 的语义。
2. 不改变 `dep_build_type` 和 `static+shared` 的构建行为。
3. 不改变依赖 `build_id` 的计算、构建记录和复用机制。
4. 不改变产品依赖解析、依赖拓扑及依赖共享机制。
5. 不改变 recipe 的 `separate_builds` 声明。
6. 不要求将 libzip 等需要两遍构建的依赖改成一次构建。
7. 不重新设计 pkg-config 包装机制。
8. 不增加 CLI 命令或用户可配置的 View DSL。
9. 不做跨机器或跨项目的 View 共享优化。

本次只调整真实依赖实例与产品构建投影之间的职责和存放位置。

## 9. 需要同步调整的现有测试

- `src/build.rs::static_view_hides_shared_objects`：改成在 View 根下验证，只有 `.a`
  可见，真实条目仍同时保留 `.a` 和 `.so`。
- 删除或改写 `src/build.rs::static_view_is_a_sibling_of_the_flat_entry`，换成
  `layout::product_view_root()` 的路径测试。
- `src/opt.rs` 里保留静态视图的 GC 测试：改成只保留真实依赖实例，并清理遗留的
  `*-static`。
- 新增 `write_pkgconfig_wrapper()` 的测试：`.pc` 在真实前缀、`pcfiledir` 返回
  View 路径时仍追加 `--static`。
- build 环境与 `{dep:名字}` 的路径选择：验证静态和动态构建分别使用正确的前缀。
- 保留现有 `tests/static_plan.rs` 对 `--static` 不改变依赖构建形态的验证，不需要
  为此增加真实 PHP 全量编译测试。
