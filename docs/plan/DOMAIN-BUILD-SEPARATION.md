# 分层：通用层与领域（专用）层

**状态：方向已定，seam 待 Spike 定位（未实现）**

> **核心原则：每个产品都有自己一套没法通用的东西，给它一个专用层，比把所有人都
> 塞进同一套兼容约束里更省、也更清楚。**
>
> 通用层只做真正通用的执行（Cmd / Step / 签名 / 执行），产品专属的**行为**归领域层
> （domain），不进通用 schema，也不硬塞进通用 feature/requires。
> 解耦是目的，「通用」只是手段——把「必须通用」当约束，代码反而绕得更复杂。
>
> **领域层不只有 build**：它是产品专属行为的家，build（ZTS、SAPI targets、扩展目录
> ABI）只是其中一类；还可能放运行时镜像、默认配置（如 php.ini）、安装后动作、运行时
> 布局（rpath / lib_dir）等。需要代码的用领域 crate，能声明的用 recipe / profile。

---

## 1. 用户的起点

> 当前只有 php nginx，添加 nginx 很大问题是因为用于防止开发时把 php 构建逻辑给固化到 rust 代码中，写成一个耦合度高的代码。但很多配置构建方式是独有的，这时又不能不去写说有耦合的代码，这里是否要分层了，把通用的 recipe 中声明与非通用的声明写成一个使用域，如在 recipe 声明中指明 `domain:php thread_safety`。把 rust 代码分成 crate 通用的 build 与产品化的 build。

**关键点：**

- 担心 PHP 专属逻辑（如 ZTS、embed、扩展机制）渗入通用 Rust 代码
- 承认「独有的配置构建方式」客观存在，不能假装通用
- 结论落在**分层**：通用 build + 专用（能力）build；不是往通用 schema 加字段，
  而是给产品行为一个诚实的家
- 分层的目标是**解耦**，不是「通用」；通用是手段，不是约束

---

## 2. 现有代码验证结果（已实测）

| 断言 | 验证结果 | 证据位置 |
|------|----------|----------|
| 生产代码无「按产品名分支」 | ✅ 成立 | 14 处 `name == product` 均为通用身份比较（`meta.kind == Kind::Product && meta.name == product`），唯一 `starts_with("php")` 是旧路径防呆 |
| 产品 configure 能直接吃 CLI 值 | ❌ 不成立 | `Ctx` 仅含 `{tree, build, prefix}`（render.rs:104-108），产品 configure 是静态列表 |
| 产品 feature 机制已存在 | ✅ 成立 | `apply_product_features` 合并 feature 的 `configure/configure_options/needs`（recipe.rs:2413），bundle 顶层 `features = [...]` 可选中 |
| ZTS 能否纯走现有 feature 表达 | 🔴 未验证 | 产品 feature 只合并到产品自己；扩展侧追加参数、add 兼容性校验能否只靠组件 feature + requires + feature_available 表达，**没跑过** |

**结论**：通用层已经把「通用编排 + 数据驱动」做到了产品 feature 这一层。但「产品级
ZTS 能走 feature、组件级差异待验证」这件事本身，说明产品专属行为正在被压进通用
feature / requires 里——这正是要避免的「兼容约束式」开发。按分层原则，ZTS（含组件级
差异）应归 PHP 领域层；通用 feature 不该为此学 PHP 语义。seam 的具体形状由 Spike 定。

---

## 3. 为什么不用 `domain` 字段

用户最初设想 `domain:php thread_safety` 显式标记。讨论后不采用：

| 语义 | 含义 | 结论 |
|------|------|------|
| **产品域**（php / nginx） | 「这个配置属于 PHP 产品」 | 已由 `产品@系列` / component 的 `product = "php"` 隐含表达，加字段是同义词重复 |
| **能力实现域** | 「thread-safety 能力的实现归 PHP」 | 归领域层（capability crate）表达，不是 recipe 里的一个标记字段 |

`domain` 标记只解决「一眼看出这是 PHP 专属」，不解决「这个行为放哪、怎么执行」。真正
要的是**领域层**：一个能承载 PHP 行为（ZTS / embed / 扩展目录 ABI / ini）的地方，而不是
往通用 schema 里贴标签。

---

## 4. 领域层的形状（待 Spike 细化）

领域层是产品专属行为的家，**不只有 build**。build（ZTS、SAPI targets、扩展目录 ABI）
只是其中一类，还有（举例，不穷尽）：

| 类别 | 现有落点 | 例子 |
|------|----------|------|
| build | `targets` / `verify_modules` / `entry_template` | ZTS、SAPI targets、扩展目录 ABI |
| 运行时 | product profile 的 `runtime` | lib_dir、rpath |
| 配置 | `post_install` / 组件 ini | 默认 php.ini、CA bundle |
| 安装后 | product profile 的 `post_install` | ensure_dir、write_file、copy_ca_bundle |
| 镜像 | 未实现（`plan/RUNTIME-IMAGE.md`） | 把安装树打包成运行时镜像 |

这些现在散在 `product()` / `product_profile` 的通用字段里，是「通用侵蚀」的现存案例。
领域层把它们（以及未来的新行为）收拢到一处：需要代码的用能力 crate，能声明的用
recipe / profile。

