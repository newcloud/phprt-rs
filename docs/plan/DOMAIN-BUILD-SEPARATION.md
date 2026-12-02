# 分层：通用层与领域（专用）层

**状态：方案，未实现。§11 的 `domain` 段方案已落地，见 [DOMAIN.md](../design/DOMAIN.md)；
其余方向仍在讨论。**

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
- 文档：`docs/DOMAIN.md`。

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
- [ ] 结论移入 `docs/`（作为已实现行为），探索记录移至 `docs/history/notes/`，不保留方案文档

---

## 10. 相关文档索引

| 文档 | 关系 |
|------|------|
| `docs/plan/THREAD-SAFETY.md` | ZTS 特性方案；架构问题见本文档 |
| `docs/CONTRACT.md` | recipe 契约，通用字段定义 |
| `docs/FEATURES.md` | 通用 feature 处置规范（领域层不借用它的产品语义） |
| `docs/PRODUCT.md` | 产品 recipe 编写约束；§7 事实归 recipe，行为归领域层 |

---

## 11. 方案：产品域声明 + 段名即 CLI flag

**状态：已按本节落地。现行行为见 [DOMAIN.md](../design/DOMAIN.md)；实现与本文有 4 处偏差，见 11.13。**
本节独立于 §1~§10 的背景与方向，不并入前文；§1~§10 也不因本节改动。

> 一句话：**recipe 只声明「有哪些、每个什么参数」（`domain` 按能力分段）；bundle 声明「默认选哪个」；
> CLI 用段名当 flag 覆盖。段内是数据，产品模块只写「怎么解读」。**

### 11.0 三层来源

同一个选择有三个来源，各管一件事，不能互相兜底：

| 层 | 回答的问题 | 写在哪 |
|---|---|---|
| recipe | **有哪些**：`cli` / `fpm` / `embed` 各自的编译参数；支持哪些 thread-safety | `.star` 的 `domain` |
| bundle | **默认选哪个**：不传参数时装什么 | `.toml` 的 `[sapi] default` / `[thread_safety] default` |
| CLI | **这次选哪个**：用户明确覆盖 | `--sapi=...` / `--thread-safety=...` |

默认值只在 bundle 一处。recipe 不写 `default`，Rust 也不写兜底常量——任何一处多出默认值，
都会和 bundle 打架。bundle 的默认值同样要过段内校验（默认值必须出现在 recipe 声明的名字里）。

### 11.1 已定的规则

1. **身份单点**：`name = "php"` 是唯一产品身份来源。recipe 字段叫 `domain`（不带产品名，
   不用 `domain_php`），通用层按 `name` 路由。`domain` 内按**能力分段**（`sapi`、
   `thread_safety`），段名不是重复产品名，是产品模块给自己的划分。

2. **段名即 flag**：`domain` 的键就是 CLI 段名。php 声明 `sapi` 就出 `--sapi`，nginx 声明
   `modules` 就出 `--modules`。不用 `--domain sapi=...` 这个逃生口。

3. **命令行的 flag 名与 recipe 段名唯一对应**：recipe / bundle 里用下划线（`thread_safety`），
   CLI 用连字符（`--thread-safety`），转换规则就一条：`-` 换成 `_`。

4. **参数留 recipe，模块只写解读**：`--enable-cli`、`--disable-cli`、`bin/php`、`lib/libphp.so`
   都是 recipe 里的数据。php 模块里不出现 `cli` / `embed` 这些字面量，只写「sapi 段的每个
   条目有 flags / disable_flags / artifacts / requires」这条解读规则。

5. **目标条目沿用现有字段名**：`flags` / `disable_flags` / `artifacts` / `verify` /
   `verify_modules` / `entry` / `entry_template` / `config` 都照旧，不借搬家改名成
   `configure` / `disable`。第一步要能对上 golden；「搬入口」和「改数据形状」混在一起，
   diff 就分不清哪条是 bug。

