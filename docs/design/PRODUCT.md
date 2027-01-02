# 产品 recipe：profile、工具与安装后动作

本文说明怎样把产品相关的行为从 Rust 里搬进 recipe：

- 一个产品一份共享 profile，同产品的所有系列共用；
- 产品 profile 声明构建工具、工具最低版本、安装后动作和入口模板；
- 系列 recipe 只写版本事实和差异（更高的工具要求、特殊 CFLAGS）；
- Rust 只保留机制：探测版本、读写文件、复制 CA、写 ini、执行动作。

字段总表在 [CONTRACT.md](CONTRACT.md)，命令在 [CLI.md](../manual/USER.md)，构建执行细节在
[BUILD.md](../manual/USER.md)。

## 1. 目录

产品级文件固定在 `packages/product/<产品>/`：

```text
packages/product/php-8.5/
├── _profile.star     # 所有 PHP 系列共用的 profile；不是系列 recipe
├── entry.sh          # 项目入口模板；不是 .star，不会被当成 recipe
├── 7.4.star
├── 8.0.star
└── 8.5.star
```

- `_profile.star` 以 `_` 开头，loader 不把它当作系列 recipe，而是在求值同目录的
  系列文件之前先求值它。
- 系列 recipe 通过 `profile = PROFILE` 使用共享 profile。
- `entry.sh` 是普通文件，只被 `entry_template` 引用。

## 2. 共享 profile

```python
# packages/product/php-8.5/_profile.star

PHP_INI = """[PHP]
date.timezone = Asia/Shanghai
memory_limit = 256M
error_reporting = E_ALL
display_errors = On
log_errors = On
"""

SSL_INI = """; 由 phprt 生成
openssl.cafile = "${SSL_CERT_FILE}"
curl.cainfo    = "${SSL_CERT_FILE}"
"""

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("pkg-config", min = "0.29"),
        tool("perl", min = "5.20"),
        tool("m4", min = "1.4"),
        "sh",
    ],
    modes = {
        "static": mode(strategy = "fold"),
        "shared": mode(
            strategy = "standalone",
            steps = [
                "phpize",
                "./configure --with-php-config={tree}/bin/php-config {flags}",
                "make",
                "make install",
            ],
            artifacts = ["lib/php/extensions/*/{name}.so"],
        ),
    },
    defaults = {"bundled": "static", "external": "shared"},
    bundled_path = "ext/{name}",
    runtime = runtime(
        lib_dir = "lib/phprt",
    ),
    register = {"shared": "php-ini"},
    backup = backup(
        relative_dir = "backup",
        name = "{timestamp}_{component}.ini",
    ),
    post_install = [
        ensure_dir("etc/conf.d"),
        write_file("etc/php.ini", PHP_INI, if_missing = True),
        copy_ca_bundle("etc/ssl/cert.pem", [
            "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
            "/etc/ssl/certs/ca-certificates.crt",
            "/etc/pki/tls/certs/ca-bundle.crt",
            "/etc/ssl/cert.pem",
        ]),
        write_file("etc/conf.d/00-ssl.ini", SSL_INI),
        write_component_ini("etc/conf.d", register = "php-ini"),
    ],
    verify = ["{tree}/bin/php", "-v"],
    verify_modules = "{tree}/bin/php -m",
    entry = "myphp-{series}",
    entry_template = "entry.sh",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "php-config-m4",
)
```

系列 recipe 只写版本事实：

```python
# packages/product/php-8.5/8.5.star
TARGET = product(
    name = "php",
    series = "8.5",
    bundled = BUILTIN_EXTS,
    bundled_disable = BUILTIN_DISABLE,
    build = autoconf(configure = [...]),
    artifacts = ["bin/php"],
    profile = PROFILE,
)
```

## 3. 系列差异：`extend_profile` 与 `toolchain`

需要按系列改工具要求或环境变量时，用 `extend_profile(PROFILE, ...)`。
编译器版本和兼容参数不走 `extend_profile`，写在系列自己的 `TOOLCHAIN` 里：

