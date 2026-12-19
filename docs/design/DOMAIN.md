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

# FrankenPHP：指向已经装好的 PHP 树
phprt install frankenphp@1.14 --php-path=./.phprt/php-8.5.13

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
改选择用 `install --sapi`（已装版本需要 `--reinstall`）。

## 2. 三段来源

```text
CLI --sapi > state.sections.sapi > bundle 的 [sapi] default
```

- recipe 回答「有哪些」：条目名、参数、产物。
- bundle 回答「默认选哪个」：`[sapi] default`；PHP 的 `[sapi]` 还可以写 `entry`
  覆盖选中条目的入口名模板（如 `php-zts-embed@8.6` 用 `myphp-zts-{series}`），
  `entry_template` 仍取选中条目；其他段不允许 `entry`。
- CLI 回答「这次选哪个」。
- 默认值只在 bundle 一处；recipe 和 Rust 都不写兜底常量。
- 产品没有这个段时，`--sapi` 或 bundle 的 `[sapi]` 都报错。
- 产品声明了这个段，但三个来源都为空也报错，不擅自挑第一个。
- 默认条目必须在该系列的声明里，否则报错。

## 3. Recipe 声明

`domain` 写在每个产品系列自己的 `packages/product/<产品>/<系列>.star`，不写进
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
        "conflicts": ["embed-static"],
        "on_fail": error_msg(
            "--enable-embed requires the CLI SAPI；请同时添加 cli：--sapi=cli,embed"
        ),
    },
    "embed-static": {
        "flags": ["--enable-embed=static"],
        "disable_flags": [],
        "artifacts": ["lib/libphp.a"],
        "requires": ["cli"],
        "conflicts": ["embed"],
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
| `conflicts` | 选中本条目时，同一段里不能同时选上的名字 |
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
- `conflicts` 只看同一段里的选择；列出的条目和本条目同时选中时报「选择冲突」，
  不自动去掉其中一个。
  校验顺序：段名 → 条目存在 → `conflicts` → `requires` → 生成参数。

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
- 组件对线程模型的限制复用组件约束 `constraints`（`conflicts()`），在 `fact` 里写
  `thread_safety` 表示禁止的父产品取值，而不是另加组件字段：

  ```python
  constraints = [
      conflicts(
          id = "parallel-zts",
          when = {"mode": "shared"},
          fact = {"unit": "parent", "thread_safety": "nts"},
          reason = "parallel 只支持 ZTS PHP；请用 --thread-safety zts 构建，或改用 php-zts-embed。",
      ),
  ]
  ```

  `fact.thread_safety` 必须在产品 `thread_safety.support` 里；`plan::resolve` 按
  CLI > state > bundle 默认值得到的最终线程模型检查，NTS 命中时在求解阶段报
  `error[parallel-zts]`，不下载、不构建、不写 state。`remove` 时组件已从选择中
  移除，仍允许清理。`plan` 的 `constraints` 段显示禁止值与剩余可用值。

## 5. PHP 附加 configure 参数

`sapi` / `thread_safety` 这类常用配置有专用参数；其余 PHP configure 选项用
`--configure` 透传，不需要为每个选项增加 recipe 字段或 CLI 参数：

```bash
phprt install php@8.6 --configure=--disable-zend-signals
```

- 只对 PHP 生效；其他产品使用时报错。
- 每次一个参数，可重复；必须写成 `--configure=ARG`，因为值通常以 `-` 开头。
- 参数按给定顺序追加在 recipe configure、`configure_options`、sapi 和
  thread_safety 参数之后；原样传递，不展开模板，也不经过 shell。
- 参数是构建输入：改动后按「构建参数有变化」增量重编，不改变方案指纹。
- state 记在 `configure`；CLI 给了就整体替换，没给沿用 state；
  `--configure=` 清空。
- `scheme` / `scheme --lock` 原样导出成 `--configure=ARG`。
- 已经由 `--sapi` / `--thread-safety` 管理的选项继续用专用参数；
  `--configure` 是补充入口，不替代它们。

完整规则、state / scheme 和验收见 [PHP-CONFIGURE.md](../manual/PHP.md)。

## 6. nginx modules 段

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

## 6.1 FrankenPHP 的 php_path 输入

FrankenPHP 的 `domain` 不是多选段，而是产品输入表；它只有一项：

```python
DOMAIN = {
    "php_path": {
        "flag": "php-path",
        "required": True,
        "kind": "dir",
        "bin": True,
        "desc": "已经装好的 PHP 树，需要 bin/php、bin/php-config 和 lib/libphp.so 或 lib/libphp.a",
        "hint": ["先安装带 embed 的 ZTS PHP，例如：", "phprt install php@8.5 --sapi cli,embed --thread-safety zts", "静态 embed：phprt install php@8.6 --sapi cli,embed-static --thread-safety zts"],
    },
}
TARGET = product(..., domain = DOMAIN)
```

- 命令行是 `--php-path`，值必须指向已经装好的 PHP 树；相对路径按 `--root` 解析，
  state 存绝对路径。
- 校验在 `src/domain/frankenphp.rs`：`bin/php-config`、`bin/php`、`lib/libphp.so`
  或 `lib/libphp.a`、PHP >= 8.2、`Thread Safety => enabled`。两种 embed 都有时
  构建按 shared 链接；只有 `.a` 时按 static 链接。
- `bin = True` 时构建环境把 `<值>/bin` 前置到 PATH，`php-config` 不会被宿主或别的
  PHP 抢走。
- 值进 state 的 `inputs`，也进构建签名；换路径会增量重编。
- bundle 不写这个键；它不是段，没有默认值。

## 7. State、scheme 与重建

state 按段记录实际选择：

```json
"sections": {
  "sapi": {
    "cli": {},
    "fpm": {"group": "www-data", "user": "www-data"}
  }
},
"thread_safety": "nts",
"configure": ["--disable-zend-signals"]
```

`thread_safety` 和 `configure` 是标量 / 列表，和段选择分开存。

`scheme` 导出：

```text
phprt install php@8.5 '...' --sapi 'cli,fpm=group:www-data,user:www-data' --thread-safety nts --configure=--disable-zend-signals
```

- `scheme` / `scheme --lock` 都导出有效选择和附加 configure 参数。
- marker 的 `scheme_cmd` 也记录选择。
- 段选择或线程模型变化会改变方案指纹；已装版本按现有 install 语义提示
  「已装方案与本次不同」，需要 `--reinstall` 或删掉旧树重装，不会只改 state。
- 附加 configure 参数变化不改变方案指纹，按「构建参数有变化」增量重编。
- 配置顺序、条目顺序不改变指纹。
- 旧 state 的顶层 `targets` / `sapi` 键按 `sapi` 段读取，写回时只写 `sections`。

## 8. PHP 的实际参数

PHP 的 sapi 在每个 `products/php/<系列>.star` 里完整声明。已核对 7.4～8.6 的 configure：

- `--disable-cli`、`--disable-cgi` 存在；
- `--enable-fpm` 存在；
- `--disable-fpm` 不存在。FPM 默认关闭，所以 fpm 的 `disable_flags` 为空；
- `--enable-embed` 默认 shared，产物是 `lib/libphp.so`；7.4 的库名带主版本号，
  是 `lib/libphp7.so`；
- `--enable-embed=static` 产出 `lib/libphp.a`（7.4 为 `lib/libphp7.a`）。一次 configure
  只能选一种 embed，所以每个版本的 recipe 都把 `embed` 和 `embed-static` 声明为互斥；
- 7.4～8.5 的 embed / embed-static 不要求同时启用 CLI；8.6 的 `sapi/cli/config.m4`
  要求同时启用 CLI。

结果：

| 选择 | configure 参数 |
| --- | --- |
| `cli` | `--enable-cli --disable-cgi` |
| `cli,fpm` | `--enable-cli --enable-fpm --disable-cgi` |
| `cli,fpm=user:www-data,group:www-data` | 上面再加 `--with-fpm-group=www-data --with-fpm-user=www-data`（按配置名排序） |
| `cli,embed` | `--enable-cli --enable-embed --disable-cgi`，产物含 `lib/libphp.so` |
| `cli,embed-static` | `--enable-cli --enable-embed=static --disable-cgi`，产物含 `lib/libphp.a`（7.4 为 `lib/libphp7.a`） |
| `fpm` | `--disable-cli --enable-fpm --disable-cgi` |
| `cgi` | `--disable-cli --enable-cgi` |

未选中的 FPM 不生成任何参数，因为上游没有对应的禁用参数。7.4～8.5 可以只选 `embed`
或 `embed-static`；8.6 的两者都必须和 `cli` 一起选。两种 embed 在所有版本都不能同时选。

## 9. 错误

```text
error: 段 spec 里重复指定了 cli
error: 本次选择里的 sapi nope 不受 product:php@8.5.12 支持（支持：cgi, cli, embed, fpm）
error: 本次选择里的 sapi 条目 fpm 没有配置项 tags（支持：group, user）
error: 本次选择里的 sapi 条目 fpm 配置项 user 的类型是 string，不能传列表
error: product:nginx@1.29.8 没有声明 sapi 段，不能使用 --sapi
error: php@8.6 --sapi=embed 不满足依赖：embed 需要 cli
        --enable-embed requires the CLI SAPI；请同时添加 cli：--sapi=cli,embed
error: php@8.6 --sapi=cli,embed,embed-static 选择冲突：embed 不能和 embed-static 同时选中
error: php@8.6 声明了 sapi，但 bundle 没有 [sapi] default
error: product:php@8.6.0 的 --thread-safety=nope 不受支持（支持：nts, zts）
error: product:nginx@1.29.8 没有声明 configure 段，不能使用 --configure
error: state.json 的 configure 里有空参数
```

## 10. 验收

```bash
cargo run -- plan php@8.5
cargo run -- plan php@8.5 --sapi 'cli,fpm=user:www-data,group:www-data'
cargo run -- plan php@8.5 --sapi 'fpm'
cargo run -- plan php@8.6 --sapi 'embed'                # 必须失败：需要 cli
cargo run -- plan php@8.6 --sapi 'cli,embed'
cargo run -- plan php@8.6 --sapi 'cli,embed-static'     # lib/libphp.a
cargo run -- plan php@8.6 --sapi 'cli,embed,embed-static'  # 必须失败：互斥
cargo run -- plan php@8.5 --sapi 'cli,embed'            # 7.4～8.5 都支持，且不要求 embed 依赖 cli
cargo run -- plan php@8.5 --thread-safety 'zts'
cargo run -- plan php@8.6 --configure=--disable-zend-signals
cargo run -- plan php@8.6 --configure=--disable-zend-signals --configure=--disable-filter
cargo run -- plan nginx@1.29 --configure=--with-debug        # 必须失败
cargo run -- plan nginx@1.29                            # modules 默认全开
cargo run -- plan nginx@1.29 --modules 'http_ssl'
cargo run -- plan nginx@1.29 --sapi 'cli'               # 必须失败
cargo run -- install php@8.5 --sapi 'fpm' --downloads --offline
cargo run -- install php@8.5 --sapi 'cli,fpm' --reinstall
./.phprt/php-8.5.12/sbin/php-fpm -v
cargo run -- scheme php@8.5
```