6. **`product.targets` 字段删除**：条目类型仍是 `Target`，但容器换成 `domain.sapi`；
   `--targets` 改名 `--sapi`。

### 11.2 recipe 侧

`defs.star` 的 `product(...)` 加一个参数，通用层不认识它内部：

```python
def product(
        name, series, version = "", url = "", sha256 = "",
        needs = [], deps = {}, bundled = [], bundled_disable = {},
        configure = [], configure_options = {}, features = {},
        make = ["make", "make install"], artifacts = ["bin/php"],
        profile = {}, toolchain = None, desc = "",
        domain = {}):                      # 新增：产品专属声明，按能力分段
    # targets 参数删除：内容搬进 domain 的段里
    return {
        "kind": "product", "name": name, "series": series,
        # ... 其余字段不变 ...
        "domain": domain,
    }
```

```python
# recipes/products/php/8.6.star
TARGETS = {
    "cli":  {
        "flags": ["--enable-cli"],
        "disable_flags": ["--disable-cli"],
        "artifacts": ["bin/php"],
        "verify": ["{tree}/bin/php", "-v"],
        "verify_modules": "{tree}/bin/php -m",
        "entry": "myphp-{series}",
        "entry_template": "entry.sh",
    },
    "fpm":  {
        "flags": ["--enable-fpm"],
        "disable_flags": [],
        "artifacts": ["sbin/php-fpm"],
        "verify": ["{tree}/sbin/php-fpm", "-v"],
        "config": {
            "user":  {"type": "string", "flags": "--with-fpm-user={value}"},
            "group": {"type": "string", "flags": "--with-fpm-group={value}"},
        },
    },
    "cgi":  {
        "flags": ["--enable-cgi"],
        "disable_flags": ["--disable-cgi"],
        "artifacts": ["bin/php-cgi"],
        "verify": ["{tree}/bin/php-cgi", "-v"],
    },
    "embed": {
        "flags": ["--enable-embed"],          # 默认就是 shared，产物 lib/libphp.so
        "disable_flags": [],
        "artifacts": ["lib/libphp.so"],
        "requires": ["cli"],
        "on_fail": error_msg(
            "embed 需要 cli：--enable-embed requires the CLI SAPI，请同时添加 cli：--sapi=cli,embed"
        ),
    },
}

TARGET = product(
    name = "php",
    series = "8.6",
    configure = [...],
    domain = {
        "sapi": TARGETS,
        "thread_safety": {
            "support": ["nts", "zts"],
            # nts 是上游默认，不生成参数；ext_dir 里的 API 号逐版本不同
            "nts": {"flags": [], "ext_dir": "no-debug-non-zts-20240924"},
            "zts": {"flags": ["--enable-zts"], "ext_dir": "no-debug-zts-20240924"},
        },
    },
)
```

三点说明：

- `PhpDomain` 可以开 `deny_unknown_fields`（它只该有 `sapi` / `thread_safety` 两个键）；但
  `sapi` 的值是 `BTreeMap`，**内层不能 deny**——每个 sapi 名字都是合法键。严格检查落在
  条目自己的字段上（现有 `Target` 已经拒绝未知字段）。
- `embed` 依赖 `cli` 是 php 源码里写死的（`sapi/cli/config.m4`：
  `--enable-embed requires the CLI SAPI, do not use --disable-cli with --enable-embed`），
  所以写成 `requires` + `on_fail`，不是 php 模块里的 `if`。`on_fail` 与 tool 的 `on_fail`
  同形，用 `error_msg(...)`。
- 上面这组值只对 8.6 成立，**不能整体复制到别的系列**：7.4 的 `sapi/embed` 产物叫
  `lib/libphp7.so`（`SAPI_SHARED=libs/libphp7.[]so`），且 `sapi/cli/config.m4` 里没有
  「embed 需要 cli」那条检查；7.4 的 ZTS 参数也叫 `--enable-maintainer-zts`，8.0 起才叫
  `--enable-zts`。每个系列的 `TARGETS` / `thread_safety` 仍单独写完整——这也是现有约定
  （targets 逐系列写，不放进 `_profile.star`，不做共享常量）。