```python
# packages/product/php-8.5/8.0.star
TOOLCHAIN = toolchain(
    gcc = [
        toolchain_range(min = "9", max = "13"),
        toolchain_range(
            min = "14",
            cflags = "-std=gnu17 -Wno-error=incompatible-pointer-types",
        ),
    ],
    gxx = [toolchain_range(min = "9")],
)

TARGET = product(
    name = "php",
    series = "8.0",
    ...
    profile = PROFILE,
    toolchain = TOOLCHAIN,
)
```

需要提高工具要求时在同一个调用里加 `tools`，例如
`tools = [tool("make", min = "4.3")]`；同名的会替换 profile 里的那一条。

合并规则固定：

| 字段 | 规则 |
| --- | --- |
| `tools` | 按名字合并；同名时后面的替换前面的；可以新增 |
| `env` | 按 key 合并；后面的覆盖前面的 |
| `modes` / `defaults` / `runtime` / `register` / `post_install` / `verify` / `verify_modules` / `entry` / `entry_template` / `audit` / `bundled_path` / `image` | 传了才替换，没传沿用 base |

系列里的 `env` 会覆盖 profile 的 `env`，所以可以在共享 `CC` / `CXX` 的基础上
只加该系列需要的变量。`runtime.lib_dir` 是 `product-local` 的运行时收库目录，
不再是构建期搜索路径（构建期依赖目录走链接 flags 里的 rpath）；指向 `lib_dir` 的
`$ORIGIN` rpath 由布局自动生成，recipe 只写产品自己的额外路径。

`runtime.self_managed` 声明由产品自己装进产品树目录的依赖槽（如 GreatSQL 的
`lib/private` 里的 OpenSSL）：`product-local` 不复制到 `lib_dir`，`shared-opt`
不写它的 opt rpath；编译期 `needs` / `-L` 照常。名单必须显式写，phprt 不检测
产品把库装到了哪。

`env` 里的 `{tool:NAME}` 只在当前构建节点的 `tools` 含该工具、且这个工具解析到
built 版本时展开成 `.phprt/build/tools/<name>-<version>-<签名前 8 位>`；宿主提供的工具跳过这个 env 项，
让宿主 PATH 自己找到命令（见 [TOOLS.md](TOOLS.md) §3.4）。phpize 的
`autoconf` / `autoheader` 直接从 PATH 找，不再用 `PHP_AUTOCONF` / `PHP_AUTOHEADER`。

最低版本只用于“明显编不了”的检查；编译器太新带来的行为变化（例如 GCC 15 默认
`gnu23`）必须由 recipe 显式处理，不能根据版本号自动推导；这类参数写在 §4.3 的
toolchain 档位里。

## 4. 工具声明

```python
tool(name, min = "", max = "", probe = ["--version"], feature_checks = [])
```

- 字符串缩写表示只检查存在：`"sh"`。
- `min` / `max` 是版本区间，数字点分：`"11"`、`"4.2"`。
- 按写出的段数比较：`min = "14"` 接受 14.0.1，`max = "13"` 接受 13.9.9、
  拒绝 14.0；空表示不限。
- `probe` 是探测命令的参数列表，不经过 shell；默认 `--version`。
- 版本从 stdout + stderr 里取第一个 `\d+(\.\d+)+` 片段。
- `feature_checks` 是检查名列表，具体怎么检查写在 `packages/tools/<name>/<name>.star` 里，
  使用方只声明"我要过这个检查"，比如
  `tool("perl", min = "5.20", feature_checks = ["findbin"])`。解析顺序是
  命令存在 → 版本满足 → 执行检查；失败按工具 recipe 的 `on_fail` 处理
  （`need_packages` 进安装提示、`error_msg` 直接报错）。只校验宿主命令，
  catalog 自建的工具不跑；同名工具的检查名取并集。`need_packages` 可以带
  `reason = "..."`，这句话会打在装包提示里，也作为 `plan` 里“无法解析”的原因。
