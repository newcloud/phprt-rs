# LTO 产物的 Strip：保留 LTO 内容，按成员格式处理

状态：已完成（2026-12-25）。现行规则见 `docs/design/CONTRACT.md` 的 LTO 策略。

取代 `feb97ad` 的 `self_static_strip`（按编译器族决定 `lto = "self"` 时是否 Strip 静态库），
见下文方案对比 B。

## 问题

`install greatsql@8.4 --toolchain clang --lto` 报：

```text
error: strip .phprt/greatsql-8.4.4-5/lib/libcoredumper.a 失败：/usr/bin/llvm-strip: error:
'.../libcoredumper.a(coredumper.c.o)': The file was not recognized as a valid object file
```

GreatSQL 声明 `lto = "self"`，上游 `WITH_LTO` 在 Clang 下只加 `-flto`，`.o` 是纯 LLVM
bitcode。bitcode 不是 ELF，`strip` / `llvm-strip` 都处理不了，于是报错。

## 目标

- `--lto` 是用户意图：要 LTO。装出的 `.a`（依赖前缀和产品树都一样）要能继续参与
  使用方的 LTO 链接，LTO 内容不能被 Strip 删掉，也不能因为 Strip 让安装失败；
- Strip 只负责让产物更小，不改变产物的构建形态；
- 规则不随产品、编译器族、`lto` 方式、所在位置变化。

纯 bitcode 的 `.a` 是合格的 LTO 产物：做 LTO 链接的使用方正好读 bitcode。它不能被
不开 LTO 的使用方链接，这是上游选择 slim 对象的结果，和用户要 LTO 的意图不冲突，
phprt 不报错、也不替上游补 `-ffat-lto-objects`。

## 规则

开 LTO 时，`.a` 按成员格式处理，不按编译器族、`lto` 方式或位置区分：

| 成员格式 | 处理 | 原因 |
| --- | --- | --- |
| ELF（普通对象、GCC fat / slim、Clang fat） | `--strip-debug`，保留 `.gnu.lto_*` / `.llvm.lto` | 现行 `LTO_STATIC_ARGS` 规则 |
| LLVM bitcode（文件头 `BC\xC0\xDE`） | 不处理 | 不是 ELF，Strip 工具不认；内容本身就是 LTO 数据 |

- 整个归档的成员都是 ELF：照常 `--strip-debug`。
- 归档里有 bitcode 成员：整个归档不 Strip，构建日志写一行原因（归档路径、bitcode
  成员数）。混合归档里的 ELF 成员因此保留调试信息，见已知限制。
- 可执行文件和共享库照常按配置 Strip。
- LTO 关闭时不变：按配置的 `static_library_args`；这时出现 bitcode 成员照样报错
  （没开 LTO 却产出 bitcode，说明构建有问题）。

成员格式是检查构建产物得到的事实，不是根据声明推测上游行为；按文件格式决定能否
处理，也是 Strip 工具本身的边界。

## 实现

1. 撤掉 `feb97ad` 的 `self_static_strip`：
   - `packages/toolchain.toml` 删除两处字段和注释；
   - `src/lto.rs`：`Recipe.self_static_strip`、解析、未知字段提示、`identity_text`
     中的 `self_static_strip=`、`static_strip()` 推导及其测试；
   - `src/render.rs`：节点字段 `static_strip`、`STATIC_STRIP_SKIP_REASON` 及文本输出
     （是否跳过要到构建后才知道，plan 阶段不显示）；
   - `tests/compiler_policy.rs::self_lto_skips_static_strip_only_for_clang`；
   - `packages/product/greatsql/greatsql.star` 中对应注释。
2. `src/strip.rs`：`StaticMode` 只保留 `Configured`（LTO 关闭）和 `LtoKeep`（LTO 开启）。
   `LtoKeep` 时先读归档成员头（解析 ar 格式，不解包），有 bitcode 成员就跳过该归档
   并记日志，否则 `--strip-debug`。两处调用都由 `Effective.enabled` 推出，
   `lto = "self"` 与注入方式一致。
3. LTO 身份去掉 `self_static_strip=` 后，`lto = "self"` 节点会重建一次。

### 判断开销

