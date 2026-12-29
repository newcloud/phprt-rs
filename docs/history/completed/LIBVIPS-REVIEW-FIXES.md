# libvips 开发暴露的问题：核实结果与修改计划

状态：A、C、D、E、F 已实现（2026-12-29）；B 并入 FEATURE-EXPR.md。核实日期 2026-12-29。

先逐条核实上一轮 review 列的问题，判断错了的撤掉，只留确实要改的。

## 1. 核实结果

| # | 原问题 | 核实 | 结论 |
|---|---|---|---|
| 3 | `deps-variant:static` 时 libvips 链到 shared 的 xz / zstd | 当时看错了条目：`head -1` 取到早先失败那次的 `libvips-8.19.0-5409241f`。实际装进安装树的 `66e78522`：`build.ninja` 链的是 `libtiff-…-d484af03/libtiff.a`、`xz-…-f01d6218/liblzma.a`、`zstd-…-acdd0eef/libzstd.a`，`build.json` 记 `xz@static` / `zstd@static`，`NEEDED` 没有 liblzma / libzstd | **不是 bug，撤掉** |
| 2 | `PKG_CONFIG="pkg-config --static"` 只有 meson 验证过 | CMake 4.3.2 `FindPkgConfig`：`EXE=/usr/bin/pkg-config ARGN=--static`，`Libs.private` 进 `FOO_LDFLAGS`；autoconf `PKG_CHECK_MODULES`：`FOO_LIBS=-lfoo -lprivbar`（测试在 `/tmp/opencode/pkc`） | 机制在三种构建方式都成立。**不需要改机制**，只把文档和注释里的“未核实”改成核实结果 |
| 1 | dep 和产品 / 组件两套构建环境代码 | 确实是两处（`plan_dep_variant` 和产品步骤），但这次的 bug 是我改错地方、没看日志，不是结构本身出错。合并要动构建环境的全部路径，风险大于收益 | **不改**。在产品步骤那段加一句注释，说明 dep 的环境在 `plan_dep_variant` |
| 1b | static 的 dep 节点没有走 pkg-config 包装脚本 | `libtiff` / `libheif` / `imagemagick` static 条目的 `build.json` 里没有 `PKG_CONFIG` / `PHPRT_PKG_STATIC` | static 的 dep 只产 `.a`，不做最终链接，不需要 `--static`。**不改**；CONTRACT.md 那句“static 节点构建时补 `--static`”实际只对产品 / 组件成立，改文档 |
| 7 | recipe 写死编译器 | 产品 profile 的 `env = {"CC": "gcc"}`（nginx / greatsql / frankenphp）会被后面的 `append_compiler_env` 覆盖（`src/build.rs` 第 729 行先写 profile env，第 785 行再写编译器），`plan nginx@1.29 --platform-bundle fedora43clang` 显示 clang，**不是问题**。真正有问题的是写进 configure 参数或命令字符串的：libimagequant 的 `CC=gcc`（已修）、libenchant 第 44 行命令里的 `g++ -shared` | 保留，范围缩小到“命令 / configure 字符串” |
| 4 | sha256 为空可能被提交 | 现在 215 个条目全部有 sha256 | 风险真实但小。保留，做成警告 |
| 8 | `--feature=-x` 得到空集合 | 符合 FEATURES.md 第 421 行（“没有 `...` 是精确集合”）。但只写 `-x` 的精确集合等于 `[]`，`-x` 本身没有作用：`--dep 'libcurl=feature:[-libidn2]'` 实测把 nghttp2、zlib 也关了 | 保留。改的是已写进文档的规则，需要确认 |
| 9 | `--feature -x` 被 clap 当成参数 | 会直接报错，不会静默出错；`--feature=-x` 可用 | **不改代码**，USER.md 写明以 `-` 开头要写 `=` |
| 10 | 复用的条目看不出用了哪些 feature | `plan --type=runtime-lib libvips@8.19 --feature=jpeg` 输出里根库那行没有 feature | 保留 |
| 5 | dep feature 之间的隐含依赖（cgif 要 imagequant、uhdr 要 jpeg） | 确认：单独开时上游不报错也不生效。“按 `NEEDED` 核对”这个方案不可靠：zlib feature 开了、meson 找到了，`NEEDED` 里也没有 libz | 保留 `requires.features` 方案；`NEEDED` 方案撤掉 |
| 6 | libzip static 链 shared zstd 时 configure 失败 | 确认：libzip 1.12.1 `CMakeLists.txt` 第 265～269 行 | 保留 |
| 11 | `--static` + runtime-lib 命令长 | 报错已给出完整改法 | 不做（没有明确要求） |