- 探测和检查都设置 `LC_ALL=C`。

示例：

```python
tool("cmake", min = "3.20", probe = ["--version"])
tool("nasm", min = "2.13", probe = ["-v"])
tool("perl", min = "5.20", probe = ["-e", "print $^V"], feature_checks = ["findbin"])
```

解析发生在下载源码之前，按节点进行：宿主满足区间就用宿主，否则复用
`.phprt/build/tools` 里已有的版本，再否则从 catalog 取满足区间的最高版本源码构建。
宿主有命令但版本不满足时不会静默回退，错误会写清是哪一种情况：

```text
宿主 cmake 3.10 不满足 >= 3.20，catalog 也没有可用版本
catalog 里 autoconf 最高 2.72，不满足 >= 9.0
```

宿主缺命令时一次收齐本次方案缺的全部命令，按发行版拼成安装命令；只提示，不执行，
见 [HOST-COMMANDS.md](../manual/USER.md)：

```text
error: 宿主缺少构建命令：gcc g++ cmake make m4
这些命令 catalog 里没有可用的源码 recipe，phprt 不会自己编译；由系统包提供。
Fedora Linux 43（dnf）上执行：
  sudo dnf install gcc gcc-c++ cmake make m4
```

宿主工具不下载、不安装；built 工具装到 `.phprt/build/tools/<name>-<version>-<签名前 8 位>`，跨产品复用。
`--downloads` 只下载本次解析到、需要构建的工具源码，不检查、不构建。

用构建镜像时，上面这些「宿主」指实例 rootfs；缺的命令由 phprt 按同一份映射直接
装进实例，不是只提示，见 [BUILD-IMAGES.md](../manual/OCI.md) §6.1。

### 4.1 检查的命令要和实际使用的一致

PHP / nginx 的 configure 默认调用 `cc`。如果只检查 `gcc`，系统 `cc` 可能指向别的
编译器。产品 profile 用 `env` 固定：

```python
env = {"CC": "gcc", "CXX": "g++"}
```

这样检查和构建使用同一个编译器。

### 4.2 条件工具

产品级 `tools` 放“这个产品总是需要”的命令。只在某些依赖 / feature 下才需要的命令
写在对应 recipe：

```python
dep(
    name = "aom",
    tools = [tool("nasm", min = "2.13"), "cmake"],
    ...
)
```

```python
dep(
    name = "libzip",
    tools = ["cmake"],
    ...
)
```

`host_tools` 已删除，构建期工具统一写在 `tools`。解析按节点进行：产品 profile 的
`tools` 只作用于产品和组件，再并上节点自己的 `tools`；同名取交集（`min` 取大、
`max` 取小），交集为空时报错。

依赖节点不继承产品 profile：`defs.star` 的 `dep()` 给每个依赖注入产品无关的
`make` / `ar` / `ranlib` / `sh` 基线，其余工具由 dep recipe 自己声明。依赖的编译和
`build_id` 因此与产品无关，同一个库可以在 opt 存储里跨产品复用。

同名工具允许在同一次构建里解析出多个版本：不同节点可以落到不同版本，
`.phprt/build/tools/<name>-<version>-<签名前 8 位>` 并存。工具节点只用自己的 `tools`，不继承产品
profile 的基线（否则工具会被绑回某个产品的依赖树，无法跨产品共享）。

被选中 feature 的 `requires.commands` 由选择阶段检查，不进入这个集合。

## 4.3 编译器版本与 toolchain

gcc / g++ 不写在 `tools` 里（写了会在加载时报错），也不从 Tool catalog 解析；
它们由执行环境（宿主或构建实例）提供，只做版本适配，不满足就停止。产品在系列 recipe 里声明
编译器区间和兼容参数档位。完整机制见 [TOOLS.md](TOOLS.md) 第 4 节。

产品在系列 recipe 里声明编译器区间和兼容参数档位：

