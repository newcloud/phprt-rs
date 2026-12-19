# PHP 线程安全（ZTS/NTs）支持方案

**状态：产品侧与组件约束已落地。产品侧 `domain.thread_safety` + `--thread-safety`
见 [DOMAIN.md](../design/DOMAIN.md) §4；组件侧用 `constraints = [conflicts(...)]` 的
`fact.thread_safety` 声明禁止的线程模型，已用于 `parallel`。§3~§8 是重写前的旧做法
（包括 `thread_safety_support` 字段），仅作历史背景，不再执行。**

> 已落地的部分：
> - 产品 recipe 用 `domain.thread_safety` 声明 `support` 和每个取值的 `flags`；
> - 默认值在 bundle 的 `[thread_safety] default`，CLI 用 `--thread-safety` 覆盖；
> - state 的 `thread_safety` 单独存，参与方案指纹；
> - 7.4 的 `--enable-maintainer-zts` 与 8.x 的 `--enable-zts` 只是 recipe 数据差异；
> - `embed`（§9）已作为独立的 sapi 条目落地，和线程安全无关；
> - 组件用 `conflicts(fact = {"unit": "parent", "thread_safety": "nts"})` 声明禁止的
>   线程模型，在 `plan::resolve` 求解阶段校验，不改写选择，`remove` 仍允许移除；
>   `parallel` 1.2.16 只支持 ZTS，NTS 上报 `error[parallel-zts]`，ZTS 上已实测构建。
>
> 仍未实现：`zts` 下给组件追加额外 configure 参数等其它线程安全能力；需要时再按
> 现有 recipe 能力设计，不提前扩展。

---

## 1. 背景与目标

- PHP 有 **ZTS（Zend Thread Safety）** 与 **NTS（Non-Thread Safety）** 两种构建模式
- `--enable-zts` 配置选项控制是否启用线程安全
- ZTS 产物主要用于：`libphp.so`（Apache `mod_php`）、FrankenPHP、ePHPm 等嵌入式/多线程 SAPI
- NTS 是默认模式，用于 php-fpm、php-cli 等进程模型
- **nginx、cpython 等非 PHP 产品没有 ZTS/NTs 概念**，本参数仅针对 PHP 产品

---

## 2. CLI 设计

### 2.1 参数定义

```bash
phprt install php@8.6 --thread-safety=zts
phprt install php@8.6 --thread-safety=nts
```

- **仅当目标是 `php@系列` 时生效**
- 非 PHP 产品使用该参数直接报错：
  ```
  error: --thread-safety 仅支持 PHP 产品，nginx@1.29 不支持
  ```

### 2.2 默认值

- 不传 `--thread-safety` → 等同 `--thread-safety=nts`
- 产品 recipe 的 `thread_safety` 字段默认 `"nts"`
- bundle 不设置默认值，由产品 recipe 决定

---

## 3. 产品 Recipe 变更

在 `recipes/products/php/<系列>.star` 中新增字段：

```python
TARGET = product(
    name = "php",
    series = "8.6",
    thread_safety = "nts",   # 仅 PHP 有此字段：nts | zts
    bundled = BUILTIN_EXTS,
    bundled_disable = BUILTIN_DISABLE,
    configure = [...],
    ...
)
```

| 值 | 含义 | 传给 PHP configure 的参数 |
|----|------|--------------------------|
| `nts` | 非线程安全（默认） | 无额外参数 |
| `zts` | 启用线程安全 | `--enable-zts` |

- 该字段**仅 PHP 产品 recipe 使用**，nginx 等产品不写
- 进入构建签名：`thread_safety` 变化触发 PHP 重编
- `target(ctx)` 中读取并注入到产品 configure 参数

---

## 4. 组件 Recipe：声明 ZTS/NTs 支持

PHP 扩展需声明是否支持 ZTS/NTs，以及两者编译参数的差异。

### 4.1 扩展 Recipe 新增字段

```python
def target(ctx):
    self = ctx["self"]
    return component(
        name = "swoole",
        product = "php",
        source = "external",
        modes = ["shared"],
        thread_safety_support = {
            "zts": True,
            "nts": True,
        },
        thread_safety_configure = {
            "zts": ["--enable-swoole-thread"],
            "nts": [],
        },
        needs = ["libcurl", "openssl"],
        ...
    )

TARGET = target
```

