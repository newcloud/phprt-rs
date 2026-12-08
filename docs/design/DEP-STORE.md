# 依赖共享存储（opt store）

依赖库不再装在产品树里，而是装到一个**按内容寻址、跨产品共享**的 opt 目录，用
`build_id` 标识一次构建；产品只引用它需要的条目，运行时仍然自包含。

## 1. 目标与边界

改动前依赖装在**产品树内部**：

```text
.phprt/<产品>-<补丁>/deps/<包名>-<版本>/   # 头文件 / .a / .so / .pc / *-config
```

它只是构建期缓存：产品运行时靠 `deploy_libs()` 把 `.so` 复制到 `lib/phprt`，
`deps/` 对运行时是冗余的。代价是 php@8.5 和 php@8.6 各编一份 openssl / curl /
zlib，换一个产品就重编一遍。

opt store 和已有的 tool 前缀（`.phprt/build/tools/`）同构：项目级共享、跨产品复用、
签名里记实际工具版本而不是安装路径。

- **共享范围**：同一个 opt 目录内跨产品复用；本地模式默认在项目里，全局模式默认
  `~/phprtopt`。
- **不要求跨机器稳定**：`build_id` 是本地产物引用，换机器工具链不同就是另一个 id；
  跨机器复现靠 `--lock` 的源码版本，不靠 build_id。
- **运行时不依赖 opt**：`deploy_libs()` 仍然把 `.so` 复制进产品的 `lib/phprt`，
  整棵树可移动。

## 2. 目录布局

```text
# 本地模式（项目级）
<root>/.phprt/                        # local_internal_dir
  opt/                                # opt_dir 默认
    .lock                             # 构建排它锁
    libzip-4af25fb8/                  # 条目：<包名>-<build_id 前 8 位>
      build.json                      # 构建记录，build_id = hash(它)
      include/ lib/ lib/pkgconfig/ share/
    zlib-ng-compat-b660c6a1/…
  php-8.5.13/                         # 安装树（每补丁一个）
    lib/phprt/                        # 运行时 .so（从 opt 复制）
    .phprt-deps.json                  # 依赖记录（只写不读）
  php-8.5/state.json                  # 方案 + 版本（不含 build_id）
  build/
    build-php@8.5/
      views/static/deps/libzip-4af25fb8/  # 静态链接视图（按需生成，见第 6 节）
      php/php-8.5.13/
    deps/ tools/
  downloads/

# 全局模式
~/phprtopt/                           # global_opt_dir 默认
  libzip-4af25fb8/build.json …
~/phprtbuild/                         # global_build_dir 默认
  build-php@8.5/views/static/deps/…
<prefix>/                             # --global --prefix 的目标
  .phprt-state.json  .phprt-deps.json
```

配置与 `local_build_dir` / `global_build_dir` 同款（`config::dir_value()` 校验，
本地相对项目根、全局相对 `$HOME`）：

| 配置键 | 默认 | 命令行 |
| --- | --- | --- |
| `opt_dir` | 空 → `<local_internal_dir>/opt`（`.phprt/opt`） | `--opt-dir` |
| `global_opt_dir` | 空 → `~/phprtopt` | `--opt-dir` |

`<包名>` 用 `Target::build_key()`（具体包名优先，如 zlib 槽的
`zlib-ng-compat`）。每个条目是一种构建变体：版本、feature、构建形态、编译器、
依赖闭包或依赖自己声明的工具不同，`build_id` 就不同。版本不写进目录名，它已经在
`build.json` 里并参与 `build_id` 计算；目录名只保留包名和 8 位短 id。产品 profile
的工具不下发到依赖，所以同一个依赖在不同产品下是同一个变体。

### 2.1 源码与构建目录

`<build-dir>`（本地默认 `.phprt/build`，全局 `~/phprtbuild`）按共享范围分开：

```text
<build-dir>/
  deps/src/<包名>/<stem>/      # 依赖源码与就地构建，跨产品共享
  tools/src/<名字>/<stem>/     # 工具源码，跨产品共享
  build-<产品>@<系列>/         # 产品和组件，按系列分开
    views/static/deps/         # 静态链接视图，按系列生成
  .lock                        # 解压 + 编译的排它锁
  logs/  goruntime/
```