### 11.3 bundle 侧

现有 `[targets] default` 改名成 `[sapi] default`；8.6 的默认值加 `embed`；新增
`[thread_safety]`：

```toml
# recipes/bundles/php/8.6.toml
[sapi]
default = ["cli", "fpm", "embed"]

[thread_safety]
default = "nts"
```

`[sapi] default` 是数组，`[thread_safety] default` 是标量，两个段形状不同，解析分开写。

改名波及的地方：

| 位置 | 现在 | 改成 |
|---|---|---|
| `recipes/bundles/php/*.toml` × 9 | `[targets] default` | `[sapi] default` |
| `src/bundle.rs` | `targets_default`、`parse_targets_default`、`[targets]` 报错文案 | `sapi_default` 等 |
| `src/main.rs` | `targets::effective(&bundle.targets_default, ...)` | `sapi_default` |
| `src/recipe.rs` 测试 | `php_bundle_default_targets_are_declared` | 按 `domain.sapi` 校验 |
| `src/targets.rs` | 「bundle 没有 `[targets] default`」 | `[sapi] default` |
| `src/state.rs` | `state.targets` | `state.sapi` |
| `src/marker.rs` | scheme 里 `--targets '...'` | `--sapi '...'` |
| CLI | `--targets` | `--sapi` |

这里有两个真实代价，不是文字替换：

1. **scheme 文本变了 → 所有已装项目的签名变 → 下次 install 会重编一次。**
2. **老 `state.json` 里的 `targets` 键会变成未知键被忽略**，用户显式选过
   `--targets=fpm` 的项目会静默回落到新的 bundle 默认值。要不要 `#[serde(alias = "targets")]`
   兼容读，见 §11.12。

### 11.4 CLI 侧

```bash
phprt install php@8.6                              # 走 bundle：cli,fpm,embed + nts
phprt install php@8.6 --sapi=cli,fpm
phprt install php@8.6 --sapi=cli,embed --thread-safety=zts
phprt install nginx@1.29 --modules=http_ssl,stream
phprt install nginx@1.29 --sapi=cli
# error: nginx 没有 sapi 段（可用：modules）
```

校验分两级，顺序固定：

1. **段名**（通用层）：`--sapi` 合法，是因为 recipe 的 `domain` 里有 `sapi` 键。段名拼错
   在这里拒绝，不进入产品模块。
2. **取值**（产品模块）：`cli` / `fpm` 是否认识、`requires` 是否满足，只有产品模块知道。

顺序不能反：先查名字存在，再查依赖，否则 `--sapi=embd` 会被报成「embd 需要 cli」，
把人带偏。

### 11.5 解析：两遍，不是一层套一层

第一遍只解析通用字段，`domain` 原样留着：

```rust
struct Product {
    name: String,
    series: String,
    // ... 其余通用字段
    domain: Option<serde_json::Value>,   // 通用层不解释内部
}
```

第一遍之后，通用层手里有两样东西：产品身份（`name`）和段名集合（`domain` 的键）。段名集合
用来校验 CLI 的 `--xxx`（`--sapi` 合法，只因 recipe 声明了 `sapi` 段）；`name` 用来选第二遍
的类型。

第二遍整份重解成产品类型，`flatten` 借通用字段：

```rust
// src/domain/php.rs
#[derive(Deserialize)]
struct PhpProduct {
    #[serde(flatten)]
    base: Product,
    domain: PhpDomain,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhpDomain {
    sapi: BTreeMap<String, Target>,       // 键开放：就是 sapi 名字；条目仍用现有 Target
    #[serde(default)]
    thread_safety: Option<TsSection>,
}
```