| 字段 | 类型 | 必填 | 说明 |
|------|------|------|------|
| `thread_safety_support` | `dict[str, bool]` | 否 | `"zts"` / `"nts"` → 是否支持；缺省视为全支持 |
| `thread_safety_configure` | `dict[str, list[str]]` | 否 | 按模式追加的 configure 参数；缺省不追加 |

### 4.2 常见扩展支持矩阵（参考，实际以 audit 为准）

| 扩展 | ZTS | NTS | 备注 |
|------|-----|-----|------|
| swoole | ✅ | ✅ | ZTS 需 `--enable-swoole-thread` |
| openssl | ✅ | ✅ | 核心扩展 |
| curl | ✅ | ✅ | 核心扩展 |
| mbstring | ✅ | ✅ | 核心扩展 |
| gd | ✅ | ✅ | 核心扩展 |
| redis | ✅ | ✅ | |
| mongodb | ✅ | ✅ | |
| igbinary | ✅ | ✅ | |
| msgpack | ✅ | ✅ | |
| parallel | ✅ | ❌ | **仅 ZTS**（需 PHP 8.0+ ZTS） |
| pthreads | ✅ | ❌ | **仅 ZTS**（已停维） |
| imap | ❌ | ✅ | **仅 NTS**（c-client 不支持线程） |
| xdebug | ✅ | ✅ | |
| apcu | ✅ | ✅ | |
| yaml | ✅ | ✅ | |
| uuid | ✅ | ✅ | |
| amqp | ✅ | ✅ | |
| rdkafka | ✅ | ✅ | |
| ssh2 | ✅ | ✅ | |
| protobuf | ✅ | ✅ | |
| memcached | ✅ | ✅ | |
| imagick | ✅ | ✅ | |

> ⚠️ 以上仅供参考，`phprt audit` 时必须以上游 `config.m4` / `configure --help` 为准。

---

## 5. 求解阶段约束（Solver）

在 `src/bind.rs` / `src/recipe.rs` 中增加约束检查：

```rust
// 伪代码
fn check_thread_safety(product_name: &str, requested: Option<ThreadSafety>, components: &[ComponentSpec]) {
    if product_name != "php" {
        if requested.is_some() {
            error!("--thread-safety 仅支持 PHP 产品");
        }
        return;
    }

    let effective = requested.unwrap_or(ThreadSafety::Nts);

    for comp in components {
        if let Some(support) = comp.recipe.thread_safety_support {
            if !support.get(&effective).copied().unwrap_or(true) {
                error!("组件 {} 不支持 thread-safety={}", comp.name, effective);
            }
        }
    }
}
```

- 只在产品为 `php` 时执行
- 遍历本次方案里所有组件，检查 `thread_safety_support`
- 不支持时报错，阻止构建

---

## 6. 配置参数注入

### 6.1 产品级：PHP 本体

在 `products/php/<系列>.star` 的 `target(ctx)` 中：

```python
def target(ctx):
    thread_safety = ctx.get("thread_safety", "nts")
    extra = []
    if thread_safety == "zts":
        extra.append("--enable-zts")
    return product(
        ...,
        configure = base_configure + extra,
    )
```

### 6.2 组件级：扩展编译参数

在 `components/php/<扩展>.star` 的 `target(ctx)` 中：

```python
def target(ctx):
    thread_safety = ctx.get("thread_safety", "nts")
    extra = []
    if thread_safety == "zts" and self.thread_safety_configure.get("zts"):
        extra.extend(self.thread_safety_configure["zts"])
    elif thread_safety == "nts" and self.thread_safety_configure.get("nts"):
        extra.extend(self.thread_safety_configure["nts"])
    return component(
        ...,
        configure = base_configure + extra,
    )
```

---

## 7. State.json 记录

在 `state.json` 中新增字段：

```json
{
  "version": 3,
  "product": "php",
  "series": "8.6",
  "thread_safety": "zts",
  "installed_version": "8.6.0",
  "targets": { "embed": {}, "cli": {} },
  ...
}
```

| 字段 | 类型 | 说明 |
|------|------|------|
| `thread_safety` | `"zts" \| "nts"` | 本次构建实际使用的线程安全模式 |

- `add` / `remove` / `update` 时读取 state 的 `thread_safety`，与本次请求对比
- 不一致时报错，要求用 `--reinstall` 重装或修改 state

---

## 8. 约束：add 扩展时检查 ZTS 兼容性