## 2. 要做的修改

### A. 文档更正（无代码）

- CONTRACT.md 变体一节：
  - “static 节点补 `--static`”改成只对产品 / 组件节点成立；static 的 dep 只产 `.a`，不补。
  - 刚补的例外段落：“其他构建方式未核实”改成 CMake `FindPkgConfig` 和 autoconf
    `PKG_CHECK_MODULES` 都按空格拆开 `PKG_CONFIG`（2026-12-29 实测）。
- `src/build.rs` `links_static` 的注释同步改。
- USER.md `--feature`：值以 `-` 开头时写 `--feature=-x`。
- agents/VALIDATION.md：大构建放 `/home` 下（`/tmp` 是 16G tmpfs），测前看 `df`。
- agents/PLAYBOOK.md：单独测某个 feature 用 `--feature=<名>`；批量测试列出 build_id，确认每次不同。

### B. `--feature` 只有关闭项时报错（暂不做）

并入 [FEATURE-EXPR.md](FEATURE-EXPR.md) 一起讨论 `...` 语义，不单独改。

### C. 输出根库实际的 feature

`plan` / `install --type=runtime-lib` 根库那一行后面加 `feature=[...]`（求值后的集合）。
产品命令里的 `--runtime-lib` 在 `show` 的运行时库表里已有 state 的值，不改。

### D. 两条 lint（`scripts/check-bundles.py`）

- `source.toml` 里 sha256 为空：警告，列出条目，不让检查失败（新加的线允许先空着）。
- `.star` 的 configure 参数和命令字符串里出现独立的 `gcc` / `g++` / `clang` 命令：报错。
  `toolchain(gcc = …)`、`--disable-gcc-warnings`、按 `ctx["compiler"]` 选的写法不算。
  先修 libenchant 第 44 行的 `g++ -shared`（改成 `$CXX`），用 clang 构建验证。

### E. dep feature 依赖另一个 feature（并进 F 的 `constraints`）

用 F 的同一套 `conflicts()` 写，`fact` 多一种「自己的某个 feature 没开」：

```python
constraints = [
    conflicts(
        id = "libvips-cgif-needs-imagequant",
        when = {"feature": "cgif"},
        fact = {"unit": "self", "feature": "imagequant", "enabled": False},
        reason = "libvips 8.19 meson.build 第 296～306 行：只在找到量化库时才查 cgif",
    ),
    conflicts(
        id = "libvips-uhdr-needs-jpeg",
        when = {"feature": "uhdr"},
        fact = {"unit": "self", "feature": "jpeg", "enabled": False},
        reason = "libvips 8.19 meson.build 第 330～339 行：只在找到 libjpeg 时才查 libuhdr",
    ),
]
```

- 相当于 Spack 的 `requires("+imagequant", when="+cgif")`。
- 只报错，不自动打开 imagequant：用户写的精确集合不被改。报错给两种改法：加上
  `imagequant`，或去掉 `cgif`。
- Platform Bundle 默认值命中时同样报错（默认集合两个都开，不会命中）。
- `feature` 必须是这个 dep 声明过的 feature 名。
- RECIPES.md libvips 一段改成「由 recipe 的 constraints 检查」。

### F. dep 声明对自己依赖的变体约束（不改上游）

原则：上游的构建限制照原样遵守，不打补丁绕过；phprt 在 plan 阶段按声明报错。

**例子**：libzip 1.12.1 `CMakeLists.txt` 第 265～269 行：libzip 是 static 时固定链
`zstd::libzstd_static`。zstd 只有 shared 时 configure 才失败，报 CMake 的错。