`Target` 不新增类型，只加 `requires` / `on_fail` 两个字段（其余 `flags` / `disable_flags` /
`artifacts` / `verify` / `verify_modules` / `entry` / `config` 原样）。

要点：

- **必须是整份重解，不能只解析 `domain` 那一小段**。整份重解才能把错误挂到 recipe 文件
  （`<path>: TARGET.domain 不合法`）；starlark 求值后没有行号，`from_value` 解析子段只能
  报「unknown field `sapis`」，不告诉你哪个文件。
- **`flatten` 借通用字段**，通用字段不抄第二遍；所以「解析上的继承」= 类型上借、解析上分两遍。
- 加载期就做第二遍解析（`Php::new`）：错误在加载期出，不会拖到构建中途。实现上产品对象
  只在调用期解析、不缓存；段很小，解析成本可忽略。
- 通用层的**分派与接线**只摸到 `domain` 的键（段名）；段内条目由产品模块解析后自己消费。
  共用规则（`requires` 覆盖、`support` 包含）做成纯函数放在通用层，但**调用方是产品模块**。

### 11.6 通用层：一个分派点 + 两条纯函数

分派按 `name`，用具体类型，不用 `Box<dyn>`：

```rust
// src/domain/mod.rs
enum Domain<'a> {
    Php(php::Php<'a>),
    Nginx(nginx::Nginx<'a>),
    Generic,
}

fn for_product(p: &Product) -> Result<Domain<'_>> {
    match p.name.as_str() {
        // Php::new 里做第二遍解析，失败就是加载期错误
        "php"   => Ok(Domain::Php(php::Php::new(p)?)),
        "nginx" => Ok(Domain::Nginx(nginx::Nginx::new(p)?)),
        // 有 domain 声明却没有解读者 → 报错，不能静默当通用产品
        _ if p.domain.is_some() => bail!("{} 声明了 domain 但没有解读者", p.name),
        _ => Ok(Domain::Generic),
    }
}
```

`Php<'a>` 里是 `product: &'a Product` + 解析好的 `domain: PhpDomain`：通用字段借，段内容自己拥有。

trait 先不抽：现在只有一个分派点，`match` 到具体类型反而保留了穷尽检查。等出现第二个
调用点（比如 `phprt doctor` 也要问 domain）再抽 trait。

通用层提供两条**与产品无关**的纯函数，给产品模块和组件校验共用（调用方是产品模块，不是分派点）：

```rust
/// 选中的名字必须覆盖 `requires`
fn check_requires(entries: &BTreeMap<String, Target>, selected: &[String]) -> Result<()>;

/// 选中值必须在 `support` 里
fn check_support(support: &[String], value: &str) -> Result<()>;
```

`requires` / `support` / `on_fail` 是通用字段名，值是数据；php 模块调用它们时不知道
`embed` / `cli` / `nts` 是什么意思，通用层也不需要知道。

`HookOutput` 的倾向形状（字段去留见 §11.12）：

```rust
pub struct HookOutput {
    pub configure: Vec<String>,        // 追加的 configure 参数
    pub selected: Vec<Target>,         // 选中的条目，artifacts / verify / entry 从里面取
    pub section: &'a str,              // 哪一段（sapi / modules）
}
```

`selected` 直接带条目，比给 `artifacts` / `verify` / `verify_modules` / `entry` 各开一个字段
更省：通用层负责「装到哪、登记 ini、`php -m` 从哪加载」，它只需要消费条目里的值，不解释名字。

### 11.7 php 模块：三个时机

`thread_safety` 是产品 + 每个组件共享的选择，所以 php 模块不是一个 `apply`，而是三个时机：

| 时机 | 干什么 | 数据来源 |
|---|---|---|
| 选择后、构建前 | 校验 sapi 名字、`requires`、`--thread-safety` 取值 | `domain.sapi`、`domain.thread_safety.support` |
| 组件选中时 | 校验组件 `support` 是否包含本次 thread-safety | 组件的 `domain.thread_safety.support` |
| 编译时 | 产品参数、组件额外参数 | 选中的 `thread_safety` 条目 `flags`、组件的同名条目 |