```bash
# 用户已安装 ZTS 版本的 PHP
phprt add php@8.6 imap
# error: 组件 imap 不支持 thread-safety=zts（仅支持 nts）
```

实现：
- `add` 读取 `state.thread_safety`
- 对目标组件 recipe 的 `thread_safety_support` 做同样的检查
- 不通过则报错，不修改 state

---

## 9. embed target（新增）

ZTS 场景常用 `libphp.so`，需新增 `embed` 构建目标：

```python
# products/php/8.6.star

TARGETS = {
    "cli": { ... },
    "fpm": { ... },
    "embed": {
        "flags": ["--enable-embed"],
        "disable_flags": ["--disable-embed"],
        "artifacts": ["lib/libphp.so"],
    },
}
```

用法：

```bash
phprt install php@8.6 --targets="embed,cli" --thread-safety=zts
```

- `--enable-embed` 生成 `libphp.so`
- 配合 `--thread-safety=zts` 产出 `libphp.so` 供 Apache `mod_php` / FrankenPHP 使用
- 可与 `cli` 共存（`cli` 提供 `php` 可执行文件，`embed` 提供共享库）

---

## 10. 文档更新清单

| 文档 | 更新内容 |
|------|----------|
| `docs/design/CONTRACT.md` | product recipe 新增 `thread_safety` 字段；component recipe 新增 `thread_safety_support` / `thread_safety_configure` |
| `docs/manual/USER.md` | 新增 `--thread-safety` 参数说明、报错示例 |
| `docs/manual/USER.md` | state.json 新增 `thread_safety` 字段 |
| `docs/design/DOMAIN.md` | PHP 8.6+ 新增 `embed` target 声明 |
| `docs/design/FEATURES.md` | 记录 `thread_safety` 处置流程（类 feature 但属于产品级） |
| `docs/ADD-RECIPE.md` | 新增 PHP 系列时同步声明 `thread_safety` 与 `embed` target |

---

## 11. 验收

### Rust 侧

```bash
cargo fmt --all --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release
```

### 功能用例

```bash
# 1. NTS 默认（无参数等同 nts）
cargo run -- install php@8.6 --targets="cli"
./myphp-8.6 -i | grep "Thread Safety"   # => disabled

# 2. ZTS + embed + cli（Apache mod_php / FrankenPHP 典型用法）
cargo run -- install php@8.6 --targets="embed,cli" --thread-safety=zts
test -f .phprt/php-8.6.0/lib/libphp.so
./myphp-8.6 -i | grep "Thread Safety"   # => enabled

# 3. 非 PHP 产品报错
cargo run -- install nginx@1.29 --thread-safety=zts
# error: --thread-safety 仅支持 PHP 产品

# 4. add 不支持 ZTS 的扩展报错
cargo run -- install php@8.6 --targets="cli" --thread-safety=zts
cargo run -- add php@8.6 imap
# error: 组件 imap 不支持 thread-safety=zts（仅支持 nts）

# 5. state 记录 thread_safety
cat .phprt/php-8.6/state.json | jq .thread_safety   # => "zts"

# 6. scheme --lock 导出 thread-safety
cargo run -- scheme php@8.6 --lock
# phprt install php@8.6.0 '...' --targets 'embed,cli' --thread-safety zts --dep ...

# 7. audit 覆盖 thread_safety 相关选项
cargo run -- audit php@8.6
# component:openssl
#   --enable-zts                     feature zts
#   ...
```

---

## 12. 实现顺序建议

1. **Recipe 契约**：`CONTRACT.md`、产品/组件 recipe 结构体新增字段、加载校验
2. **CLI 解析**：`--thread-safety` 仅在 `php@` 时接受，值校验
3. **Solver 约束**：选线阶段检查组件 `thread_safety_support`
4. **参数注入**：产品/组件 `target(ctx)` 读取并追加 configure 参数
5. **State 记录**：写入/读取 `thread_safety`
6. **embed target**：PHP 8.6+ 系列 recipe 添加 `embed` target
7. **文档同步**：按第 10 节清单更新
8. **验收跑通**：第 11 节所有用例

---

## 13. 架构取舍

ZTS 走「通用 build + 能力层」还是塞进通用 schema，见
[DOMAIN-BUILD-SEPARATION.md](DOMAIN-BUILD-SEPARATION.md)。方向已定：产品专属行为
（ZTS、SAPI targets、扩展目录 ABI）归能力层，不进通用 schema；本方案只记录特性层的
实现选择。