```python
TOOLCHAIN = toolchain(
    gcc = [
        toolchain_range(min = "4.8", max = "13"),
        toolchain_range(
            min = "14",
            cflags = "-std=gnu17 -Wno-error=incompatible-pointer-types",
        ),
    ],
    gxx = [
        toolchain_range(min = "4.8", max = "13"),
        toolchain_range(min = "14"),
    ],
)

TARGET = product(
    ...,
    toolchain = TOOLCHAIN,
)
```

- 只声明 `gcc` / `gxx`；**不声明 glibc / binutils**。Linker 不在这里声明：
  它跟随选中的编译器族（`packages/toolchain.toml` 的 `[compilers.<族>] linker`），
  用户用 `--linker` 强制指定，和编译器的版本档位是两件事。glibc 只影响产物能否在目标系统运行。
- 宿主构建：探测实际编译器（`env.CC` / `CXX` 优先，其次进程环境，缺省
  gcc / g++），不满足区间就报错；不下载、不安装、不回退。
- 同一项里的档位不能重叠；只探测声明了的项，没声明 `gxx` 就不检查 g++。
- 选中档的 `cflags` / `cxxflags` 追加到节点的 `CFLAGS` / `CXXFLAGS`，顺序是
  `宿主 CFLAGS -> recipe/env -> 档位`，保证档位参数最后生效。档位参数作用于产品、
  依赖和组件节点，不作用于 Tool 节点。
- **gcc / g++ 的原始版本号不进节点签名**：同一档内换补丁版本不重编，跨档改变
  flags 才重编。Tool 节点另算：`tool-sig` 记实际编译器版本。
- 用构建镜像时，在实例里探测 `gcc` / `g++`，套用同一套档位；`glibc` 只影响产物对
  运行系统的要求，不参与构建判断。见 [BUILD-IMAGES.md](../manual/OCI.md)；
  运行镜像仍是方案，见 [plan/RUNTIME-IMAGE.md](../plan/RUNTIME-IMAGE.md)。
- 编译器太新带来的 flags 只写在档位里，Rust 不按版本号推导。
- dep / component 默认不写 gcc；确实有已知不兼容时写一条只收窄的约束，
  只求交、不带 flags。

7.4 / 8.0 原先写在 `env.CFLAGS` 里的 `-std=gnu17 -Wno-error=...` 已迁到
`>= 14` 档，和上面一样按 `gcc` / `gxx` 两项声明。

## 4.4 产品域（domain）

产品可以在系列 recipe 的 `product(domain = ...)` 里声明段，例如 PHP 的 `sapi` /
`thread_safety`、nginx 的 `modules`。声明写在各系列自己的文件里，不写进
`_profile.star`；版本差异直接在该系列覆盖。

产品声明了段时，以下字段由选中的条目提供，profile 里的同名字段只作为没有段时的
普通路径：

| 内容 | 来源 |
| --- | --- |
| artifacts | 产品 `artifacts` + 选中条目的 `artifacts` |
| post_install | profile 的 `post_install` + 选中条目的 `post_install` |
| verify / verify_modules | 每个选中条目的 `verify` / `verify_modules` |
| entry / entry_template | 选中条目里声明了 `entry` 的那一个 |

多个选中条目同时声明 `entry` 时构建报错。完整规则见 [DOMAIN.md](DOMAIN.md)。

### 4.5 Platform Bundle、Product Bundle 与安装目标

默认值来自两层配置，优先级 **Product > Platform**：

- **Platform Bundle**：`bundles/platform/*.toml`（当前 `fedora43.toml` 默认、`debian13.toml`
  非默认）。使用 `name` / `default` 字段和 `PlatformBundleIndex`；按
  `--platform-bundle <name>`（CLI）> `state.platform_bundle`（已选实例）> 唯一
  `default = true` 选择。不引入 Tag 机制，也不参与安装目标身份；多个默认、无默认、
  名字重复或未知名字明确报错。选择只影响共享默认值，不改变 `[target...]` 对当前
  执行环境的平台判断。安装 / 写入方案时记录到 state，后续 `add` / `remove` /
  `update` / `scheme` / `show` 沿用；已安装实例切换需要 `install --reinstall` 或
  `--reset` 配 `--platform-bundle`，`plan` / `graph` 可只预览。`scheme` 导出带
  `--platform-bundle <name>`；`--lock` 仍锁精确补丁。
