# 依赖共享存储（opt store）

依赖库不再装在产品树里，而是装到一个**按内容寻址、跨产品共享**的 opt 目录，用
`build_id` 标识一次构建；产品只引用它需要的条目，运行时仍然自包含。

## 1. 目标与边界

改动前依赖装在**产品树内部**：

```text
.phprt/<安装目标>-<补丁>/deps/<包名>-<版本>/   # 头文件 / .a / .so / .pc / *-config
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
    libzip-1.12.1-4af25fb8/           # 条目：<包名>-<版本>-<build_id 前 8 位>
      build.json                      # 构建记录，build_id = hash(它)
      include/ lib/ lib/pkgconfig/ share/
    zlib-ng-compat-2.3.3-b660c6a1/…
  php-8.5.13/                         # 安装树（每补丁一个）
    lib/phprt/                        # 运行时 .so（从 opt 复制）
    share/lua/5.1/                    # 声明了 runtime_dirs 的依赖数据（如 lua-resty）
    .phprt-deps.json                  # 依赖记录（只写不读）
    .phprt-files.json                 # runtime_dirs 部署的目录清单
  php-8.5/state.json                  # 方案 + 版本（不含 build_id）
  build/
    build-php@8.5/
      php/php-8.5.13/
    deps/src/zlib-ng-compat/2.3.3-b660c6a1-<opt8>/
      build-session                   # 依赖工作区会话
      src/                            # 解压后的源码根，构建 cwd 和 {build}
    tools/src/                        # 工具源码（跨产品共享）
    .locks/
      product-php@8.5.lock            # 产品锁
      dep-zlib-ng-compat-2.3.3-b660c6a1.lock  # 依赖锁
    logs/ goruntime/
  downloads/

# 全局模式
~/phprtopt/                           # global_opt_dir 默认
  libzip-1.12.1-4af25fb8/build.json …
~/phprtbuild/                         # global_build_dir 默认
  build-php@8.5/php/php-8.5.13/       # 产品和组件源码
  deps/src/ tools/src/                # 依赖和工具源码
  .locks/ logs/ goruntime/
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
`zlib-ng-compat`）。每个条目是一种构建变体：版本、feature、`variant`
（shared / static；纯数据包为空）、编译器、依赖闭包或依赖自己声明的工具不同，
`build_id` 就不同。目录名保留包名、实际版本和 8 位短 id；版本同时参与
`build_id` 计算。产品 profile 的工具不下发到依赖，所以同一个依赖在不同产品下是同一个变体。

### 2.1 源码与构建目录

`<build-dir>`（本地默认 `.phprt/build`，全局 `~/phprtbuild`）按共享范围分开：

```text
<build-dir>/
  deps/src/<包名>/<stem>-<short8>-<opt8>/   # 依赖工作区，按 build_id + opt 根隔离
    build-session                     # 构建会话
    src/                              # 源码根，configure / make 在这里
  tools/src/<名字>/<stem>/            # 工具源码，跨产品共享
  build-<安装目标>@<系列>/                # 产品和组件，按系列分开
  .locks/                             # product / dep 资源锁
  logs/  goruntime/