### 4.1 通用层不变式

- `crates/build`：Cmd / Step / 签名 / 执行，永不懂产品。
- 通用 `Target` schema 不新增 `thread_safety` 这类产品字段。
- 通用 `requires` 不为产品行为扩展语义。现有 `requires.product` 只支持「必须是这些
  系列」，不支持「产品 feature 已启用」这类 PHP 专属概念——不扩它，让它保持通用。
- 现有 `targets`（cli / fpm / cgi）已经是 PHP SAPI 概念渗进通用层的**历史案例**：
  nginx 没有 `targets`；`src/targets.rs` 解析的 `fpm=user:...,group:...,tags:...`
  是 PHP-fpm 专属。分层后 SAPI 归领域层，通用层只留「一个产品产出多份产物」这种
  真正通用（且已被第二个产品用到）时的最小抽象。

### 4.2 领域层承载的行为（以 PHP 为例）

| 行为 | 现状 | 归领域层后 |
|------|------|-----------|
| SAPI targets（cli / fpm / cgi 的 `--enable-*` + entry 模板 + verify_modules + fpm user/group） | 已作为通用 `targets` 字段 + `src/targets.rs` 存在 | PHP 领域层的「SAPI」能力 |
| ZTS / NTS（`--enable-zts`） | 想塞进产品 feature 或 `product()` 字段 | PHP 领域层内部产生参数 |
| 组件级 ZTS 差异（swoole 加参数、imap 拒绝 zts） | 想扩展通用 `requires` | PHP 领域层的兼容性校验 |
| 扩展目录 ABI（`no-debug-non-zts-*`） | 散在通用逻辑 | 领域层按 ZTS/NTs 决定目录名 |
| embed SAPI（`libphp.so`） | 想当通用 target | 领域层的 target 定义 |

### 4.3 跨产品共享的能力

带 ABI 后缀的动态扩展目录（PHP `ext/`、CPython SOABI、Ruby gem）是同一能力，PHP / CPython
/ Ruby 共用；不按产品各写一遍。ZTS 才是 PHP 独有。这决定了拆的是**能力**，不是产品。

---

## 5. Spike 验证计划（定 seam，不改方向）

方向已定（§8）。Spike 只回答「seam 画在哪、领域层多厚」。按「先抽现有的、再套新的」
的顺序，避免在一个还没实现的新特性上猜 seam。

### 5.1 Spike 1：把 `target`（SAPI）抽进领域层

`target`（cli / fpm / cgi）是**已经存在**的 PHP 专属行为，比 ZTS 更早、更根深。先在
现有代码上验证 seam，抽完 `target` 后 ZTS 顺着同一个 seam 挂进来。

目标：回答「多产物构建」是通用概念还是 PHP SAPI 概念，seam 画在哪。

**现状盘点**：

- recipe 声明：`products/php/*.star` 的 `TARGETS`（cli/fpm/cgi）。
- 通用 schema：`Target.targets`（`BuildTarget`：flags / disable_flags / artifacts /
  verify / verify_modules / entry / entry_template / config）。
- 通用 Rust：`src/targets.rs`（parse / effective / validate / apply / canonical /
  scheme / digest / display）、`src/build.rs`（build / verify / entry）、
  `src/state.rs`（state.targets）、`src/plan.rs`、`main.rs`（`--targets` CLI）。
- 文档：`docs/TARGETS.md`。

**通用 vs PHP 专属**：

- 通用：flags / disable_flags / artifacts / verify / config（typed string/list），
  以及选择解析、校验、签名、state 这套机制。
- PHP 专属：`verify_modules`（`php -m`）；`entry_template` 目前只有 PHP 用（nginx
  `entry=""`）；SAPI 目标名 cli/fpm/cgi/embed 与 `--enable-*`（这些已在 recipe，位置对）。

**步骤**：

| 步骤 | 动作 | 通过标准 |
|------|------|----------|
| 1 | 把 `verify_modules`（及 `entry_template` 的去留）从通用 target schema 挪进领域层 | 通用 `BuildTarget` 不再有 PHP 专属字段 |
| 2 | 试假设 A（改动最小）：`targets` 机制留在通用层，只抽 PHP 专属字段 | 剩下的 `targets` 干净、nginx 可复用 |
| 3 | 若 A 后仍残留 PHP 味（如 target 名/验证语义缠在通用层），转假设 B：整个 `targets` 概念挪进领域层 | 通用层只留「跑构建步骤、产出 artifact」 |
| 4 | 回归：nginx 构建不触发 targets/SAPI；PHP cli/fpm/cgi 的 build / verify / entry / state / scheme 全不变 | 现有 `tests/local-ci.sh` + `--targets` 用例通过 |

### 5.2 Spike 2：ZTS 顺着同一 seam

Spike 1 定下 seam 后，ZTS 作为第一个「新特性」用它挂进来（不是再猜一遍）：