产品和组件的 `thread_safety` 段用同一个形状：`support` 列可选值，每个值下面写自己的
`flags` / `ext_dir`。所以 php 模块只有一条规则「取选中值的条目，把 flags 并进去」，
7.4 的 `--enable-maintainer-zts` 和 8.x 的 `--enable-zts` 都只是数据差异。

组件侧的声明（三种形态，只有第 2、3 种要写）：

```python
# 1) 不写 domain：默认 nts / zts 都支持，不加额外参数
# 2) 只支持 nts：zts 下选到就报错
component(name = "imap", product = "php",
          domain = {"thread_safety": {"support": ["nts"]}})
# 3) 两个都支持，zts 下加参数
component(name = "swoole", product = "php",
          domain = {"thread_safety": {
              "support": ["nts", "zts"],
              "zts": {"flags": ["--enable-swoole-thread"]},
          }})
```

`php.rs` 里依然没有 `cli` / `embed` / `zts` 字面量：它只做「把选中条目的 `flags` 并进列表」
和「按段名取选中条目的 flags」这两件事，具体值全部来自 recipe。

### 11.8 多产品不膨胀

nginx 加进来，通用层一行不改，只加一个模块文件 + `for_product` 一行：

```rust
// src/domain/nginx.rs
// domain = {"modules": {"http_ssl": {"flags": ["--with-http_ssl_module"], ...}, ...}}
```

nginx 没有 `sapi` 段，所以 `--sapi` 对它不合法（通用层按段名集合拒绝），而 `--modules` 合法。
产品之间的差异只体现在「声明了哪些段」，不体现在通用层的分支里。

### 11.9 错误信息

```text
nginx@1.29 没有 sapi 段（可用：modules）
php@8.6 --sapi=ftpm 不认识（可用：cgi, cli, embed, fpm）
php@8.6 --sapi=embed 不满足依赖：embed 需要 cli
        --enable-embed requires the CLI SAPI，请同时添加 cli：--sapi=cli,embed
php@8.6: domain.sapi 里 embed 的 flags 不是数组（line 37 column 20）
bundle php/8.6 [sapi] default 里的 embed 在 recipe 里没有声明
```

### 11.10 与 §2 / §3 / §4.3 的措辞冲突

本节与现有措辞有三处冲突，若采信本节需**收窄原文**（不是推翻）：

| 原文 | 收窄后 |
|---|---|
| §2「生产代码无按产品名分支」 | 组合根 `for_product(name)` 是**受控的、唯一**的产品名分支，只路由到产品模块，不做产品语义判断 |
| §3「为什么不用 `domain` 字段」 | 不用**无载荷的** `domain` 标记（`domain: "php"`）；`domain` 作为产品专属声明的**载荷入口**是允许的，身份已由 `name` 表达 |
| §4.3「按能力拆，不按产品拆」 | **入口**按产品（`name` → 产品模块）；**能力段**按能力拆（`sapi` / `thread_safety` 是 php 模块内部划分） |

### 11.11 落地顺序

| 步 | 动作 | 判据 |
|---|---|---|
| 0 | 存 golden：php 8.6 在 `cli` / `cli,fpm` / `cli,fpm=user:x` / `cli,fpm,cgi` + nginx 的 configure argv、artifacts、verify | 后续每步 diff 为空（除命令行 flag 名） |
| 1 | `defs.star` 加 `domain`；`Product` 加 `domain: Option<Value>`；加载期「有 domain 但无解读者」报错 | 不改 recipe，全部命令输出不变 |
| 2 | 搬门：`targets` 进 `domain.sapi`，删 `product.targets`；bundle `[targets]`→`[sapi]`；`--targets`→`--sapi`；两遍解析 + `PhpProduct` | `--sapi=cli,fpm` 的 configure 与旧 `--targets=cli,fpm` 逐字相同 |
| 3 | 加 `embed`：条目 + `requires`/`on_fail` + 顺序校验 + rpath `lib/*.so`；8.6 的 bundle 默认值加 embed | `--sapi=embed` 报依赖错；`--sapi=cli,embed` 产出 `lib/libphp.so` |
| 4 | `thread_safety` 段：bundle 默认值、`support` 校验、选中值的 `flags`（8.x 是 `--enable-zts`） | `--thread-safety=zts` 下 `php -i \| grep 'Thread Safety'` 显示 enabled |
| 5 | nginx `domain.modules` 第二消费者 | 通用层零改动 |