每个成员只读 60 字节 ar 头和内容开头 4 字节，按头里的 size 跳到下一个成员，不读
成员内容。Python 原型扫描本机 `.phprt` 下 445 个 `.a`（24522 个成员，968 MB）：冷
缓存 1.5 s（读盘为主），热缓存 51 ms；对比 `strip --strip-debug` 一个 54 MB 的 `.a`
要 70 ms。实际只扫刚构建完的单个节点前缀，文件通常在页缓存里，开销可以忽略。

## 方案对比

讨论过程中考虑过的做法，按顺序记录，供之后分析：

| # | 方案 | 判断依据 | GreatSQL + Clang + `--lto` | 问题 | 结论 |
| --- | --- | --- | --- | --- | --- |
| A | 开 LTO 时所有 `.a` 一律 `--strip-debug`（`1238623` 的规则） | 只看 LTO 是否开启 | `llvm-strip` 报错，安装失败 | 默认 `.a` 成员都是 ELF；上游自管 LTO 时不成立 | 被问题推翻 |
| B | `self_static_strip`：编译器族能力表声明 `lto = "self"` 时能否 Strip（`feb97ad`） | recipe `lto` 声明 × 编译器族 | clang 跳过，安装成功 | 用编译器族猜成员格式：Clang 上游带 fat 时白白跳过；GCC slim 能 Strip 但库不能非 LTO 链接；新增编译器族要先猜一个值 | 判断依据错，撤掉 |
| C | 按位置：依赖前缀保留 LTO 段，产品树删除 LTO 段（Fedora / Gentoo 发包做法），并要求上游 fat | 文件所在位置 | 需要 recipe 补 `-ffat-lto-objects` | 用户显式 `--lto`，产品树 `.a` 删掉 LTO 段后使用方不能再做跨库 LTO，与意图相反 | 否决 |
| D | 保留 LTO 段，要求 LTO 产物必须 fat，纯 bitcode / slim 报错 | 成员格式 | 报错，除非 recipe 补 fat 参数 | 纯 bitcode 本身是合格的 LTO 产物，报错与要 LTO 的意图冲突；还要改上游构建 | 否决 |
| E | 保留 LTO 内容，按成员格式处理：ELF 成员 `--strip-debug`，含 bitcode 成员的归档跳过，原因写进节点构建日志 | 成员格式（构建产物事实） | 跳过 bitcode 归档，安装成功，LTO 内容保留 | 混合归档的 ELF 成员保留调试信息；纯 bitcode `.a` 只能被同版本或更新的 LLVM 做 LTO 链接 | **采用** |

E 与外部做法的关系见下一节：“先判断格式再交给 Strip”与 Fedora 一致；“保留 LTO 段”
是 phprt 按用户意图的取舍；“只跳过认出的 bitcode、其他失败照样报错”比 Nix 的
“strip 失败一律忽略”更严格。

## 外部做法

查到的发行版都不是“检测到 bitcode 就跳过”，而是先保证 fat 对象，再在安装时删掉 LTO
内容，因为它们面向不开 LTO 的未知使用方：

