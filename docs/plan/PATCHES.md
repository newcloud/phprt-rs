# 源码补丁：patch 与 prepare 并存

状态：方案，讨论中，未决定，未实现。

本文只整理讨论内容和可选做法，不是结论。落地时要同步
[CONTRACT.md](../design/CONTRACT.md)（recipe 字段、执行顺序、签名、占位符）、
[ADD-RECIPE.md](../design/ADD-RECIPE.md)（写补丁的规则）、[RECIPES.md](../manual/RECIPES.md)，
以及 `packages/images.toml`（`patch` 命令的包映射）。

## 目录

- [1. 起因](#1-起因)
- [2. 现在的 prepare 有什么风险](#2-现在的-prepare-有什么风险)
- [3. patch 和 prepare 各自适合什么](#3-patch-和-prepare-各自适合什么)
- [4. 参考：Spack 和 Nix](#4-参考spack-和-nix)
- [5. patch 要不要做成包](#5-patch-要不要做成包)
- [6. 一等 patch 的设计草案](#6-一等-patch-的设计草案)
- [7. 过渡做法：prepare 里调用 patch](#7-过渡做法prepare-里调用-patch)
- [8. 现有 prepare 的迁移](#8-现有-prepare-的迁移)
- [9. 待讨论](#9-待讨论)

## 1. 起因

[TOOLCHAIN.md](TOOLCHAIN.md) 的编译器 wrapper 方案在 meson flow 下有一个难点：
meson 安装时用 `depfixer` 改写 rpath，wrapper 加的 `-Wl,-rpath` 不在 meson 的
`<lang>_link_args` 里，安装时会被删掉（meson 1.13.1 `mesonbuild/build.py` 第 2047～2095 行、
`scripts/depfixer.py` 第 642 行；另见 [RPATH-INJECTION.md](RPATH-INJECTION.md) 第 58 行）。

Spack 的处理是给 meson 本身打补丁：`packages/meson/rpath-0.64.patch` 在
`depfixer.py` 的 `fix_rpath()` 开头加 `if 'SPACK_RPATH_DIRS' in os.environ: return`，
在 Spack 环境里安装阶段完全不改 rpath（PR #10463、#22216）。

phprt 现在没有补丁文件机制，源码修改都写成 `prepare` 或 `make` 里的 `sed` / `perl`。
这引出两个问题：要不要引入 patch 文件；patch 和 prepare 怎么分工。

## 2. 现在的 prepare 有什么风险

2026-12-30 统计：81 个 recipe 有 `prepare`，共 84 条命令；`sed` 39 条、`perl` 25 条，
带 `grep -q` 守卫的 41 条；有 24 条 `sed` / `perl` 既没有前置守卫也没有改后校验。

| 风险 | 原因 | 实例 |
| --- | --- | --- |
| 没匹配到也不报错 | `sed -i` / `perl -pi` 匹配不到时退出码仍为 0；上游换写法后修改静默失效 | spx 的 `s|^PHP_ARG_ENABLE(SPX,|...|`、xdebug 的版本探测改写 |
| 重复执行结果不同 | 产品 / 组件签名变化时重新解压（CONTRACT.md 第 773 行），dep 默认 `incremental` 复用源码目录（第 855 行）；替换结果仍能匹配原模式时会叠加 | rdkafka `s|-lm|-lm -lssl -lcrypto ...|g` |
| 作用范围看不出 | 一条正则命中几处看不出来；`g`、`,+1` 范围更难判断 | simdjson `/^zend_module_dep/,+1 s|...|`；rdkafka 删掉 `kafka_error_exception.h` 里所有 `#endif` |
| 难读难审 | shell 写在 Starlark 字符串里，多层转义 | 多数 perl 命令 |

## 3. patch 和 prepare 各自适合什么

| | patch（diff 文件） | prepare（shell 命令） |
| --- | --- | --- |
| 匹配失败 | 上下文对不上就报错 | 静默 |
| 重复执行 | 能判断已打过（`-R --dry-run`） | 每条手写守卫 |
| 可读性 | 标准 diff，便于评审和提交上游 | 正则加转义 |
| 上游版本变化 | 上下文一变就失败，逼人核对 | 一条正则可覆盖多个版本 |
| 能力 | 只能改固定文本 | 文件操作、生成文件、`buildconf`、按 ctx 拼内容 |
| 依赖 ctx | 不能 | 能（`ctx["compiler"]`、产品系列） |

讨论中的分界：

- **patch**：修上游 bug、兼容改动、改固定的源码文本，且和构建选项无关
  （meson `depfixer.py`、xlswriter 的 include 路径、rdkafka 头文件条件包含）。
- **prepare**：文件操作（`cp config0.m4 config.m4`、`buildconf`）、按 ctx 生成的内容、
  确实需要跨版本模糊匹配的改写。可以继续写成共享的 Starlark 函数
  （现有 `EXT_FOLD_PREPARE`、`CLANG_WARNING_PREPARE`、`php_lto_prepare(ctx)`）。

## 4. 参考：Spack 和 Nix

本地 Spack：`/home/z/testphp/spack`（`lib/spack/spack/patch.py` 581 行、`directives.py`）；
builtin 包仓库 `~/.local/share/spack/package_repos/fncqgg4/repos/spack_repo/builtin/`。

- **patch 是包内声明，不是包**：
  `patch(url_or_filename, level=1, when=None, working_dir=".", reverse=False, sha256=None,
  archive_sha256=None, fixes=())`（`directives.py` 第 693 行）。文件放在包目录；URL 补丁
  必须写 `sha256`；`fixes` 关联 `deprecated()` 的标签（如 CVE），打了补丁就不按该标签拒绝。
- **有身份**：文件补丁和 URL 补丁都按 sha256 标识；`PatchCache`（`patch.py` 第 385 行）是
  仓库级、按 sha256 的补丁索引；concretize 后实际打上的补丁作为 spec 的 `patches` variant
  进入安装 hash（`spec.py` 第 2714、3115 行）。
- **应用**：`patch -s -t -N -p<level> -i <file> -d <working_dir>`（`patch.py` 第 59 行）；
  `-N` 防止把已打过的补丁自动反向打，`-t` 不提问。
- **消费方给依赖打补丁**：`depends_on("vtk", patches=[patch("...")], when="^vtk@8")`，
  补丁文件放在消费方目录、打在依赖源码上、改变那份依赖的 hash。builtin 里 `patch(` 有
  2789 处（带 `when=` 的 1777 处、URL 补丁 691 处），`depends_on(..., patches=)` 只有
  visit 在用。
- **Nix**：`patches` 是 derivation 的属性；`fetchpatch` 是 fetcher，下载后先规范化
  （去掉 GitHub 动态补丁里会变的头部）再算 hash。

## 5. patch 要不要做成包

讨论中的看法：**不单独设 patch 包类型**，patch 作为包内的一等对象。

- diff 绑定具体文件和版本，没有能跨包复用的 diff，单独成包没有可共享的东西。
- 能跨包共享的是“改写规则”（如 PHP 8.6 的 `XtOffsetOf -> offsetof`），它们适合写成
  Starlark 函数走 prepare，不是 diff。
- 补丁改变的是被改包的构建结果，身份应进被改包的 build_id，不需要自己的版本线和 catalog。
- Spack、Nix 都没有 patch 包，patch 都挂在被改包上。

未决：如果以后需要“一组补丁按条件整体启用”（例如某个发行版的补丁集），是用包内分组
还是另一种组织方式。

## 6. 一等 patch 的设计草案

**目录**

```text
packages/tools/meson/
  meson.star
  source.toml
  patches/
    keep-rpath-1.13.patch
```

**声明**

```python
patch("keep-rpath-1.13.patch",
      when = {"line": ["1.13"]},
      level = 1,
      reason = "Spack packages/meson/rpath-0.64.patch；phprt 构建时 meson install 不改 rpath")
```

- `reason` 必填（对齐 AGENTS.md 对 `pin` 的要求）；补丁文件头也写来源、对应上游版本、
  何时可删。
- dep / tool / component / product 都能声明。

**身份与执行**

- 解压之后、prepare 之前执行：`patch -s -t -N -p<level> -i <file>`，失败报错。
- 每个补丁的 sha256、`level`、`when` 判定结果进被改包的 build_id；`plan` 列出每个节点
  打哪些补丁；日志打印补丁名和 `patch` 输出。
- 源码目录写 `.phprt-patches` 标记（补丁名 + sha256）。dep 是 `incremental`：标记一致就
  跳过；不一致先重新解压再打，不在已打补丁的目录上叠加。

**校验**

`phprt audit` 或单独命令，对每条版本线的最新补丁号做 `patch --dry-run`；catalog 新增
补丁号时先跑，提前发现补丁打不上。

**第一期可以不做**

| 功能 | 原因 |
| --- | --- |
| URL 补丁 | GitHub 动态补丁内容会变，Nix 为此做了规范化；先只支持仓库内文件，上游 commit 下载后存入 `patches/`，`reason` 写链接 |
| 消费方给依赖打补丁 | Spack 里几乎没用；phprt 目前的需求都是包给自己打 |

## 7. 过渡做法：prepare 里调用 patch

问题：一等 patch 落地之前，meson 能不能在 prepare 里调用 `patch` 命令打补丁文件？

### 7.1 现在做不到的地方

1. **tool 不能写 prepare**：CONTRACT.md 第 1150 行规定 `prepare` 只有 component 和 product
   能用，dep / tool 写了报错；meson flow 的 `prepare` 是给**用 meson 的 dep**（如 glib）改
   它自己的源码，不是给 meson 工具本身。meson 是 `tool_target(build = script(make = [...]))`，
   能写命令的地方只有 `make`。
2. **命令里引用不到补丁文件**：现有占位符（CONTRACT.md §7：`{build}`、`{prefix}`、
   `{dep:}`、`{source:}`、`{tool:}` 等）没有指向 Package 目录的，`make` 里写不出
   `packages/tools/meson/patches/...` 的路径。
3. **补丁内容不进签名**：签名只记命令原文，补丁文件改了命令没变，不会重建。
4. **`patch` 命令不一定有**：2026-12-30 在 Fedora 43 OCI 实例（`gcc-bfd-f43`）里
   `command -v patch` 没有结果；`packages/images.toml` 也没有 `patch` 的包映射。
5. **重复执行会失败**：`patch -N` 第二次执行退出码为 1（“Reversed (or previously applied)
   patch detected!  Skipping patch.”，并写出 `.rej`），tool 源码目录复用时会让构建失败。

### 7.2 过渡做法要补的东西

| 缺口 | 补法 |
| --- | --- |
| 引用补丁文件 | 新增占位符，例如 `{package_dir}`（当前 Package 目录） |
| 补丁进签名 | 引用 `{package_dir}/patches/*.patch` 的命令，把被引用文件的 sha256 计入签名；或要求命令里写 sha256 并先校验 |
| `patch` 命令 | meson 的 `tools` 加 `"patch"`；`images.toml` 的 apt / dnf 映射加 `patch = "patch"` |
| 重复执行 | 先 `patch -R --dry-run -s -f -p1 -i <file>` 判断已打过就跳过，否则正向打；或沿用 `grep -q` 标记 |

示意（未实测）：

```python
make = [
    "patch -R --dry-run -s -f -p1 -i {package_dir}/patches/keep-rpath-1.13.patch"
    " || patch -s -t -N -p1 -i {package_dir}/patches/keep-rpath-1.13.patch",
    "mkdir -p {prefix}/bin {prefix}/lib/meson",
    "cp -a meson.py mesonbuild {prefix}/lib/meson/",
    ...
]
```

### 7.3 和一等 patch 的比较

| | 过渡做法 | 一等 patch |
| --- | --- | --- |
| 框架改动 | 一个占位符、文件 sha256 进签名、`patch` 工具映射 | 新字段、执行阶段、标记文件、`plan` 展示、dry-run 校验 |
| 每个 recipe 要写的 | 守卫 + 打补丁两段命令 | 一行 `patch("...")` |
| 重复执行 | 靠每条命令自己写对 | 框架统一处理 |
| 以后迁移 | 命令换成 `patch(...)` 声明 | — |

过渡做法补的三样（占位符、文件进签名、`patch` 工具）一等 patch 也要用，不算白做。

### 7.4 另一个不依赖 patch 文件的选项

把同样的修改写成 `make` 里带守卫的 `perl` 命令（`grep -q` 标记 + 改后再 `grep` 校验），
和 PHP `_profile.star` 改 `ltmain.sh` 的写法一致。不需要任何框架改动，但就是 §2 说的
prepare 风格，失去 patch 的“对不上就报错”。

### 7.5 共同前提：meson 必须用 phprt 自建的

`src/tools.rs` 第 327～390 行，除 go 外的工具都是宿主优先：宿主有满足版本的 `meson`
就直接用，不会用打过补丁的版本。Spack 的 external meson 也有同样的漏洞。要么让 meson
只用自建，要么按 [TOOLCHAIN.md](TOOLCHAIN.md) §3.2 推广 `[runtime]`，把 meson 配成 `local`。

### 7.6 都要实测

跳过 `fix_rpath` 后，meson 构建期目录（`build.py` 第 2047～2056 行 `determine_rpath_dirs`
里的 `meson-out` 等）会留在安装后的 rpath 里。用 glib、libvips、cgif 三个 meson dep 跑
`--type=runtime-lib`，对比补丁前后 `readelf -d` 的 RPATH，再决定是否要在安装后清理。

### 7.7 原型实测（2026-12-30）

用户定的方向：meson 先按本节的过渡做法打补丁。已在研究分支 `ccwrap-proto` 做完并验证，
改动和结果见 [CC-WRAPPER.md](CC-WRAPPER.md) §4.7。§7.2 的四个缺口在原型里的补法：

| 缺口 | 原型 |
| --- | --- |
| 引用补丁文件 | `{package_dir}` 占位符 |
| 补丁进签名 | 命令里的 `*.patch` 绝对路径按内容 hash 进签名，实测改补丁会传到用 meson 的 dep |
| `patch` 命令 | `packages/tools/patch/` 系统工具 + `images.toml` 映射 |
| 重复执行 | `patch -R --dry-run ... \|\| patch -N ...`，实测重跑退出码 0 |

Spack 的 `rpath-0.64.patch` 不能直接用：1.13.1 的 `fix_rpath` 签名变了，上下文对不上；
按 1.13.1 重写了同样的三行。

## 8. 现有 prepare 的迁移

不一次性改，按风险分批：

1. 先处理 §2 那 24 条无守卫、无校验的 `sed` / `perl`，其中 rdkafka、spx、simdjson、xhprof、
   xdebug、pcov 风险最高：能改成 patch 的改成 patch，必须留在 prepare 的补上改后校验。
2. 已有 `grep -q` 守卫和校验的 41 条暂时不动。
3. 文件操作、`buildconf`、依赖 ctx 的命令留在 prepare。
4. 给 prepare 加约束：`sed -i` / `perl -pi` 后必须有一条 `grep` 校验结果存在，由 `audit`
   检查。

## 9. 待讨论

- meson 先用过渡做法（§7.2）、带守卫的 perl（§7.4），还是等一等 patch。
- `patch` 声明放在 `build = ...`（flow 层）还是 `dep()` / `tool_target()` / `component()`
  顶层；tool 要不要也允许 prepare。
- `when` 先只支持版本线，还是一开始就支持 feature / compiler / variant。
- 补丁目录平铺 `patches/` 靠 `when` 选择，还是按版本线分子目录。
- dry-run 校验放进 `audit` 还是单独命令；catalog 新增补丁号时是否自动跑。
- 补丁集（一组补丁整体启用）是否需要。
- prepare 的 `grep` 校验约束是否强制。
