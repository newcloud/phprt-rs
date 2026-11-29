# 产品域（domain）

`domain` 是产品专属声明的入口，按**能力分段**写。每段的名字就是命令行参数名：

```python
domain = {
    "sapi": {...},              # php：--sapi
    "thread_safety": {...},     # php：--thread-safety
    "modules": {...},           # nginx：--modules
}
```

通用层只认段名（有哪些段），段里写什么、怎么解释由产品模块（`src/domain/<产品>.rs`）
决定。产品参数留在 recipe，Rust 里不出现 `--enable-cli`、`--enable-zts` 这类字面量。

它和另外三个概念分开：

| 概念 | 例子 | 归谁 |
| --- | --- | --- |
| dependencies | openssl、libxml2、libzip | dep recipe + 组件 `needs` |
| features | libcurl 的 ssl、gd 的 jpeg | 组件 / 依赖 recipe |
| **domain** | PHP 的 cli/fpm/embed、zts、nginx 的 http_ssl | 产品 recipe |

## 1. 命令行

```bash
# PHP：只选 CLI
phprt install php@8.5 --sapi="cli"

# 选 CLI 和 FPM，给 FPM 传配置
phprt install php@8.5 --sapi="cli,fpm=user:www-data,group:www-data"

# 线程模型
phprt install php@8.5 --sapi="cli" --thread-safety="zts"

# nginx：选择编译模块
phprt install nginx@1.29 --modules="http_ssl,http_v2"
```

`--sapi` 的解析结果：

```json
{
  "cli": {},
  "fpm": {
    "user": "www-data",
    "group": "www-data"
  }
}
```

语法与 `--component` 共用同一套切分规则：

- 顶层用逗号分隔，`[...]` 内的逗号不切；
- `名字` 或 `名字=key:value` 开始一个条目；
- 后续 `key:value` / `key:[a,b]` 属于当前条目；
- 同一条目、同一配置项重复出现直接报错；
- 未知条目、未知配置项、类型不匹配直接报错，不静默忽略。

flag 可重复，但同一条目只能出现一次。条目名和配置项名按字典序规范化，列表值保留
元素顺序，所以下面两条等价：

```bash
--sapi="cli,fpm=user:www-data,group:www-data"
--sapi="fpm=group:www-data,user:www-data,cli"
```

参数在 `install`、`update`、`plan` 上接收；`add` / `remove` 沿用 state 里的选择。
改选择用 `install --sapi`（已装版本需要 `--force`）。

## 2. 三段来源

```text
CLI --sapi > state.sections.sapi > bundle 的 [sapi] default
```

- recipe 回答「有哪些」：条目名、参数、产物。
- bundle 回答「默认选哪个」：`[sapi] default`。
- CLI 回答「这次选哪个」。
- 默认值只在 bundle 一处；recipe 和 Rust 都不写兜底常量。
- 产品没有这个段时，`--sapi` 或 bundle 的 `[sapi]` 都报错。
- 产品声明了这个段，但三个来源都为空也报错，不擅自挑第一个。
- 默认条目必须在该系列的声明里，否则报错。

## 3. Recipe 声明

`domain` 写在每个产品系列自己的 `products/<产品>/<系列>.star`，不写进
`_profile.star`，也不做共享常量。重复是允许的，版本差异直接可见。

```python
TARGETS = {
    "cli": {
        "flags": ["--enable-cli"],
        "disable_flags": ["--disable-cli"],
        "artifacts": ["bin/php"],
        "verify": ["{tree}/bin/php", "-v"],
        "verify_modules": "{tree}/bin/php -m",
        "entry": "myphp-{series}",
        "entry_template": "entry.sh",
    },
    "fpm": {
        "flags": ["--enable-fpm"],
        "disable_flags": [],
        "artifacts": ["sbin/php-fpm"],
        "verify": ["{tree}/sbin/php-fpm", "-v"],
        "config": {
            "user": {"type": "string", "flags": "--with-fpm-user={value}"},
            "group": {"type": "string", "flags": "--with-fpm-group={value}"},
        },
    },
    "embed": {
        "flags": ["--enable-embed"],
        "disable_flags": [],
        "artifacts": ["lib/libphp.so"],
        "requires": ["cli"],
        "on_fail": error_msg(
            "--enable-embed requires the CLI SAPI；请同时添加 cli：--sapi=cli,embed"
        ),
    },
}

TARGET = product(
    ...,
    domain = {"sapi": TARGETS},
    ...
)
```

条目字段：

| 字段 | 说明 |
| --- | --- |
| `flags` | 选中时追加的 configure 参数 |
| `disable_flags` | 未选中时追加的 configure 参数；不写就不生成 |
| `requires` | 选中本条目时，同一段里还必须选上的名字 |
| `on_fail` | `requires` 不满足时的说明；用 `error_msg(...)` |
| `artifacts` | 选中时追加的产物 |
| `post_install` | 选中时追加的安装后动作 |
| `verify` | 选中时执行的产品校验命令 |
| `verify_modules` | 选中时执行的模块校验 shell 命令 |
| `entry` / `entry_template` | 选中时生成的入口 |
| `config` | 条目自己的配置项：名字 -> `{ type, flags }` |

规则：

- 选中的条目：应用 `flags`，不应用 `disable_flags`，允许它的 `config`。
- 未选中的条目：应用 `disable_flags`，不应用 `flags`，不接受配置。
- 没有声明 `disable_flags` 的条目不会自动生成禁用参数。
- `disable_flags` 是构建参数，不是用户可选 feature。
- `requires` 只看同一段里的选择；缺项时报错，不自动补。
  校验顺序：段名 → 条目存在 → `requires` → 生成参数。