| 平台 | 做法 | 来源 |
| --- | --- | --- |
| Fedora | `brp-strip-lto` 用 `eu-elfclassify` 只挑出 ELF 可重定位对象和 `.a`，删除 `.gnu.lto_*` / `.gnu.debuglto_*` / `.llvm.lto`；之后 `brp-strip-static-archive` 对 `file` 识别为 ar 归档的文件做 `strip -g` | 本机 `/usr/lib/rpm/redhat/brp-strip-lto`、`/usr/lib/rpm/brp-strip-static-archive` |
| Fedora 39 及更早 | Clang LTO 产出纯 bitcode，`brp-llvm-compile-lto-elf` 把 bitcode 编回 ELF；LLVM 18 起改用 fat LTO 后不再需要 | [Changes/LLVM-18](https://fedoraproject.org/wiki/Changes/LLVM-18) |
| Gentoo | `dot-a.eclass`：`lto-guarantee-fat` 补 `-ffat-lto-objects`，安装后 `strip-lto-bytecode` 删 LTO 内容（GNU `strip -R .gnu.lto_*`，LLVM `llvm-bitcode-strip -r`）；邮件说明 Fedora、openSUSE、Debian/Ubuntu 也这样做 | [gentoo-dev 补丁](https://public-inbox.gentoo.org/gentoo-dev/e57d41ec67dce066f690d3978f7be820297a5b8c.1746216825.git.sam@gentoo.org/t/) |
| Gentoo（早期） | prestrip 破坏 LTO 静态库；当时的绕法是 `FEATURES=nostrip`、`-ffat-lto-objects` 或重跑 `gcc-ranlib` | [bug 603594](https://bugs.gentoo.org/603594) |
| Nix | `strip.sh` fixup 钩子对 `lib` / `bin` 等目录所有文件逐个 `strip -S -p`，不判断格式；单个文件失败时 xargs 返回 123，钩子把它当作“有些文件不能 strip”忽略；之后对 `.a` 重跑 `ranlib`。包级退路 `dontStrip`、`stripExclude` | [nixpkgs strip.sh](https://github.com/NixOS/nixpkgs/blob/master/pkgs/build-support/setup-hooks/strip.sh) |
| Spack | 安装时默认不 strip；只在 `spack containerize` 的 `strip: true` 下，对 `file -i` 识别为 executable / archive / sharedlib 的文件做 `strip -s` | [spack 手册 containers 一节](https://manpages.opensuse.org/Tumbleweed/spack-man/spack.1.en.html) |

与本方案的关系：

- “先看文件格式再决定能否 strip”有先例：Fedora 用 `eu-elfclassify` 和 `file` 过滤，只把
  识别出来的格式交给 strip。
- 没找到“开 LTO 时保留 LTO 段装出去”的先例。phprt 保留，是因为用户显式要 LTO，产物
  要给同工具链的使用方继续做 LTO；这是 phprt 自己的取舍。
- 没找到“遇到纯 bitcode 就跳过”的显式先例。发行版要么保证 fat（Gentoo、新 Fedora），
  要么把 bitcode 编回 ELF（旧 Fedora）。Nix 的效果最接近：strip 失败的文件被忽略、
  原样保留，但它不区分原因，任何文件 strip 失败都吞掉。本方案只对认出的 bitcode
  跳过，其他 strip 失败照样报错。

## 实现前要验证

- ar 成员头解析覆盖 GNU 长文件名表（`//`）、符号表（`/`、`/SYM64/`）和 thin archive；
  llvm-ar 与 gcc-ar 生成的归档都要测。
- 用 GCC / Clang LTO 各跑一次 PHP 8.5 与 nginx 全量构建，确认没有归档被误判跳过。

## 测试

- `src/strip.rs` 单元测试：
  - fat 归档保留 LTO 段、去掉调试信息，开 LTO 能链接（现有用例）；
  - 纯 bitcode 归档跳过，文件不变；
  - bitcode 与 ELF 混合归档整体跳过；
  - LTO 关闭时遇到 bitcode 成员报错。
- 实测：GreatSQL `--toolchain clang --lto --parallel 8` 安装通过，`lib/*.a` 的
  bitcode 未被改动，用 `libmysqlclient.a` 开 Clang LTO 链接一个最小客户端成功；
  GreatSQL GCC LTO 安装通过，`.a` 去掉调试信息并保留 `.gnu.lto_*`。
- 记录放 `tests/ci/history/<时间戳>-lto-strip-artifacts/`。

## 已知限制

- 纯 bitcode 的 `.a` 只能被同版本或更新的 LLVM 做 LTO 链接；不开 LTO 或用 GCC 的
  使用方链接不了。要改变这一点只能改上游的 LTO 参数，本方案不做。
- 混合归档里的 ELF 成员保留调试信息。要去掉只能解包、逐个 Strip 再重新打包，
  目前没有需要这样做的产品。

## 落地后同步

- `docs/design/CONTRACT.md`：`lto` 字段中 `"self"` 的 Strip 说明改为本规则，删除
  `self_static_strip`。
- `docs/design/TOOLS.md`：能力表字段列表删除 `self_static_strip`。
- `docs/manual/USER.md`：LTO 段与 Strip 段的静态库规则改为按成员格式处理，写明
  bitcode 归档跳过的日志；删除能力表示例里的 `self_static_strip` 和 plan 的 `strip`
  行说明。
- 本文移到 `docs/history/completed/`，更新 `docs/README.md` 索引。