| 步骤 | 动作 | 通过标准 |
|------|------|----------|
| 1 | 产品级 ZTS 在领域层内部产生 `--enable-zts`（先不决定声明还是代码） | 生成 configure 含 `--enable-zts` |
| 2 | CLI `--thread-safety=zts` 路由到 PHP 领域层，而非通用层 | main.rs CLI 解析 |
| 3 | `nginx@1.29 --thread-safety=zts` 报「无此能力」，非 `if name=="php"` | 验证报错路径 |
| 4 | 组件级 ZTS（swoole 加参数、imap 拒绝 zts）在领域层校验 | 领域层校验逻辑 | 🔴 **关键口** |
| 5 | 全程通用层无新增 `== "php"` / `match product`；产品行为只在领域层 | `grep` 验证 |

**Spike 只回答「领域层多厚、seam 画在哪」**，不回答「要不要分层」——方向已定。第 4 步
「组件级差异纯声明能否表达」只影响领域层内部用声明还是代码，不影响「归领域层」这个归属。

---

## 6. 领域层怎么拆

拆的是**能力**（capability），不是产品。产品只是能力的组合消费者。

| 场景 | 判据 | 拆法 |
|------|------|------|
| 产品有通用机制表达不了的行为（ZTS、embed、扩展目录 ABI） | 通用 schema / feature 承载不了，或硬塞会让通用层学产品语义 | 能力 crate（如 `build-php-ext`），通用层只通过 trait 调用 |
| 产品需要完全不同的构建流水线（交叉编译、镜像构建） | 通用 `Cmd/Step` 覆盖不了 | 新 crate 实现 `BuildEngine` trait，产品 recipe 声明 `engine = "php-ext"` |
| 跨产品共享非通用逻辑（PHP/CPython 的扩展 ABI 目录） | 重复代码 > 阈值、且难以声明化 | 能力 crate 复用，不按产品各写一遍 |

**两个反模式**（分层要同时避开它们）：

1. **通用侵蚀**：把产品参数加进通用 schema（`thread_safety` 进 `product()`、
   `verify_modules` 进 `targets`）——通用层越来越产品味，nginx 背了一堆无关字段。
2. **通用硬塞**：拒绝专用代码，硬用通用 feature / requires 表达产品行为（`requires`
   去学「产品 feature 已启用」）——通用层没变瘦，产品逻辑伪装成通用能力。

正确形态是「通用层 + 领域层」：产品行为归领域层，通用层只做真正通用的执行。

---

## 7. 决策：Spike 定 seam 细节，不定方向

```
                    ┌────────────────────────────┐
                    │ 组件级 ZTS 能否纯声明表达？ │
                    └───────────┬────────────────┘
                                │
              ┌─────────────────┴─────────────────┐
              ▼                                   ▼
           能（声明足够）                      不能（需代码）
              │                                   │
              ▼                                   ▼
  ┌──────────────────────────┐    ┌──────────────────────────────┐
  │ 领域层仍存在，但更薄      │    │ 领域层直接写代码              │
  │ - 行为/ABI/ini 归领域层   │    │ - 不进通用层、不扩展 requires │
  │ - 参数生成仍用声明        │    │ - 通用层只通过 trait 调用     │
  └──────────────────────────┘    └──────────────────────────────┘
```

两种结果都**不改变**「分层 + 领域层」的方向，只影响领域层的厚度。

---

## 8. 方向（已定）

1. **分层是目标，不是最后手段**：通用层（`crates/build`）只做 Cmd / Step / 签名 /
   执行，永不懂产品；产品专属**行为**进领域层（domain），按需挂。领域层不只 build，
   还承载运行时、配置、安装后、镜像等（§4）。
2. **产品参数不进通用 schema**：`thread_safety` 这类 PHP 专属概念不写进 `product()` /
   `Target` 的通用字段，也不硬塞进通用 feature/requires；它归 PHP 领域层。
3. **按能力拆，不按产品拆**：带 ABI 后缀的动态扩展目录（PHP `ext/`、CPython SOABI、
   Ruby gem）是同一能力，跨产品共用；ZTS 才是 PHP 独有。
4. **待 Spike 定的是 seam**：领域层的 trait 最小接口、通用层不变式、第一个要抽的
   行为（建议先从 `target` 开始，见 §5.1），靠跑出来，不靠拍脑袋。

---

## 9. 后续动作

- [ ] Spike 1：把 `target`（SAPI）抽进领域层，定下 seam（先抽现有的）
- [ ] Spike 2：ZTS 顺着同一 seam 挂进来（再套新的）
- [ ] 确定第一个能力 crate（先 `php-ext`，承载 SAPI targets + ZTS + embed + 扩展目录 ABI + ini）
- [ ] 结论移入 `docs/`（作为已实现行为），探索记录移至 `docs/notes/`，不保留方案文档

---

## 10. 相关文档索引

| 文档 | 关系 |
|------|------|
| `docs/plan/THREAD-SAFETY.md` | ZTS 特性方案；架构问题见本文档 |
| `docs/CONTRACT.md` | recipe 契约，通用字段定义 |
| `docs/FEATURES.md` | 通用 feature 处置规范（领域层不借用它的产品语义） |
| `docs/PRODUCT.md` | 产品 recipe 编写约束；§7 事实归 recipe，行为归领域层 |