`artifacts` / `verify` / `entry` / `post_install` 是可选的。产品声明了段时：

- 产物 = 产品 `artifacts` + 选中条目的 `artifacts`（去重）；
- 校验 = 每个选中条目的 `verify` / `verify_modules`；
- 入口 = 选中条目里声明了 `entry` 的那一个；多个同时选中时报错；
- 安装后动作 = 产品 profile 的 `post_install` + 选中条目的 `post_install`。

## 4. thread_safety 段

php 的线程模型是产品 + 组件共享的选择，形状是「`support` 列可选值，每个值写自己的
参数」：

```python
domain = {
    "sapi": TARGETS,
    "thread_safety": {
        "support": ["nts", "zts"],
        "nts": {"flags": []},                      # 上游默认，不生成参数
        "zts": {"flags": ["--enable-zts"]},
    },
}
```

bundle 写默认值：

```toml
[thread_safety]
default = "nts"
```

- 7.4 的 zts 参数是 `--enable-maintainer-zts`，8.0 起才是 `--enable-zts`；
  差异写在各自的系列文件里。
- 扩展产物按 `lib/php/extensions/*/` 通配匹配，不按 API 目录写死。
- `support` 里的每个值都必须有同名条目，条目也不能超出 `support`，否则加载失败。

## 5. nginx modules 段

```python
MODULES = {
    "http_ssl": {"flags": ["--with-http_ssl_module"]},
    "http_v2": {"flags": ["--with-http_v2_module"]},
    "http_stub_status": {"flags": ["--with-http_stub_status_module"]},
}

domain = {"modules": MODULES}
```

```toml
# bundles/nginx/1.29.toml
[modules]
default = ["http_ssl", "http_v2", "http_stub_status"]
```

nginx 没有对应的 `--without-*`，所以 `disable_flags` 为空：未选中就不生成参数。

## 6. State、scheme 与重建

state 按段记录实际选择：

```json
"sections": {
  "sapi": {
    "cli": {},
    "fpm": {"group": "www-data", "user": "www-data"}
  },
  "thread_safety": "nts"
}
```

`thread_safety` 是标量，和段选择分开存。

`scheme` 导出：

```text
phprt install php@8.5 '...' --sapi 'cli,fpm=group:www-data,user:www-data' --thread-safety nts
```

- `scheme` / `scheme --lock` 都导出有效选择。
- marker 的 `scheme_cmd` 也记录选择。
- 选择或配置变化会改变方案指纹；已装版本按现有 install 语义提示「已装方案与本次不同」，
  需要 `--force` 或删掉旧树重装，不会只改 state。
- 配置顺序、条目顺序不改变指纹。
- 旧 state 的顶层 `targets` / `sapi` 键按 `sapi` 段读取，写回时只写 `sections`。

## 7. PHP 的实际参数

PHP 的 sapi 在每个 `products/php/<系列>.star` 里完整声明。已核对 8.6 的 configure：

- `--disable-cli`、`--disable-cgi` 存在；
- `--enable-fpm` 存在；
- `--disable-fpm` 不存在。FPM 默认关闭，所以 fpm 的 `disable_flags` 为空；
- `--enable-embed` 默认 shared，产物是 `lib/libphp.so`；8.6 的 `sapi/cli/config.m4`
  要求同时启用 CLI。

结果：

| 选择 | configure 参数 |
| --- | --- |
| `cli` | `--enable-cli --disable-cgi` |
| `cli,fpm` | `--enable-cli --enable-fpm --disable-cgi` |
| `cli,fpm=user:www-data,group:www-data` | 上面再加 `--with-fpm-group=www-data --with-fpm-user=www-data`（按配置名排序） |
| `cli,embed` | `--enable-cli --enable-embed --disable-cgi`，产物含 `lib/libphp.so` |
| `fpm` | `--disable-cli --enable-fpm --disable-cgi` |
| `cgi` | `--disable-cli --enable-cgi` |

未选中的 FPM 不生成任何参数，因为上游没有对应的禁用参数。

## 8. 错误

```text
error: 段 spec 里重复指定了 cli
error: 本次选择里的 sapi nope 不受 product:php@8.5.12 支持（支持：cgi, cli, embed, fpm）
error: 本次选择里的 sapi 条目 fpm 没有配置项 tags（支持：group, user）
error: 本次选择里的 sapi 条目 fpm 配置项 user 的类型是 string，不能传列表
error: product:nginx@1.29.8 没有声明 sapi 段，不能使用 --sapi
error: php@8.6 --sapi=embed 不满足依赖：embed 需要 cli
        --enable-embed requires the CLI SAPI；请同时添加 cli：--sapi=cli,embed
error: php@8.6 声明了 sapi，但 bundle 没有 [sapi] default
error: product:php@8.6.0 的 --thread-safety=nope 不受支持（支持：nts, zts）
```

## 9. 验收

```bash
cargo run -- plan php@8.5
cargo run -- plan php@8.5 --sapi 'cli,fpm=user:www-data,group:www-data'
cargo run -- plan php@8.5 --sapi 'fpm'
cargo run -- plan php@8.6 --sapi 'embed'                # 必须失败：需要 cli
cargo run -- plan php@8.6 --sapi 'cli,embed'
cargo run -- plan php@8.5 --thread-safety 'zts'
cargo run -- plan nginx@1.29                            # modules 默认全开
cargo run -- plan nginx@1.29 --modules 'http_ssl'
cargo run -- plan nginx@1.29 --sapi 'cli'               # 必须失败
cargo run -- install php@8.5 --sapi 'fpm' --downloads --offline
cargo run -- install php@8.5 --sapi 'cli,fpm' --force
./.phprt/php-8.5.12/sbin/php-fpm -v
cargo run -- scheme php@8.5
```