- **Product Bundle**：`bundles/product/<产品>/<产品>@<系列>.toml`（`tag = "default"`）
  或 `<产品>-<tag>@<系列>.toml`（非默认 Tag）。固定 Header 是
  `product` / `series` / `package_name` / `tag`；`product` 是逻辑产品，`package_name`
  是 Product Package 的自然定义名（不是手写 id，按 `(package_name, series)` 定位）；
  禁止旧字段 `name` / `default` / `package`。`tag` 只允许小写 ASCII 字母、数字和单个
  连字符，不能为空或首尾/连续连字符。
- 同一逻辑 Product、Series 下可以没有 default Tag，也可以有多个非默认 Tag；不存在
  “没有 default 就自动选别的 Bundle”的规则。`default` 只是目标生成时的保留 Tag。
- `ProductBundleIndex` 扫描全部 Product Bundle 的 Header，校验目录、`package_name` +
  `series` 对应的 Product Package（存在、类型为 product、逻辑产品匹配）和唯一性；不解析
  Bundle 内容，只有在用户选中后由 `BundleLayers` 完整加载。文件名规范由仓库脚本
  `python3 scripts/check-bundles.py` 检查；运行时 Index 不从文件名推断身份。
- 产品层使用固定布局：`[product]`（固定 Header + 产品 `features`）、`[components]`
  （外部组件默认线）、`[deps]`、`[dep_sources]`、`[dep_options]`、`[component_options]`、
  `[product_build]`（可选 Strip 策略）、domain 段、`[target...]` 和文件最后的
  `[default_components]`（只保留默认安装集合，条目 `{}`）。`[components]` 或 `[deps]` 可以写成 `{ version = "...", pin = "..." }`，
  固定当前 Bundle 的依赖 / 外部组件补丁（pin 是 Bundle 内选用的补丁锁定，不是禁用
  catalog 更新：pin 必须存在于 catalog 的该线且满足版本约束，不修改 `source.toml`，
  `catalog update` 仍照常更新该线，不影响其他 Bundle；示例见
  `bundles/product/nginx/nginx@1.30.toml` 中注释掉的
  `# luajit = { version = "2.1", pin = "2.1" }`）。`[target...]` 平台表可以
  覆盖 `deps` / `dep_options` / `component_options` / `default_components` 和 domain
  白名单字段（`sapi.default`、`thread_safety.default`、`modules.default`）；同层多个
  命中的标量冲突报错，跨层严格按优先级覆盖。旧 `[component_presets]` /
  `[dep_features]` / `[dep_variants]` 和顶层裸 Header / 组件线已被拒绝。

所有产品都使用 Package / Bundle 布局：平台共享配置在
`bundles/platform/fedora43.toml`（默认）和 `debian13.toml`（非默认），每个系列在
`bundles/product/nginx/nginx@<系列>.toml` 声明自己的默认 Product Bundle（1.29 / 1.30 /
1.31 各一份）：

```toml
# bundles/product/nginx/nginx@1.29.toml
[product]
product = "nginx"
series = "1.29"
package_name = "nginx"
tag = "default"
features = ["xcrypt"]

[components]
lua-nginx-module = "0.10"

[modules]
default = ["http_ssl", "http_v2", "http_stub_status"]

[deps]
openssl = "3.5"
pcre2 = "10.49"
libxcrypt = "4.5"
luajit = "2.1"
brotli = "1.2"

[dep_options.libxcrypt."4.5"]
variant = "static"
```

