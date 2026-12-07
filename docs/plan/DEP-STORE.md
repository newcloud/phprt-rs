# 依赖共享存储（opt store）：把 dep 编译与产品编译拆开

状态：方案，未实现。实施后按「§12 落地后同步」更新 `design/CONTRACT.md`、
`design/DESIGN.md` 等现行文档，并把本篇移到 `design/DEP-STORE.md` 定稿；文档与代码
冲突时以代码实际行为为准。

## 1. 目标与动机

今天依赖库装在**产品树内部**：

```text
.phprt/<产品>-<补丁>/deps/<name>-<version>/   # 头文件 / .a / .so / .pc / *-config
```

它只是构建期缓存：产品运行时靠 `deploy_libs()` 把 `.so` 复制到 `lib/phprt`，
`deps/` 本身对运行时是冗余的。代价是：

- php@8.5 和 php@8.6 各自编译一份 openssl / curl / zlib / libxml2，互相不共享。
- dep 前缀绑定产品树，换一个产品/补丁就重编一遍。

目标：把 dep 从产品树里拆出去，装到一个**按内容寻址、跨产品共享的 opt 目录**，用
`build_id` 标识一次构建；产品只引用它需要的 `build_id`，运行时仍然自包含。

这跟代码库里已有的 tool 前缀同构：`layout::tools_dir(root)` 是项目级共享、跨产品
复用，签名里记「实际编译器 + 版本」而不是安装路径。dep 只是把同一套模式套用过来。

## 2. 核心概念：build_id

`build_id = H(build.json 内容)`。条目路径 `opt/<name>-<version>/<build_id>/`：
`<name>-<version>` 是版本组，下面挂多个 `build_id`（同一版本、不同工具链 / 形态 /
依赖闭包各一个）。`name` 用 `build_key()`（具体包名优先，见 `src/recipe.rs`），
`version` 是源码版本。

- **递归**：叶子 dep 的 build_id 只由自身 env + config 决定；内部 dep 的 build_id
  引用其依赖的 build_id（curl 探测 zlib、libzip 探测 zstd，依赖一变它必须重编）。
  依赖关系直接写在 build.json 里：`"zstd": "<zstd-build_id>"`（依赖由 build_id 唯一
  定位，版本在依赖自己的路径组里）。
- **可搬迁**：渲染 build.json 时把 prefix / source / build / tree 换成占位符，artifact
  记相对路径，host 工具补上版本，store 工具带 version + sig。因此 build_id 与物理
  路径无关，同一构建环境下的不同产品得到同一个 build_id。
- **本地引用**：build_id 只要求在同一构建环境内确定，**不要求跨机器稳定**。跨机器
  复现靠 `--lock`（源码版本），build_id 只影响「本地有没有现成产物可复用」。
- **install path 是 build_id 的函数**：最终前缀 `opt/<name>-<version>/<build_id>` 由
  `(name, version, build_id)` 唯一决定，`.pc` 的 `prefix=`、ELF rpath、`config.h` 里的
  `PREFIX` 宏都嵌入这个稳定路径，所以「身份里排除路径」不丢信息，产物字节确定、
  可复现。
- **可提前算**：`order` 拓扑有序、依赖先构建，build_id 可在 plan 阶段自底向上算完，
  `plan --json` 能显示每个条目命中缓存还是需构建。

## 3. 目录布局

```text
# 本地模式（项目级）
<root>/.phprt/                       # local_internal_dir
  opt/                               # opt_dir 默认
    libzip-1.12.1/                   # 版本组（<name>-<version>）
      <build_id>/build.json       # 一个构建变体：build_id = hash(它)
      <build_id>/include|lib|lib/pkgconfig|share
      <build_id-2>/build.json     # 同版本另一种变体（工具链/形态不同）
    libzip-1.13.0/
      <build_id>/build.json
  php-8.5.13/                        # 安装树（每补丁一个）
    lib/phprt/                       # 运行时 .so（deploy_libs 从 opt 复制）
    .phprt-deps.json                 # 产品关系文件
    .phprt-installed
  php-8.5/                           # 系列目录
    state.json                       # 方案 + 版本（可移植，不含 build_id）
  build/  downloads/

# 全局模式
~/phprtopt/                          # global_opt_dir 默认（与 ~/phprtbuild 同风格）
  libzip-1.12.1/<build_id>/build.json ...
<prefix>/
  .phprt-state.json
  .phprt-deps.json
  .phprt-installed
```

配置走现有 `dir_value()` + `resolve_home()` 机制，与 `local_build_dir` /
`global_build_dir` 同款：

```toml
opt_dir = ""          # 本地，空 → <local_internal_dir>/opt；可绝对或相对项目根
global_opt_dir = ""   # 全局，空 → ~/phprtopt；可绝对或相对 $HOME
```

加 `--opt-dir` CLI 覆盖（对应关系同 `--build-dir`：本地覆盖 `opt_dir`、全局覆盖
`global_opt_dir`）。