- 依赖和工具一样按包共享：同一版本被多个产品使用时只解压一份、只保留一棵源码树。
- 构建身份是 opt 条目的 `build_id`，与源码路径无关：`build.json` 里的 `{build}` 是
  占位符，所以改构建目录不会让已有条目失效。
- 不同 `build_id` 复用同一棵源码树时，按现有 clean 规则清理（autoconf
  `make distclean`，cmake 删自己的构建子目录）；opt 条目完整时根本不进入源码树。
- 解压和编译都会写这棵共享树，所以 `<build-dir>/.lock` 在整个「解压 + 构建」期间持有；
  全局模式下这个目录跨项目共享，锁也跨项目生效。锁顺序固定为 build 锁 → opt 锁。
- 复用判定在下载之前、拿 build 锁之后做，只读、不持 opt 锁；执行前在 opt 锁内复核。
- 产品、组件的源码仍按系列分开（`build-<产品>@<系列>/`）：它们和具体产品绑定，
  共享没有收益。

## 3. build.json 与 build_id

`build_id = sha256(build.json 的字节)`，条目路径
`<opt>/<包名>-<build_id 前 8 位>/`。`build.json` 是 JSON，内容：

```json
{
  "name": "libzip",
  "package": "libzip",
  "version": "1.12.1",
  "version_line": "1.12",
  "url": "https://…/libzip-1.12.1.tar.gz",
  "sha256": "…",
  "build": "host",
  "build_type": "static+shared",
  "compiler": "gcc 15.3.1 triple=x86_64-redhat-linux",
  "tools": [{ "name": "cmake", "version": "3.31", "provider": "host" }],
  "commands": ["cmake -S {build} -B {build}/libzip-build-shared … -DCMAKE_INSTALL_PREFIX={prefix} …"],
  "env": { "CPPFLAGS": "-I{dep:openssl}/include …" },
  "artifacts": ["{prefix}/lib/libzip.so", "{prefix}/lib/libzip.a"],
  "deps": {
    "openssl": { "version": "3.5.10", "build_id": "661f…" }
  }
}
```

规则：

- **递归**：`deps` 里引用依赖自己的 `build_id`，不嵌套整段签名。依赖一变，上层
  `build_id` 必然变。
- **路径规范化**：写记录前把条目自己的前缀、依赖前缀、产品树、源码目录、项目根
  依次替换成 `{prefix}` / `{dep:名字}` / `{tree}` / `{build}` / `{root}`
  （按路径长度从长到短替换）。因此同一个依赖在两个产品、两个项目里得到同一个
  `build_id`。
- **编译器版本进记录**：hybrid（host）构建记 `compiler=`，换编译器必须重编，不能
  假命中；OCI 构建的编译器由镜像摘要（`build=oci:…`）决定，不记宿主探测值。
- **host 工具版本进记录**：`tools` 里 host 工具也带 `version`，store 工具额外带
  `sig`。
- **完整性**：复用前重新读 `build.json`，要求内容逐字相同且
  `sha256(内容) == build_id`，产物也存在；不满足就重建。
- **目录名用短 id**：完整 64 位 `build_id` 由 `build.json` 内容决定，写在
  `.phprt-deps.json` 里；目录只取前 8 位十六进制字符。目录已存在但里面是一份
  属于另一个 `build_id` 的完整记录时，构建报错而不是覆盖。
- **不可变**：条目一旦写成就只读；换任何输入都是另一个 `build_id`、另一个目录。

## 4. 依赖记录文件

`.phprt-deps.json` 放在**安装目标目录**（本地安装树 / 全局 prefix），记录本次构建
用到的 opt 条目：

```json
{
  "zlib": { "package": "zlib-ng-compat", "version": "2.3.3", "build_id": "8b64…" },
  "openssl": { "package": "openssl", "version": "3.5.10", "build_id": "661f…" }
}
```