zlib 的默认线由 Platform Bundle 提供，Product Bundle 不再重复。非默认形态示例：
`bundles/product/php/php-zts-embed@8.6.toml`（`tag = "zts-embed"`、
`package_name = "php"`），安装目标是 `php-zts-embed@8.6`；
`bundles/product/php/php-full-ext@8.6.toml`（`tag = "full-ext"`、
`package_name = "php"`），安装目标是 `php-full-ext@8.6`，入口
`myphp-full-ext-8.6`，默认 ZTS 并启用 PHP 8.6 支持的全部扩展。

#### 安装目标与路径身份

统一目标生成函数 `generate_target(product, tag)` 返回不带 `@series` 的安装目标名：
`tag == "default"` 时为 `product`，否则为 `{product}-{tag}`；完整目标是
`target_name@series`，例如 `php@8.6`、`php-zts-embed@8.6`、`nginx@1.29`。用户也可以写
显式补丁版本（如 `php-zts-embed@8.6.1`）：先按 `target_name` 跨 series 枚举候选
Bundle，再用候选 `package_name` + `series` 对应的 Product Package 逻辑产品 / catalog
判断补丁归属，必须唯一命中；不允许按逻辑 Product 猜测 Package。

用户目标 `requested_target` 与逻辑 Product 分离：

- Recipe / Component / Package 归属使用逻辑 Product（如 `php`）。
- Product Bundle 解析使用 `requested_target + series`；Product Package 选择使用
  `(package_name, series)`，`package_name` 是自然定义名。
- State、Product 运行时文件锁使用 `requested_target + series`；安装树、marker、备份
  使用 `requested_target + patch_version`；构建根、日志、构建锁使用
  `requested_target + series`；依赖 opt 继续按包共享。

默认目标的路径与改造前一致，例如 `php@8.5` 对应 `.phprt/php-8.5/state.json`、
`.phprt/php-8.5.13/`、`.phprt/build/build-php@8.5/`；变体目标
`php-zts-embed@8.6` 使用 `.phprt/php-zts-embed-8.6/state.json`、
`.phprt/php-zts-embed-8.6.1/`、`.phprt/build/build-php-zts-embed@8.6/`，互不覆盖。

State 保存 `product`（逻辑产品）、`series`、`target`、`tag`、`package_name`（自然定义名）和实际
`installed_version`；marker 同时记录目标与 Bundle 身份。恢复或校验时要求
`target == generate_target(product, tag)`，且当前 `ProductBundleIndex` 中仍存在同一
身份（同 tag 指向不同 `package_name` 或 Bundle 被删除时明确报错，不静默切换）。旧
State 缺少 `target` / `tag` / `package_name` 时按默认目标兼容读取，并从当前默认 Bundle
恢复校验。全局模式下同一个 `--prefix` 只能对应一个 `requested_target@series` 实例，
用其他目标安装到已有 prefix 会报错。

### Strip 与安装收尾

`[build_environment.strip]` 在 Platform Bundle 配置 Build Environment Strip（Dep / Tool），
同时作为 Product Strip 的默认配置；Product / Series 可用 `[product_build.strip]` 按字段
覆盖 Product Strip，不反向影响 Platform。两类策略独立保存到 state：

- Dep 在 `DepHandler::complete()` 中、`build.json` 写入前执行 Build Environment Strip；
  Tool 在自己的 `.phprt-installed` 写入前执行；两者策略进入 `build_id` / `tool_signature`。
- Product / Extension 在所有构建、`deploy_libs` 和 `post_install` 完成后、`verify` 前执行
  Product Strip；策略进入 marker 的 `inputs`。
- 修改产品树前先删除旧 `.phprt-installed`；Strip / verify 失败不写 marker 或
  `build.json`。`remove` 直接改树时同样先使旧 marker 失效。
- Recipe 不声明 Strip；Strip 参数只由 Bundle 和 CLI 提供。

### 运行时数据目录

依赖 recipe 的 `runtime_dirs`（相对 dep 安装前缀）由安装阶段的 `deploy_runtime_data()`
复制到产品树同样的相对路径；不区分变体的依赖也参与，static 变体跳过，`self_managed`
的槽不复制。多个依赖写同一目录时合并，同一相对路径内容不同报错并指出两个包名。
部署过的目录写在 `{tree}/.phprt-files.json`，下次安装或删除组件时清掉不再需要的目录。