## 4. dep 构建记录 build.json（每条目一份）

`opt/<name>-<version>/<build_id>/build.json`，是 `build_id` 的「输入明文」。内容：

```json
{
  "name": "libzip",
  "version": "1.12.1",
  "sha256": "…",
  "build_form": "static+shared",
  "configure": ["--prefix={prefix}", "-DBUILD_SHARED_LIBS=ON", "…"],
  "tools": { "cc": "gcc 13.2.0", "c++": "g++ 13.2.0", "cmake": "3.28", "nasm": "2.16" },
  "toolchain_cflags": "-O2",
  "deps": { "zstd": "<zstd-build_id>", "openssl": "<openssl-build_id>" },
  "artifacts": ["lib/libzip.so", "lib/libzip.a", "lib/pkgconfig/libzip.pc"]
}
```

- `<build_id>` 是哈希，**不是版本号**；`<name>-<version>` 是版本组，把同名的多个
  版本（php 7.4 / 8.5 依赖的 libzip 可能不同）隔开。组内每个 `build_id` 对应一种
  构建变体：工具链、static/shared 形态或依赖闭包不同，各占一个子目录。
- 完整性校验：重新 hash build.json == build_id，且目录名与之自洽。
- `separate_builds`（如 libzip 跑两遍）仍装进**同一个**前缀、同一份 build.json，
  artifacts 是两种形态的并集。

## 5. 产品关系文件

`.phprt-deps.json`（本地装树）/ `<prefix>/.phprt-deps.json`（全局），放在**安装目标
目录**，记录本产品这次构建链接了哪些 opt 条目：

```json
{
  "libzip":   { "name": "libzip",   "version": "1.12.1", "build_id": "<id>" },
  "openssl":  { "name": "openssl",  "version": "3.4.1",  "build_id": "<id>" }
}
```

它和 `state.json`、`scheme` 导出完全无关，是本地产物引用，只服务两件事：GC 知道哪些
opt 条目还被引用、增量重建知道上次链的是哪个 build_id。build_id 不写进 `state.json`。

## 6. 构建流程

1. plan 阶段自底向上算 build_id，标记 opt 命中 / 待建。
2. dep 构建：configure 到**真实终路径** `opt/<name>-<version>/<build_id>`，构建到
   临时目录，完成后原子 rename + 写 `build.json` + 写完成标记。
3. 产品构建：`build_env()` 的 `-I/-L/PKG_CONFIG_PATH/LD_LIBRARY_PATH` 指向
   `opt/<name>-<version>/<build_id>`；静态 dep 的 pkg-config `--static` 包装不变。
4. `deploy_libs()` 从 opt 读 `.so` 复制到 `lib/phprt`，`patchelf` 不变——运行时仍
   自包含，不依赖 opt。
5. 产品安装完成写 `.phprt-deps.json`。

## 7. 构建形态与链接偏好（形态复用）

`build.json` 的 `build_form`（shared / static / static+shared）描述**这次构建产出哪些
产物**，与产品**链接时选 `.so` 还是 `.a`** 是两个正交的轴：

| 轴 | 取值 | 决定什么 | 记在哪 |
| --- | --- | --- | --- |
| build_form | shared / static / static+shared | 产出 `.so` / `.a` / 两者 | `build.json` 的 `build_form` + `artifacts` |
| 链接偏好 | shared（链 `.so`）/ static（链 `.a`） | 产品链接用哪种 | `--static` / `default_static`，不进 build_id |

复用规则（产物超集）：

- 需要链 `.a`（`--static`）：由 `static` 或 `static+shared` 条目满足。
- 需要链 `.so`（默认）：由 `shared` 或 `static+shared` 条目满足。
- `static+shared` 是两者的超集：默认 `dep_build_type = "static+shared"` 一次构建产两种，
  `install --static` 只把该 dep 算进 pkg-config `--static` 包装、链已有 `.a`，**不重编**。

因此：

- `build_id` 只由 build_form + env + config + dep 闭包决定，**不随链接偏好变**；同一
  `static+shared` 条目同时服务 shared / static 两种链接。
- `static_deps`（`src/build.rs` 里强制 pkg-config `--static` 的集合）按**链接偏好**
  判定，不按 `build_form == "static"` 判定——这是「构建形态 vs 链接形态」的拆分。
- 只有确实要独立形态（生产 `dep_build_type = "static"` 只留 `.a`、或 `shared` 只留
  `.so`）时才另建条目。
- 复用前提是两种形态的 `.a` 逐字节一致；当前由 `add_static_pic` 对 static 形态强制
  `-fPIC` 保证。recipe 若出现形态相关的静态产物差异，单独评估。

## 8. 与 state / lock / scheme 的边界