```

- 依赖工作区路径由包名、压缩包 stem、`build_id` 前 8 位和 opt 目录短标识 `<opt8>`
  组成；不同 `build_id` 或不同 opt 目录（安装目录）使用不同工作区，不会共用旧源码
  目录或旧对象文件，opt 目录变化时会重新解压到新的工作区编译。源码解压到工作区里的
  `src/`，`build-session` 留在工作区根，位于源码树之外。
- `build.json` 里的 `{build}` 指向工作区的源码根 `<workspace>/src`，所以记录仍然
  与物理位置无关：同一个依赖在两个产品、两个项目里得到同一个 `build_id`；但工作区
  还按 opt 目录区分，不同项目使用不同 opt 目录时不会共用工作区，也不会把产物装到
  旧前缀。
- 同一 `build_id` 的 `failed` / `building` 重试保留工作区：不删除源码和构建目录，
  只清理该 `build_id` 尚未提交的 opt 前缀残留，然后按会话恢复执行；Make / CMake /
  Ninja 等构建系统负责自己的增量判断。
- 如果存在显式的 configure 步骤，且会话记录它成功、生成结果仍在（autoconf 的
  `Makefile`、CMake 的 `CMakeCache.txt`），恢复时跳过 configure；否则重新执行。
- recipe 声明 `rebuild = "fresh"` 时，需要构建该依赖就删除旧工作区、重新初始化
  会话并解压；opt 条目完整时仍然直接复用，不碰工作区。
- 会话缺失/损坏或源码根缺失时按不可复用处理，删除旧工作区后重新准备源码；
  会话里的完整 `build_id` 与本次不一致时报错，不覆盖该工作区。
- 依赖的日志是 `<build-dir>/logs/dep-<name>-<version>[-variant]-<short8>.log`；
  同一 `build_id` 重试追加写入，每次执行前写一条带时间、依赖、`build_id`、状态的
  分隔头，不覆盖以前的失败日志。

## 3. build.json 与 build_id

`build_id = sha256(build.json 的字节)`，条目路径
`<opt>/<包名>-<版本>-<build_id 前 8 位>/`。`build.json` 是 JSON，内容：

```json
{
  "name": "libzip",
  "package": "libzip",
  "version": "1.12.1",
  "version_line": "1.12",
  "url": "https://…/libzip-1.12.1.tar.gz",
  "sha256": "…",
  "build": "host",
  "variant": "shared",
  "compiler": "gcc 15.3.1 triple=x86_64-redhat-linux",
  "tools": [{ "name": "cmake", "version": "3.31", "provider": "host" }],
  "commands": ["cmake -S {build} -B {build}/libzip-build-shared … -DCMAKE_INSTALL_PREFIX={prefix} …"],
  "env": { "CPPFLAGS": "-I{dep:openssl@shared}/include …" },
  "artifacts": ["{prefix}/lib/libzip.so"],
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
  `sha256(内容) == build_id`，产物也存在；不满足就进入工作区恢复。
- **目录名用短 id**：完整 64 位 `build_id` 由 `build.json` 内容决定，写在
  `.phprt-deps.json` 和依赖工作区的 `build-session` 里；目录只取前 8 位十六进制
  字符。opt 目录已存在但里面是一份属于另一个 `build_id` 的完整记录时，构建报错
  而不是覆盖；工作区 `build-session` 的完整 `build_id` 不一致时同样报错不覆盖。
- **不可变**：条目一旦写成就只读；换任何输入都是另一个 `build_id`、另一个目录。

## 4. 依赖记录文件

`.phprt-deps.json` 放在**安装目标目录**（本地安装树 / 全局 prefix），记录本次构建
用到的 opt 条目：

```json
{
  "openssl": {
    "shared": { "package": "openssl", "version": "3.5.10", "build_id": "661f…" }
  },
  "lua-resty-core": {
    "": { "package": "lua-resty-core", "version": "0.1.32", "build_id": "9c31…" }
  }
}
```

键是依赖槽（`--dep` / `features` 用的名字），第二层是变体（`shared` / `static`；
不区分变体的 dep 为空字符串），`package` 是实际包名。它只记录本树链接了哪些条目，
供人工排查；不参与复用判定，和 `state.json`、`scheme` 导出无关。
`build_id` 不写进 `state.json`。

## 5. 构建流程

1. 判定（下载之前）：按拓扑顺序先算工具签名，再逐个依赖算 `build_id`、真实 opt
   前缀和带 `short8` 的工作区/源码根，输出 `DepPlan`（只读，不写 opt、工作区或
   session）。工具签名要嵌进依赖的 `build.json`，所以必须先算。依赖的工具要求只
   来自它自己（`dep()` 注入的 `make` / `ar` / `ranlib` / `sh` 基线 + recipe 声明
   的工具），不读产品 profile，`build_id` 因此与产品无关。
2. 下载：`DepPlan` 里 ready 的依赖不下载压缩包；`--downloads` 不参与判定，仍全量
   下载并在下载结束后停止，不解压、不写工作区、不写 state。
3. 产品 / 组件 / 工具的源码仍统一解压；依赖源码不在这里解压，留到第 5 步。
4. 渲染：对不复用的依赖，先用占位前缀 `<opt>/<包名>-<版本>-build_id` 和占位工作区
   渲染一遍命令，规范化后得到 `build.json`；算出 `build_id` 后换成真实前缀和带
   `short8` 的工作区/源码根再渲染一遍要执行的命令。两次渲染只差路径。
5. 按节点构建：工具和产品位于产品锁内；每个依赖节点独立获取它的 dep 锁：
   - 在锁内重新检查 opt 条目；完整（期间被另一个进程建好）就直接复用，不碰工作区
     和日志；
   - 不完整时先确认短目录名没有属于另一份完整记录，再清理本 `build_id` 的 opt
     前缀残留；
   - 读取工作区 `build-session`：缺失/损坏或源码根损坏时重建工作区并重新解压；
     `extract` 成功且源码根存在时保留源码；`rebuild = "fresh"` 时整工作区重建；
   - 按会话决定从 configure 还是后续命令开始执行；每条命令开始/成功/失败都原子
     更新 session；不写 `.phprt-sig`；
   - 所有命令成功且产物检查通过后写 opt 的 `build.json`，把 session 整体状态改为
     `success`，释放 dep 锁；失败时保留工作区、源码、构建目录和日志，session 记录
     失败步骤，释放 dep 锁。
6. 落盘：每条依赖成功后立即写它自己的 `build.json`；产品全部成功后写
   `.phprt-deps.json`。产品阶段失败时，已完成的依赖仍可直接复用。
7. 运行时：`deploy_libs()` 从条目真实前缀复制 `.so` 到 `lib/phprt`，再用
   `patchelf` 设 `$ORIGIN`；`deploy_runtime_data()` 把声明了 `runtime_dirs` 的依赖目录
   复制到 `{tree}/<目录>`（不区分变体的依赖也参与，static 跳过），并读写
   `{tree}/.phprt-files.json` 清单，清理本次不再部署的旧目录。`runtime_dirs` 不进
   `build.json` / `build_id`，改它不会触发依赖重编。

构建环境和 `{dep:名字}` 按节点变体选真实前缀：static 节点取 static 条目，shared
节点取 shared 条目。产品构建时 pkg-config 的 `--static` 包装脚本按节点环境变量
`PHPRT_PKG_STATIC` 决定，不按前缀路径匹配。

## 6. 链接单元与依赖变体

每个 link unit 声明自己要 static 还是 shared，依赖按请求求变体并集：

```text
主 unit（产品 + fold 组件）   -> --static / default_static 决定
显式 mode:shared / 只有 shared 的组件（独立 .so） -> 恒为 shared
每个 dep 的变体              -> 所有 unit 请求的并集
不区分变体的 dep（纯数据包）  -> 只建一份，variant 为空
```

- 组件 mode 的优先级：本次 CLI 显式 `mode:` > `--static` 意图 > bundle / state /
  recipe 默认。bundle 里写的 `mode:shared` 只是默认值，`--static` 会把它改成
  static（能 fold 时）；只有 CLI 显式写 `mode:shared` 或 recipe 没有 static 模式
  的组件才保持动态。
- 一个变体对应一个真实前缀和一个 `build_id`：`opt/<包名>-<版本>-<8 位 build_id>`，目录名
  不加 `-static` / `-shared` 后缀。`build.json` 的 `variant` 进 `build_id`。
- 一个前缀只保留本变体的库形态。上游不管开关同时装 `.a` / `.so` 时（如 bzip2），
  安装后会删掉不属于本变体的那份，保证 `-lfoo` 选择唯一。
- 变体沿依赖图传播：shared `libzip` 的 zlib / bzip2 / xz 也请求 shared；static 主
  unit 的依赖闭包全部请求 static。
- 只有两边都需要时才建两份；没有全局 `dep_build_type`，也没有 `static+shared`。
- 组件声明 `constraints`（`conflicts()`）时，`when` 命中的 mode 下父产品主 unit
  不能以被禁止的链接方式构建点名的 dep（nginx 的 dynamic 模块要从主程序解析 pcre2
  符号）。声明只做校验：本次选择命中时，plan / install 在构建前报错，不自动换变体。
- 依赖只声明一种变体时按声明构建，
  不被当成错误；两种都不声明表示不区分变体（纯数据包，如 `lua-resty-core`）：
  只建一份，`build.json` 的 `variant` 为空，不做库形态清理，也不加 `-fPIC`。
  这类 dep 展开 `{dep:X}` 时按主 unit 的变体取依赖前缀。
- static 变体强制 `-fPIC`（`add_static_pic`），静态库可以直接链进共享库。
- 运行时 `.so` 只从 shared 变体复制；static 变体不产生运行时库。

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
- 孤儿条目只占磁盘，不影响正确性。需要回收空间时手工删除整个 `opt`（下次构建
  重编依赖）或按目录删；删条目不影响已安装产品的运行，因为运行时 `.so` 已经复制到
  产品树的 `lib/phprt`。删掉某个 opt 条目但保留工作区时，重建会在 dep 锁内清理残留
  前缀并按会话恢复。
- 锁文件统一放在 `<build-dir>/.locks/`：
  - `product-<安装目标>@<系列>.lock`：保护该产品的构建树、安装树、备份、marker 和
    state；修改产品现场的命令在整个现场判定、备份、安装和 state 保存期间持有。
    不同产品使用不同锁，可以并行；同一产品同一系列串行。
  - `dep-<包名>-<版本>-<short8>.lock`：保护该依赖的工作区、`build-session`、
    解压、构建和 opt 条目提交；一个依赖节点从复核 opt 到提交/失败落盘都持有同一把
    锁。不同依赖的锁互相独立。同一进程一次只持有一把 dep 锁。
- 两个产品同时需要 openssl 时，各自持有不同 product 锁并竞争同一把 dep 锁：
  先拿到的进程构建并提交 opt；后拿到的进程在锁内复核后直接复用，若前者失败或
  中断则按 session 恢复规则继续。
- 等待锁时先打印锁文件路径（`等待锁：<path>`），再阻塞。锁基于操作系统文件锁
  （`File::lock`），进程正常退出、崩溃或被 kill 时内核自动释放；残留锁文件不
  影响下一次获取。
- 共享同一个 opt 条目的并发构建要求使用同一个 build-dir，由该 build-dir 下的
  dep 锁串行化；不承诺“不同 build-dir 并发写同一个 opt 条目”的目录共享组合。
- 锁顺序固定为 product 锁 → 单个 dep 锁；产品阶段在所有依赖提交并释放 dep 锁之后
  运行，不再修改依赖条目。

## 9. 代码触点

| 文件 | 内容 |
| --- | --- |
| `src/layout.rs` | `opt_dir()` / `opt_prefix()` / `dep_workspace()` / `dep_source_dir()` / 锁路径 / `local_opt_dir_for()` |
| `src/config.rs` | `opt_dir` / `global_opt_dir` |
| `src/main.rs` | `--opt-dir`、构建形态与静态意图的拆分、product 锁、下载与节点解压衔接 |
| `src/session.rs` | `build-session` 结构、原子读写、步骤校验 |
| `src/filelock.rs` | 资源锁获取与等待提示（只打印锁路径） |
| `src/build.rs` | `DepPlan` / `build::plan()`、`DepEntry`、`Normalizer`、`dep_record()`、`opt_entry_ready()`、工作区恢复、`DepHandler`、日志追加、`variant_requests()`、`write_dep_relations()`、`deploy_libs()` |
| `src/sources.rs` | 源码清单使用 plan 里的依赖工作区/源码根；`--downloads` 的压缩包名单 |
| `src/render.rs` | `Ctx.deps` / `deps_dir`，`{dep:名字}` 指向 opt，预览用 `<包名>-<版本>-<build_id>` 占位 |
| `crates/download/src/lib.rs` | 下载复用集合：命中的压缩包不下载，计入 `复用（跳过下载）` |
| `crates/extract/src/lib.rs` | 依赖单源解压并按 `build-session` 更新 `extract` 状态；清理旧源码根；保留 `rebuild = "fresh"` 语义 |
| `crates/build/src/lib.rs` | `Handler` 回调：准备、命令开始/成功/失败、日志分隔头、完成/失败；依赖不读 `.phprt-sig`、日志追加 |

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