**参考 Spack**（packaging guide「Conflicts」「Requires」两节）：包里写
`conflicts("<spec>", when="<spec>", msg=...)` / `requires(...)`，`<spec>` 可以约束自己的
variant（`+shared` / `~shared`）和依赖（`^foo~shared`）。同样的限制在 Spack 里写成：

```python
conflicts("^zstd libs=shared", when="libs=static +zstd", msg="...")
```

Spack 的 libzip 包没有 shared / static variant（只产 shared），所以它没有这条声明。

**phprt 的写法**：复用组件已有的 `conflicts()`（`packages/defs.star` 第 628 行），dep 也能写
`constraints`，`fact.unit` 新增 `"self"`，表示「这个 dep 自己这一份」：

```python
constraints = [
    conflicts(
        id = "libzip-static-zstd-static",
        when = {"variant": "static", "feature": "zstd"},
        fact = {"unit": "self", "dep": "zstd", "variant": "shared"},
        reason = "libzip 1.12.1 CMakeLists.txt 第 265～269 行：libzip 是 static 时固定链 zstd::libzstd_static",
    ),
]
```

- `when`：dep 只能写 `variant`（自己的变体）和 `feature`（自己开了的 feature），都写时同时成立才生效。
- `fact`：这一份 dep 链接到的依赖槽变体不能是哪种。依赖槽必须在它的 `needs` 或该 feature 的 `needs` 里。
- 只校验，不改请求（和组件的 `conflicts` 一样）：在 `variant_requests` 求完变体之后查。
- 报错列出能执行的改法，例如：

  ```text
  error[libzip-static-zstd-static]: dep:libzip 的 static 不能链接 shared 的 zstd（dep:libzip 的约束）
    本次：libzip static（主 unit），zstd shared（--dep zstd=variant:shared）
    原因：libzip 1.12.1 CMakeLists.txt 第 265～269 行：libzip 是 static 时固定链 zstd::libzstd_static
    改法：
      关掉 libzip 的 zstd：--dep 'libzip=feature:[...,-zstd]'
      或 zstd 改 static：  去掉 --dep zstd=variant:shared（和 --runtime-lib 共用时不可行）
      或不装 zip：         --disable-default-component zip
  ```

E 和 F 共用 dep 的 `constraints`、`when` 写法和报错格式，一起实现。

验证：`plan php@8.5 --static --runtime-lib 'libvips@8.19=deps-variant:static' --dep zstd=variant:shared ...`
（带 zip）报上面的错；默认 `--static`、不带 `--static` 两种 plan 不变；单元测试覆盖
`when` 只写 variant、只写 feature、两者都写。

## 3. 顺序和验证

1. A（文档）→ 2. C → 3. D → 4. F + E（dep constraints）。B 见 FEATURE-EXPR.md。
每项：`cargo test --bin phprt`、`tests/runtime_lib.rs`、`check-docs.py`、`check-bundles.py`；
D 的 libenchant 要真实编译；C、E/F 加单元测试。

## 4. 实现记录（2026-12-29）

- A：CONTRACT.md 变体一节（pkg-config `--static` 只给做最终链接的节点）、`src/build.rs` 注释、
  USER.md `--feature=-名字`、VALIDATION.md（`/tmp` 空间）、PLAYBOOK.md（逐个测 feature、核对 build_id）。
- C：`plan` / `install --type=runtime-lib` 第二行 `  feature [...]`（求值后的根库 feature）。
- D：`scripts/check-bundles.py` 加两条：source.toml 空 sha256 警告；`.star` 命令字符串里写死
  `gcc` / `g++` / `clang` 报错（单个词的值、字典 key、按 `ctx["compiler"]` 选的不算）。
  libenchant 第 44 行改成 `$CXX`（缺省 g++）；`--platform-bundle fedora43clang` 下
  `--type=runtime-lib libenchant@2.8` shared / static 都成功，`enchant_hunspell.so` 由 clang 21.1.8 链接。
- E / F：dep 的 `constraints`（`src/recipe.rs` 加载校验，`src/build.rs` `check_dep_constraints`），
  libzip、libvips 各声明规则。`tests/runtime_lib.rs` 加两个测试，`src/recipe.rs` 加加载校验测试。
  `shared_deps_must_be_shared_on_both_sides` 测试按新约束改成关掉 libzip 的 zstd。