## 5. 安装后动作

`post_install` 是动作列表，只允许以下四类：

| 动作 | 参数 | 行为 |
| --- | --- | --- |
| `ensure_dir(path)` | 相对安装树 | 创建目录 |
| `write_file(path, content, if_missing = False)` | 相对安装树 | 写文件；`if_missing` 时保留已有文件 |
| `copy_ca_bundle(to, candidates)` | 相对安装树 | 找第一个存在的候选并复制；都不存在时警告，不失败 |
| `write_component_ini(dir, register)` | 相对安装树 | 为选中且匹配 `register` 的组件写 ini，删掉旧 ini |

规则：

- 路径必须相对安装树，拒绝绝对路径、`..` 和空路径。
- `write_file` 的 `content` 按原样写入，不做占位符展开，避免破坏 `php.ini` 里的
  `${SSL_CERT_FILE}` 等 shell 变量。
- `copy_ca_bundle` 目标已存在时跳过；目标目录不存在时需要先用 `ensure_dir` 建好
  （PHP 的 `post_install` 在复制 CA 之前 `ensure_dir("etc/ssl")`）。
- `write_component_ini` 使用组件 recipe 的 `ini` / `ini_lines`；没有 `ini` 的组件忽略。
- 动作没有任意 shell 逃生口；需要改上游源码的命令写在组件的 `prepare` 里，产品级
  源码准备（如 PHP 有外部 fold 扩展时重新执行 `./buildconf --force`）写在
  `product(prepare = [...])`。

CA 证书分两处，互不依赖：

- PHP 侧：`copy_ca_bundle` 把宿主 CA 复制到 `etc/ssl/cert.pem`，`00-ssl.ini` 里的
  `openssl.cafile` / `curl.cainfo` 都指向它；`entry.sh` 再导出 `SSL_CERT_FILE`。
- libcurl 侧：编译期 `--without-ca-bundle --without-ca-path --with-ca-fallback`，
  不把构建机的 CA 路径烘死进 `CURL_CA_BUNDLE` / `CURL_CA_PATH`。运行时优先用 PHP
  传的 `CURLOPT_CAINFO`，否则由 OpenSSL 默认路径读 `SSL_CERT_FILE`，最后兜底
  `OPENSSLDIR`。

执行顺序：

```text
runtime（收库、rpath）
  → post_install（目录、文件、CA、ini）
  → verify
  → entry
```

`post_install` 每次安装都执行，不做签名跳过；它是幂等的文件操作，开销很小。

### 5.1 登记文件备份

`write_component_ini` 会重写或删除组件 ini；产品可以在 profile 里声明备份规则：

```python
backup = backup(
    relative_dir = "backup",                 # 相对工具目录（默认 .phprt，安装树所在）
    name = "{timestamp}_{component}.ini",     # 必须含 {component}
)
```

- 只会备份 `write_component_ini` 管理的登记文件，不备份 `.so` 和安装版本；
- 文件不存在、或内容和将要写入的一致时不备份；
- 文件名模板支持 `{timestamp}`（`YYYYMMDD-HHMMSS`）、`{component}`、`{mode}`；
- 重名依次加 `-2`、`-3`；
- 不写 `backup` 的产品（如 nginx）不做任何备份；
- 用户可以用 `--no-backup-php-ext-ini` 关掉本次备份（`--force` 不隐含此效果）；
- 备份位置由 `relative_dir` 相对工具目录给出，也可以用 `phprt.toml` 的 `local_backup_dir`
  或 `--backup-dir` 整体覆盖（可绝对或相对）。

## 6. 入口模板

没有段的产品由 profile 声明；有段的产品把
`entry` / `entry_template` 写在选中的条目里（见 [DOMAIN.md](DOMAIN.md)）。

产品 profile 声明：

```python
entry = "myphp-{series}"
entry_template = "entry.sh"
```