| | 源码身份 | 构建身份 |
| --- | --- | --- |
| 是什么 | `package / line / version / features` | `build_id` |
| 谁用它 | `scheme --lock` 导出、跨机器复现**选择** | opt store 缓存 key、本地复用**产物** |
| 可移植 | 可移植 | 本地、随环境变 |
| 记录在哪 | `state.deps.*`（已有）+ lock 导出 | `build.json` + `.phprt-deps.json` |

- `--lock` / `scheme --lock` 只锁源码版本（`src/lock.rs` 的 `exact_versions` 只导出
  `line` + `version`），**永不导出 build_id**。
- build_id 是事后记录，不参与跨机器复现；两台机器工具链不同 → build_id 不同 →
  各自建自己的 opt 条目，互不干扰。

## 9. 现有代码触点与改动清单

| 文件 | 改动 |
| --- | --- |
| `src/layout.rs` | 新增 `opt_dir()` / `opt_prefix()`，复用 `dir_value`/`resolve_home` 语义 |
| `src/config.rs` | `opt_dir` / `global_opt_dir` 两字段 + 校验 |
| `src/main.rs` | `--opt-dir` CLI 覆盖 |
| `src/build.rs` | `dep_prefix()` 改指 opt；`build_env()` / `write_pkgconfig_wrapper()` 的 dep 路径来源；`signature()` 拆出 `dep_build_id()` 规范化渲染；`deploy_libs()` 从 opt 读 |
| `src/flow/mod.rs` | （若需要）build_id 渲染复用现有 Flow 生成物 |
| `src/state.rs` | `.phprt-deps.json` 的写读；`DepState` 不含 build_id（关系文件独立） |
| `src/plan.rs` | plan 阶段自底向上算 build_id、输出命中/待建 |
| 新增 `opt gc` | 扫描所有 `.phprt-deps.json`，保留被引用 build_id，删孤儿 |
| 迁移 | 旧产品树的 `deps/` 保留只读兼容，新安装走 opt |

`dep_build_id()` 复用现有 `signature()`（`src/build.rs:681`）的 `SigInputs`，只加一层
路径规范化，不新造签名系统：

- prefix / source / build / tree → 占位符
- 传递 dep 路径 → 该 dep 的 build_id
- artifact → 相对前缀的路径
- host 工具 → name + **version**（见 §10）
- store 工具 → name + version + sig（不变）

## 10. 工程问题

1. **host 工具版本必须进 build.json**：现在 `signature()` 的 host 工具分支只写
   `tool={name} provider=host`，**没记版本**（`src/build.rs:705` 附近）。build_id 要
   正确区分「gcc 13 编的」和「gcc 14 编的」，否则换编译器不重编 = 假命中、跨版本
   混用。这跟「gcc wrapper 先不做」不冲突——wrapper 解决 hermetic，记录版本是另一件
   事，后者现在就必须有。
2. **GC**：opt 条目不可变、不随产品删除；显式 `opt gc` 扫描关系文件，孤儿只占磁盘
   不破坏正确性。按 build_id 删，也可以整组删版本（组内所有 build_id 都无引用时）。
3. **并发锁**：临时目录 + 原子 rename + 标记；已存在的 key 永不原地改；先建标记再
   对外可见。
4. **Hermeticity（暂缓）**：不做 gcc wrapper 前，宿主 CFLAGS/LDFLAGS/环境必须纳入
   build_id（规范化时只抽走路径、保留宿主标志），否则同 build_id 在不同宿主下产出
   不同字节 = 假命中。做 wrapper 后再把宿主项从 key 里清掉、提高共享度。
5. **形态复用**：见 §7——`static+shared` 是 shared / static 的超集，`--static` 复用
   已有 `.a` 不重编；前提是 `.a` 逐字节一致（`-fPIC` 已保证）。

## 11. 落地顺序

1. `dep_prefix` 换 opt 路径 + build_id 身份（叶子先通，内部递归 build_id）。
2. 形态复用：链接偏好驱动 `static_deps`，`--static` 复用 `static+shared` 条目的 `.a`
   不重编（§7）。
3. `.phprt-deps.json` + `deploy_libs` 从 opt 读，验证 php@8.5 / 8.6 复用同一 opt 条目、
   运行时仍自带库。
4. GC + 并发锁 + build.json 完整性校验（重 hash == build_id）。
5. 最后才碰用户级 store、二进制缓存、gcc wrapper（hermetic）。

## 12. 落地后同步

整篇落地后把本篇移到 `design/DEP-STORE.md`，并更新：

- `design/CONTRACT.md`：dep 前缀、build 目录、signature 规范化、build_id 规则。
- `design/DESIGN.md`：架构层（dep 不再随产品树）。
- `design/TOOLS.md`：dep store 与 tool store 的并列关系（如适用）。
- `manual/USER.md`：`opt_dir` / `global_opt_dir` / `--opt-dir`、`opt gc`、`.phprt-deps.json`。
- `docs/README.md`：索引。