第 2 步是切割点：**数据不改，只改它从哪个门进来**。这一步做不到「除 flag 名外 diff 为空」，
说明 seam 画错，及时回退。

### 11.12 取舍与已定 / 未决

已定：

1. 参数留 recipe，模块只写解读；`php.rs` 里没有产品参数的字面量。
2. 字段叫 `domain`，段名保留，CLI 段名即 flag，不用 `--domain` 逃生口。
3. 默认值只在 bundle，recipe 和 Rust 都不写；bundle 默认值过同一套段内校验。
4. `embed` 依赖 `cli` 写成 `requires` + `on_fail`，用户只给 `embed` 时报错，不自动补。
5. 校验顺序：段名 → 名字存在 → `requires` → 生成参数。
6. 目标条目沿用现有字段名，不借搬家改名。
7. 分派用 `match` 到具体类型，不用 `Box<dyn>`；trait 等第二个调用点再抽。
8. 先 mod 后 crate：`src/domain/{mod.rs,php.rs,nginx.rs}`，php.rs 超 ~300 行或出现第二产品再拆。
9. 产品和组件的 `thread_safety` 段同形：`support` 列可选值，每个值下面写 `flags`。

落地时定下的（原「未决」）：

- `on_fail` 用固定文案：通用层拼第一行「当前选择 + 缺失项」，recipe 的 `error_msg` 原样
  作为第二行，多选时不改写示例命令。
- 老 `state.json` 的 `targets` / `sapi` 键兼容读，`load` 时并进 `sections.sapi`。
- `embed` 不写 `verify`：`lib/libphp.so` 没有 `-v`；模块比对由同时选中的 `cli` 覆盖。
- 子配置按 `key:value` 拆到通用层，类型和 `{value}` 模板由条目自己的 `config` 声明。
- `verify_modules` 是条目字段，随选中条目一起消费。
- `requires` 保留这个名字，靠类型与组件 feature 的 `requires` 区分（这里是同段名字列表）。

仍未实现：

- 组件的 `domain.thread_safety`（组件声明「只支持 nts」或「zts 下加参数」）。产品侧已
  落地；组件侧留到有第一个真实需求时再加。

### 11.13 实现与本章的偏差

1. **`thread_safety` 没有 `ext_dir`**。扩展产物一律按 `lib/php/extensions/*/` 通配匹配，
   ini 里写 `extension=名字.so`，PHP 按自己编译时的目录找，不需要把 API 目录号写进 recipe。
2. **state 用 `sections`**（段名 -> 选择），不是 `sapi` 专用字段。旧的顶层 `targets` /
   `sapi` 键在 `load` 时按 `sapi` 段读取，写回只写 `sections`；`thread_safety` 是标量，
   单独存。
3. **多了 `modules` 段**。nginx 用它声明可选的编译模块（`--with-http_ssl_module` 等），
   验证了「加产品只加模块文件 + `for_product` 一行」：`src/domain/nginx.rs` 不碰通用层。
4. **`on_fail` 是多行文案，不做动态拼接**。第一行由通用层拼「当前选择 + 缺失项」，第二行
   原样打印 recipe 的 `error_msg(...)`；固定文案里写了示例命令，多选时不改写。