键是依赖槽（`--dep` / `features` 用的名字），`package` 是实际包名。它只记录本树链接
了哪些条目，供人工排查；不参与复用判定，和 `state.json`、`scheme` 导出无关。
`build_id` 不写进 `state.json`。

## 5. 构建流程

1. 判定（下载之前）：按拓扑顺序先算工具签名，再逐个依赖算 `build_id`，按真实前缀
   调 `opt_entry_ready()`，输出 `DepPlan`（只读，不写 opt）。工具签名要嵌进依赖的
   `build.json`，所以必须先算。依赖的工具要求只来自它自己（`dep()` 注入的
   `make` / `ar` / `ranlib` / `sh` 基线 + recipe 声明的工具），不读产品 profile，
   `build_id` 因此与产品无关。
2. 下载 / 解压：`DepPlan` 里 ready 的依赖不下载、不解压；`--downloads` 不参与判定，
   仍全量下载。
3. 渲染：对不复用的依赖，先用占位前缀
   `<opt>/<包名>-build_id` 渲染一遍命令，规范化后得到 `build.json`；
   算出 `build_id` 后换成真实前缀再渲染一遍要执行的命令。两次渲染只差前缀路径。
4. 复用：`DepPlan` 说 ready、执行前复核仍完整的条目压一条只显示状态的步骤，不执行
   命令。
5. 构建：其余依赖清理该前缀的半成品并编译；构建本身仍用现有的源码目录与
   `.phprt-sig` 机制。
6. 落盘：每条依赖构建成功后立即写它自己的 `build.json`；产品全部成功后写
   `.phprt-deps.json`。产品阶段失败时，已完成的依赖仍可直接复用。
7. 运行时：`deploy_libs()` 从条目真实前缀复制 `.so` 到 `lib/phprt`，再用
   `patchelf` 设 `$ORIGIN`。

静态链接时，`build::run` 在执行步骤之前按本次依赖集合准备产品构建视图
`<build-dir>/build-<产品>@<系列>/views/static/deps/`；依赖升级或集合变化后下一次
构建会删掉不属于本次集合的旧视图。

构建环境和 `{dep:名字}`：动态链接指向 opt 条目的真实前缀；静态链接时，产品和组件用
产品构建视图里的前缀，依赖自身构建仍用真实前缀。产品构建时 pkg-config 的 `--static`
包装脚本按静态依赖前缀匹配，脚本内容在执行前写入。

整个 `build::run` 期间持有 `<opt>/.lock` 的排它锁（`File::lock`），同一份存储上的
两个进程不会同时改同一条目。下载之前的 `build::plan` 不持这把锁（下载可能很久，
不能堵住共享同一存储的其他安装）；进入执行前在锁内复核一次 `opt_entry_ready()`：
期间被别的进程建好就直接复用，判定说完整、现在被删则报错，不降级重编。

## 6. 构建形态与链接偏好

`build_type`（`shared` / `static` / `static+shared`）描述**条目产出哪些产物**；
`--static` 是**产品链接时用 `.so` 还是 `.a`**。两者正交：

| 轴 | 取值 | 决定什么 | 进不进 build_id |
| --- | --- | --- | --- |
| 构建形态 `dep_build_type` | shared / static / static+shared | 产出 `.so` / `.a` / 两者 | 进 |
| 链接偏好 `--static` | 动态 / 静态 | 产品链接选哪种 | 不进 |

- 构建形态只由全局 `dep_build_type` 决定。`--static` 不会把形态改成 `static`，
  所以 `static+shared` 条目能同时服务两种链接，**静态构建不重编依赖**。
- 例外：全局 `dep_build_type = "shared"` 时静态链接没有 `.a`，只能退回 `static`
  形态构建。
- 静态链接时给每个 `static+shared` 条目生成视图：
  `<build-dir>/build-<产品>@<系列>/views/static/deps/<条目名>`。`include` / `bin`
  软链到真实前缀，`lib` 里只放 `.a` 软链，`lib/pkgconfig` 与 `share/pkgconfig`
  软链到真实目录。视图是产品构建的派生物、每次构建重新准备，不进 `build_id`；
  `.so` 不在查找路径里，`-lfoo` 才会命中静态库。