Rust 读取产品包目录（`packages/product/<产品>/`）里 `<entry_template>` 的内容，替换：

| 标记 | 展开为 |
| --- | --- |
| `@@TREE@@` | `<安装目标>-<产品版本>`，相对 `.phprt/` |
| `@@TARGET@@` | `<安装目标>@<系列>`，用在错误提示里 |

然后把文件写到项目根并加可执行位。入口模板路径必须是同一目录下的普通文件名，
不能包含 `/` 或 `..`。

PHP 的 Product Bundle 可在 `[sapi]` 里写 `entry = "myphp-zts-{series}"`，覆盖选中
sapi 条目的入口名模板（`entry_template` 仍取选中条目）；例如 `php-zts-embed@8.6`
生成 `myphp-zts-8.6`，不覆盖默认 `php@8.6` 的 `myphp-8.6`。只有选中条目本身声明了
`entry` 时覆盖才生效。

PHP 只有一个 PHP 系列时，额外写一个去掉 `-<系列>` 的别名入口；nginx 不生成入口。

## 6.1 运行镜像声明

产品 profile 可以通过 `image = image(entrypoint, env, workdir, ports, config)` 声明最小
OCI 运行镜像。`build` 命令从已安装树按 ELF `DT_NEEDED` / 生效的 `.ini` 扩展和
`config` 覆盖正向选文件，`config` 只改镜像不改宿主安装树。字段和示例见
[CONTRACT.md](CONTRACT.md) 与 [manual/RUNTIME-IMAGE.md](../manual/RUNTIME-IMAGE.md)。
当前只有 PHP 8.5 声明了该字段，且只支持 CLI 入口。

## 7. Rust 与 recipe 的边界

| 放在 recipe | 留在 Rust |
| --- | --- |
| 需要哪些工具、最低版本、探测参数 | 探测命令、解析版本、比较版本 |
| 安装后写哪些文件、内容、CA 候选 | 创建目录、写文件、复制 CA、错误处理 |
| 哪些组件挂载方式要写 ini | 按选择结果写 / 删 ini |
| 产品入口名和模板文件 | 读模板、替换标记、写可执行文件 |
| 系列的特殊 CFLAGS / 工具要求 | 把 env 注入构建环境 |
| 挂载方式、rpath、验证命令 | 执行步骤、patchelf、日志、签名 |

Rust 中不再出现 `php.ini`、`00-ssl.ini`、CA 候选列表、`myphp` 模板、`gcc` /
`nasm` 固定名单；phprt 安装期自己用的 patchelf 声明在 `packages/install-tools.toml`。

## 8. nginx 示例

```python
# packages/product/nginx/_profile.star
PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("perl", min = "5.20"),
        "sh",
    ],
    modes = {
        "static": mode(
            strategy = "fold",
            configure = ["--add-module={component_source}"],
        ),
        "dynamic": mode(
            strategy = "fold",
            configure = ["--add-dynamic-module={component_source}"],
            artifacts = ["modules/*.so"],
        ),
    },
    defaults = {"bundled": "static", "external": "dynamic"},
    runtime = runtime(
        lib_dir = "lib/phprt",
    ),
    verify = ["{tree}/sbin/nginx", "-V"],
    entry = "",
    audit = "none",
)
```

系列 recipe 只写 `profile = PROFILE` 和版本事实。

## 9. 不在范围

- 按单个组件 / feature 自动推导工具版本；
- 根据工具版本自动生成 CFLAGS；
- 在 `post_install` 里执行任意 shell；
- 为每个系列维护一份完整 profile（差异用 `extend_profile`）。

## 10. 验收

```bash
cargo fmt --all --check
cargo test --workspace
cargo clippy --workspace --all-targets

cargo run -- install php@8.5
./myphp-8.5 -v
test -f .phprt/php-8.5.12/etc/ssl/cert.pem
cargo run -- audit php@8.5

cargo run -- install nginx@1.29
./.phprt/nginx-1.29.8/sbin/nginx -V
```