- 依赖之间互相构建时固定用真实前缀（shared 优先），产物不随产品的链接偏好变化，
  `build_id` 才诚实地只由构建形态决定。
- 静态形态强制 `-fPIC`（`add_static_pic`），静态库可以直接链进共享库。
- 只声明一种形态的依赖（如只有 `shared`）按声明走，不报错。

## 7. 与 state / lock / scheme 的边界

| | 源码身份 | 构建身份 |
| --- | --- | --- |
| 是什么 | `package / line / version / features` | `build_id` |
| 谁用它 | `scheme --lock` 导出、跨机器复现**选择** | opt 缓存 key、本地复用**产物** |
| 可移植 | 可移植 | 本地、随环境变 |
| 记录在哪 | `state.deps.*` + lock 导出 | `build.json` + `.phprt-deps.json` |

`--lock` / `scheme --lock` 只锁源码版本（`src/lock.rs` 的 `exact_versions` 导出
`line` + `version`），**永不导出 build_id**。`features` 里可带 `-名字`（显式关闭
bundle 默认值）；它参与求解和 state 记录，但不进 `build_id`，`build_id` 只看实际生效的
feature 集合。

## 8. 回收与并发

- 条目不可变，产品删除时不跟着删；`opt` 只增不减，**不提供自动回收**。
- 旧版本留在 `opt/*-static` 的视图不再读取，也不会自动删除；需要时手工删除。
- 孤儿条目只占磁盘，不影响正确性。需要回收空间时手工删除整个 `opt`（下次构建
  重编依赖）或按目录删；删条目不影响已安装产品的运行，因为运行时 `.so` 已经复制到
  产品树的 `lib/phprt`。
- 并发：opt 存储一把排它锁，构建串行；不做条目级细粒度锁。解压和编译另外持有
  `<build-dir>/.lock`（见 2.1），两者顺序固定。

## 9. 代码触点

| 文件 | 内容 |
| --- | --- |
| `src/layout.rs` | `opt_dir()` / `opt_prefix()` / `product_view_root()` / `local_opt_dir_for()` |
| `src/config.rs` | `opt_dir` / `global_opt_dir` |
| `src/main.rs` | `--opt-dir`、构建形态与静态意图的拆分 |
| `src/build.rs` | `DepPlan` / `build::plan()`、`DepEntry`、`Normalizer`、`dep_record()`、`opt_entry_ready()`、`ViewPlan` / `prepare_views()`、`write_dep_relations()`、`deploy_libs()` |
| `crates/download/src/lib.rs` | 复用集合：命中的压缩包不下载，计入 `复用（跳过下载）` |
| `crates/extract/src/lib.rs` | 复用集合（`unpack_display`）：命中不解压，计入 `复用（跳过解压）` |
| `crates/build/src/lib.rs` | `Step.reuse`：只显示状态，不执行命令、不写签名；`run_with(on_done)` 在每步成功后回调，依赖在这里落 `build.json` |
| `src/render.rs` | `Ctx.deps` / `deps_dir`，`{dep:名字}` 指向 opt，预览用 `<build_id>` 占位 |

## 10. 未做的部分

- **plan 预览里的真实 build_id**：`plan --json` 目前用 `<build_id>` 占位，因为预览
  不复现构建环境；真实 id 只在构建时算。
- **原子 staging**：当前直接在前缀里构建，失败的那一条留下半成品（没有
  `build.json` 就不会被复用，下次重建；已完成的依赖不受影响）。真正的 `DESTDIR`
  暂存 + 原子 rename 需要 recipe 配合。
- **跨机器共享 / 二进制缓存**：不做，`build_id` 只在本机有意义。
- **自动回收**：不做。`opt` 只增不减；没有统一的安装 / 卸载 / 所有权模型，不做引用
  计数。需要空间时手工删除条目或整个存储，见第 8 节。
- **gcc wrapper（hermetic）**：宿主 CFLAGS / 环境不参与 `build_id`；要做 hermetic
  构建时再收敛。
