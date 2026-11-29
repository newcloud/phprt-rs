# PHP 扩展补充方案：逐项开发

状态：方案，未实现。第一项 `intl` 待确认后开发；其余扩展只做初步分析，不表示已排期。

这份文档回答两件事：

1. 为什么按“一次一个扩展”推进，而不是批量加；
2. 每个扩展需要哪些依赖、编译方式和验收，开发中发现的约束如何回写到文档。

## 1. 开发方式：一次只做一个

每项按同一个闭环走完，再开始下一项：

```text
确定扩展来源（内置 / PECL）
  -> 读 PHP 源码的 ext/<名字>/config.m4
  -> 读发行版 spec（必要时用 source/get_and_extract.sh 取源码包）
  -> 写 dep / component recipe
  -> plan / audit
  -> 本地 CI 实跑（install + add，static 与 shared 都验证）
  -> 把新发现写回本文档
  -> 提交
  -> 下一项
```

原因：

- **失败可归因**：每个扩展的失败模式不同。ICU 是 C++、数据打包和源码子目录；libpq 是 `pg_config` / `libpq.pc`；OpenLDAP 是 `lber ldap` 的 pkg-config 和 SASL；PECL 扩展还要先确认 PHP 8.6 的 Zend API 兼容性。混在一起做，CI 报错时无法判断是哪个依赖或参数的问题。
- **约束能及时生效**：每项完成后把“踩到的坑”写成规则，下一项开工前先读。批量开发只能事后总结，约束不了已经写完的代码。
- **验收范围小**：一次只新增一个依赖闭包，`plan` 输出、构建顺序、安装树变化都容易核对。
- **不做无依据的预判**：没有实测过的版本线和 feature 不写进 catalog / recipe。PECL 扩展在 PHP 8.6 上是否可编，必须逐个编译确认。

每项的完成定义：

- `plan` / `audit` 能过；
- 本地 CI 覆盖“未选中时不存在”和“选中后可用”；
- static / shared 的差异符合预期；
- 依赖库版本进 catalog，版本线进 bundle；
- 本文档 §8 记录了本轮新发现；
- 提交信息只包含这一项及其文档。

## 2. 请求清单与现状

用户列出的扩展，先按 PHP 8.6 的真实来源分类。`ldap` 在 PHP 里是内置扩展，不是 PECL。

| 扩展 | 真实来源 | 外部依赖 | 当前状态 | 说明 |
| --- | --- | --- | --- | --- |
| `intl` | 内置 | ICU | 缺失 | 第一项；C++，ICU 数据打包 |
| `bcmath` | 内置 | 无 | 已静态编入 | 产品基础参数已有 `--enable-bcmath` |
| `exif` | 内置 | 无（mbstring 可选） | 已静态编入 | 产品基础参数已有 `--enable-exif` |
| `soap` | 内置 | libxml | 缺失 | 依赖已有 libxml 组件 |
| `opcache` | 内置 | 无 | 已编入 | `php -m` 显示 `Zend OPcache`；上游 `config.m4` 硬编码非 shared |
| `gmp` | 内置 | GNU MP | 缺失 | `--with-gmp`，支持 pkg-config |
| `pgsql` | 内置 | libpq | 缺失 | `--with-pgsql`，pkg-config `libpq >= 10.0` |
| `pdo_pgsql` | 内置 | libpq + PDO | 缺失 | 同 libpq；还要求 PDO |
| `ldap` | 内置 | OpenLDAP，SASL 可选 | 缺失 | `--with-ldap`，pkg-config `lber ldap` |
| `mongodb` | PECL | libmongoc / libbson（待核对是否随包） | 缺失 | 需先确认 PHP 8.6 兼容和依赖来源 |
| `pcov` | PECL | 无 | 缺失 | 代码覆盖率驱动 |
| `memcache` | PECL | 无 | 缺失 | 旧 memcache 客户端，不是 memcached |
| `mailparse` | PECL | 无（mbstring 可选） | 缺失 | MIME 解析 |
| `grpc` | PECL | gRPC core / protobuf / abseil / c-ares / OpenSSL / zlib | 缺失 | 依赖最重，放最后 |
| `ast` | PECL | 无 | 缺失 | 抽象语法树 |

现状判断：

- `bcmath`、`exif`、`opcache` **不是缺失**。前两个由产品基础 `configure` 参数静态打开；`opcache` 由 PHP 默认构建，已在 `php -m` 里。
- 是否要把这三个“改成可管理的组件”是独立决定，见 §9。默认不为了统一而改动已有行为。
- 其余内置扩展需要组件 recipe；PECL 扩展需要 catalog 版本线、`LINES` 产品范围和实际编译验证。

## 3. 现有添加模式（本仓库事实）

### 3.1 内置扩展

以 `mbstring` / `gettext` / `gd` 为样板：

```python
return component(
    product = "php",
    name = "gettext",
    modules = ["gettext"],
    modes = ["static", "shared"],
    tools = [tool("autoconf", min = "2.68")],
    configure = ["--with-gettext"],
    source_path = "ext/gettext",   # 产品 profile 的 bundled_path 已能推导时可省
    ini = "20-gettext.ini",
)
```

规则：

- 内置组件必须出现在产品的 `BUILTIN_EXTS` / `bundled` 里。
- 默认挂载方式由产品 profile 的 `defaults.bundled = "static"` 决定。
- 上游 `config.m4` 支持 `$ext_shared` 时，`modes` 写 `["static", "shared"]`，并加
  `autoconf`（shared 走 phpize）。上游硬编码 static 的（如 `opcache`、`libxml`）只写
  `static`。
- 未选中或 shared 时，产品需要对应的关闭参数，写在产品 recipe 的 `BUILTIN_DISABLE`；
  选中 static（fold）时该关闭参数会被跳过，改用组件 recipe 的 `configure`。

### 3.2 PECL / 外部扩展

以 `redis` / `swoole` / `memcached` 为样板：

- 组件 `modes = ["shared"]`，`version/url/sha256` 来自 catalog。
- `LINES` 同时声明产品范围和依赖线范围，例如：

```python
LINES = {
    "3.4": {
        "product": ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"],
        "libmemcached": ["1.1"],
        "zlib": ["1.3"],
    },
}
```

- bundle 顶层写该系列的默认扩展线，例如 `swoole = "6.2"`；没有写入 `LINES` 的
  系列不会选线，显式选择会停在选线阶段。
- PECL 扩展在 PHP 8.6 上是否可编，必须实测；不能因为“有新版”就写进 catalog。

### 3.3 依赖和版本线

两种依赖命名方式：

- **依赖名与组件名相同**（`gd` -> `libpng` 不是同名，`sqlite3` -> `sqlite` 也不同名；
  同名的情况如 `openssl`）：依赖线和产品范围的约束写在组件的 `LINES` 里。
- **依赖名与组件名不同**：用 `PRODUCT_DEP_LINES` 按产品系列列出允许的依赖线，
  例如 `ffi`：

```python
PRODUCT_DEP_LINES = {
    series: {"libffi": ["3.8"]}
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"]
}
```

- 依赖的默认线写在 bundle 的 `[deps]`，补丁只写在 catalog。
- 组件通过 `needs` 引入依赖；依赖 feature 用 `dep_configure` 转发或
  `features.<name>.needs` 条件引入。
- 不做依赖推导：漏写 `needs` / `deps` 时，PHP configure 会报错。

#### 3.3.1 依赖线按 PHP 系列判断，不默认共用

**默认规则：每个 PHP 系列用它自己的依赖线。** 不能因为“新版本也能编”就把
2026 年的最新线直接套到 PHP 7.4 上；也不能因为“ABI 没变”就跳过编译验证。

判断顺序：

1. **消费者源码**：PHP `ext/<名字>` 用到的 API 在候选版本里是否还在、签名是否变了。
   先读 `config.m4` / `config0.m4` 和实际调用的函数，再看目标版本是否删了旧 API。
2. **消费者构建检查**：`PKG_CHECK_MODULES` 的最低版本和模块名、`--with-*` 是否接受
   目录参数。这只给下界，不说明“越新越好”。
3. **依赖的兼容承诺**：`soname` / libtool version-info 是否变、major 是否声明 breaking、
   release notes 有没有 API 删除。ABI 稳定只说明同 soname 的旧二进制还能跑，
   不说明旧 PHP 扩展能用新头文件编译。
4. **该系列的主流栈**：PHP 分支发布/维护期内，Fedora / Debian / Remi / PHP 官方 CI
   实际装的是哪条线。EOL 系列优先复现当时的稳定组合，安全更新只在该 major 线内追
   最新补丁，不跨 major。
5. **实测**：目标 PHP 系列 + 候选依赖线编译，至少检查 `php -m` 和该扩展的一个真实
   功能。没有实测的系列不写进 `LINES` / `PRODUCT_DEP_LINES`。

结论分三类：

| 类型 | 判断 | 例子 |
| --- | --- | --- |
| 强耦合 / 有破坏性变更 | 按系列分线，每个系列单独实测 | OpenSSL 1.1.1 / 3.x / 4.x；libxml2 2.11 / 2.15；libcurl 7.88 / 8.23；ICU 按 PHP 系列 |
| ABI/API 稳定，消费者只用稳定子集 | 可以共用一条线，但仍要在每个系列编译一次 | zlib 1.3；libffi 3.8；oniguruma 6.9；sqlite 3.54 |
| 不确定 | 先按系列分，实测后再考虑合并 | libpq、OpenLDAP、ICU 老系列 |

这条规则同时写进 [ADD-RECIPE.md](../ADD-RECIPE.md) §2，作为后续新增扩展的固定检查。

仓库里的现有判断：

- `openssl`：PHP 7.4 / 8.0 只允许 1.1.1；8.1 起才允许 3.0 / 3.5，8.5 起才允许 4.0。
  原因是旧分支的 `ext/openssl` 源码编不过 3.x，不是 ABI 问题。
- `libxml2`：7.4 / 8.0 固定在 2.11；2.12 改了 `xmlStructuredErrorFunc` 的 const 签名
  并删了 `ATTRIBUTE_UNUSED`，EOL 分支没有拿到上游修复。
- `libcurl`：7.4 / 8.0 用 7.88，8.1 起用 8.23；和 OpenSSL 的系列选择联动。
- `zlib` / `libffi` / `oniguruma` / `sqlite`：所有系列共用一条线。`libffi` 的
  soname 是 `libffi.so.8`，PHP 只要求 `>= 3.0.11` 并使用稳定 API，所以 3.8 可以
  用在 7.4；这不代表所有依赖都能这样处理。

落盘方式：

- 分线：组件的 `LINES` / `PRODUCT_DEP_LINES` 只列经过验证的线，bundle 的 `[deps]`
  写该系列的默认线。
- 共用：在组件注释里写清“为什么可以共用”（soname、PHP 最低版本、实测覆盖的系列）。
- 新增 PHP 系列时，先按第 4 步查该系列的主流栈，再决定是复用现有线还是新增线；
  不允许“先共用，编不过再改”。

判断记录模板：

```text
依赖：
PHP 系列：
候选线：
消费者检查（config.m4 / pkg-config / 用到的 API）：
依赖兼容承诺（soname / major 策略 / breaking changes）：
该系列主流栈证据：
实测结果：
结论：共用 / 分线 / 暂不支持
```

### 3.4 多 feature、多依赖约束

参考 `gd` / `swoole` / `redis`：

- 扩展自己的开关放 `features`，每个 feature 声明 `needs`、`configure`、
  必要时用 `requires` 限定产品系列。
- 需要依赖库 feature 时，组件用 `dep_configure = {"jpeg": []}` 之类的转发，
  bundle 的 `component_presets` 决定选中时的默认组合。
- 看过但决定不开放的选项写 `ignored`，写清理由（缺依赖 / 少用 / 调试用途）。
- 条件能力用 `requires` 表达，不在 `target(ctx)` 里写 `if` 判断产品版本。

### 3.5 ini 语义

- 普通扩展：`ini = "20-<名字>.ini"`，默认写 `extension=<名字>.so`。
- Zend 扩展（`xdebug`、`opcache`）：必须用 `ini_lines = ["zend_extension=<名字>.so"]`，
  不能写 `extension=`。
- 依赖非系统运行库的 `.so` 由产品 profile 的 runtime/rpath 统一处理，不手工写
  `LD_LIBRARY_PATH`。

### 3.6 测试

`tests/local-ci.sh` 目前是单文件、无框架，覆盖“默认安装不编某扩展，`add` 后以
shared 加载”。新增扩展按同样形态写独立脚本，不放进 `cargo test`，也不进 GitHub
Actions：

- 默认用临时根，成功删除，失败保留；
- 支持 `SERIES` / `ROOT` / `KEEP` / `OFFLINE` / `DOWNLOAD_DIR`；
- 所有 phprt 调用带 `--no-refresh`，避免本地测试改写 catalog；
- 断言分三层：`php -m`、`php -n -m`（区分静态/动态）、实际函数或类可用。

## 4. 调研方法：Fedora spec + PHP config.m4

### 4.1 取发行版源码包

```bash
cd /home/z/testphp/source/rpm
../get_and_extract.sh icu php
```

脚本会下载 `<包名>.src.rpm`，解压到同名目录（如 `icu-77.1-1.fc43.src/`），里面有
`*.spec` 和上游源码包。

### 4.2 读什么

| 位置 | 用途 |
| --- | --- |
| `BuildRequires` | 依赖库、构建工具、pkg-config 模块名 |
| `%configure` / `%build` | 发行版实际使用的 configure 参数、环境变量、子目录 |
| `%install` | 安装目标、额外文件、权限 |
| `%check` | 上游测试是否可跑、是否需要额外数据 |
| `Patch*` | 发行版补丁；判断是上游缺陷还是发行版特有 |
| 子包拆分 | 头文件、运行库、开发包分别装什么 |

### 4.3 判断是否照搬

- PHP 自己的 `ext/<名字>/config.m4` 是选项和依赖检查的第一来源；Fedora spec 只作
  旁证。
- 发行版为打包做的路径/权限/文档处理不照搬；只搬影响产物正确性的参数。
- 发行版补丁先看是否已进上游版本；已进的不重复打。
- 发行版为了同时构建静态/动态、拆分包而加的开关，不自动变成 phprt 的 feature。

## 5. 第一项：intl

### 5.1 PHP 侧事实

按 `php-8.6.0` 源码核对：

- `ext/intl/config.m4` 用 `PHP_ARG_ENABLE([intl], ...)`，选项是 `--enable-intl`。
- 依赖检查是 `PHP_SETUP_ICU`，在 `build/php.m4`：

```m4
PKG_CHECK_MODULES([ICU], [icu-uc >= 57.1 icu-i18n])
```

- `icu-uc >= 74` 时 intl 用 C++17，否则 C++11；PHP 8.6 配 ICU 79 会走 C++17。
- `PHP_NEW_EXTENSION([intl], ..., [$ext_shared], ..., [cxx])`，支持 static 和
  shared；`PHP_REQUIRE_CXX()` 会加 `-lstdc++`，静态编入时由 PHP 链接。
- 只额外依赖 `date` 扩展（`PHP_ADD_EXTENSION_DEP(intl, date)`），date 已在基础
  构建里。

产品当前没有 `--enable-intl`，也没有把 `intl` 放进 `BUILTIN_DISABLE`。

### 5.2 ICU 版本与来源

选择 ICU 79.1（2026-10-22 发布，当前稳定版）：

```text
https://github.com/unicode-org/icu/releases/download/release-79.1/icu4c-79.1-sources.tgz
sha256 = 06fa63ecb521048f8082f12ad988f6b678d90cbd88aafce24cbc94902b191d99
```

说明：

- Fedora 43 的 `icu` 是 77.1；宿主也装的是 77.1。phprt 不依赖宿主 ICU，避免
  “本机能编、换机器版本不同”的问题。
- ICU 79.1 满足 PHP 要求的 `icu-uc >= 57.1`。
- 不用 ICU 的 binary release（`Fedora_Linux...tgz`），源码构建才能进 phprt 的
  依赖树和 rpath。

### 5.3 ICU 构建事实

源码包结构：

```text
icu/
  source/
    configure
    ...
```

**顶层没有 `configure`**，必须在 `icu/source` 里构建。这是本轮第一个需要记录的限制：
现有 `dep` 没有 `source_path` / `workdir` 字段，依赖默认在解压根目录执行命令。

Fedora `icu.spec` 的关键做法：

```text
pushd source
autoconf
CFLAGS='%optflags -fno-strict-aliasing'
CXXFLAGS='%optflags -fno-strict-aliasing'
OPTIONS='--with-data-packaging=library --disable-samples'
%configure $OPTIONS
make
make install -C source
```

要点：

- `--with-data-packaging=library`：数据打进 `libicudata.so`，不需要额外数据目录，
  也不会因为找不到 `icudt*.dat` 在运行时失败。
- 不要加 `--disable-renaming`。Fedora 注释明确说会带来符号混乱；ICU 默认的版本化
  符号由 pkg-config 和头文件处理。
- ICU 默认 `shared=yes`、`static=no`，不需要额外写 `--disable-static`。
- `--disable-samples --disable-tests` 可以少编示例和测试；Fedora 不关测试是因为它
  要跑 `make check`，phprt 不需要。
- `autoconf` 只有 Fedora 打了 `configure.ac` 补丁才需要；ICU 官方 release 包自带
  `configure`，phprt 不需要 autoconf。
- 工具：`gcc` / `g++` / `make` / `sh`。Fedora 的 `doxygen`、`python3` 只用于文档和
  测试；关闭 samples/tests 后不进入构建。

产物（安装前缀下）：

```text
lib/libicuuc.so
lib/libicui18n.so
lib/libicudata.so
lib/libicuio.so
lib/libicutu.so
```

PHP 只需要 `icu-uc` 和 `icu-i18n`；`icuio` / `icutu` 是 ICU 自身构建产物，保留不影响。
具体 `.so` 文件名和符号链接在实测时确认，artifact 以实际安装结果为准。

### 5.4 dep recipe 形态

因为 dep 不支持源码子目录，第一版用 shell 进入 `icu/source`：

```python
def target(ctx):
    self = ctx["self"]
    return dep(
        name = "icu",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        configure = [
            "sh", "-c",
            "cd icu/source && exec ./configure "
            "--prefix={prefix} "
            "--with-data-packaging=library "
            "--disable-samples "
            "--disable-tests",
        ],
        make = [
            "cd icu/source && make",
            "cd icu/source && make install",
        ],
        artifacts = [
            "lib/libicuuc.so",
            "lib/libicui18n.so",
            "lib/libicudata.so",
        ],
        desc = "ICU 库，供 PHP intl 扩展链接",
    )
```

需要实测确认：

- `{prefix}` 在 `sh -c` 字符串里能正确展开；
- `cd icu/source && make` 能吃到 phprt 注入的 `MAKEFLAGS=-jN`；
- 安装后的 `.so` 符号链接名与 artifact 一致；
- 构建签名包含 `configure` / `make` 的完整命令。

如果后续还有依赖需要子目录构建，再考虑给 `dep` 增加统一的 `source_path` 字段；
当前只有 ICU 一个案例，先不扩核心。

### 5.5 component recipe 形态

```python
# icu 和扩展不同名，用 PRODUCT_DEP_LINES。
PRODUCT_DEP_LINES = {
    "8.6": {"icu": ["79.1"]},
}


def target(ctx):
    builtin = ctx["is_bundled"]
    self = ctx["self"]

    return component(
        product = "php",
        name = "intl",
        modules = ["intl"],
        modes = ["static", "shared"],
        needs = ["icu"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-intl"],
        version = ctx["product_version"] if builtin else self["version"],
        url = "" if builtin else self["url"],
        sha256 = "" if builtin else self["sha256"],
        source_path = "ext/intl",
        ini = "20-intl.ini",
        desc = "PHP intl 扩展，依赖 ICU",
    )
```

产品、bundle、catalog 的改动：

- `recipes/catalog.toml` 增加 `[icu]` 的 `"79.1"` 线；
- `recipes/dep/icu.star` 新增；
- `recipes/components/php/intl.star` 新增；
- `recipes/products/php/8.6.star` 的 `BUILTIN_DISABLE` 增加
  `"intl": "--disable-intl"`；
- `recipes/bundles/php/8.6.toml` 的 `[deps]` 增加 `icu = "79.1"`；
- 第一版**不**把 `intl` 放进 `[default_components]`，保持“显式添加”的行为。

为什么先只做 8.6：

- PHP 7.4 ~ 8.5 的 intl 不能因为 ICU 79 或许能编就直接共用；按 §3.3.1，每个系列
  要选该系列主流栈里的 ICU 线并单独实测；
- 本轮先验证 8.6 + ICU 79.1 的依赖、C++17、static/shared 和 CI；
- 7.4 ~ 8.5 后续单独选线（例如 7.4 不会直接套 79.1），不把未验证的组合写进
  `PRODUCT_DEP_LINES`。

### 5.6 static / shared 行为

- 默认 `static`：`add php@8.6 intl` 后产品 configure 追加 `--enable-intl`，
  `intl` 编进 `bin/php`；`php -n -m` 也能看到 `intl`。
- `shared`：`add php@8.6 'intl=mode:shared'` 时，产品 configure 使用
  `--disable-intl`，扩展走 phpize 生成 `intl.so` 和 `etc/conf.d/20-intl.ini`；
  `php -m` 有、`php -n -m` 没有。
- `BUILTIN_DISABLE` 的 `--disable-intl` 只在 shared 或未选中时生效；static fold
  时会被跳过，避免和组件的 `--enable-intl` 冲突。

### 5.7 本地 CI 计划

新增 `tests/local-ci-intl.sh`，沿用 `tests/local-ci.sh` 的结构和参数，覆盖：

1. 全新根安装 `php@8.6`，确认 `php -m` 没有 `intl`；
2. `add php@8.6 intl`（默认 static）：
   - `php -m` 有 `intl`；
   - `php -n -m` 也有 `intl`（证明 static）；
   - `INTL_ICU_VERSION` 是 `79.1`；
   - `IntlDateFormatter`、`Collator`、`Normalizer` 可用；
3. `remove php@8.6 intl`，再 `add php@8.6 'intl=mode:shared'`：
   - `lib/php/extensions/*/intl.so` 存在；
   - `etc/conf.d/20-intl.ini` 存在；
   - `php -m` 有 `intl`；
   - `php -n -m` 没有 `intl`（证明 shared）；
   - 同样检查 ICU 版本和函数。

static 和 shared 分两次构建，耗时会明显长于现有脚本；默认成功删根，失败保留，
可以先用 `KEEP=1` 调试。CI 只作为本地脚本，不进 `cargo test` 和 GitHub Actions。

### 5.8 风险与待实测

| 风险 | 处理 |
| --- | --- |
| ICU 79.1 在 PHP 8.6 上编译失败 | 先单独编 ICU，再编 intl；失败时查 `PHP_SETUP_ICU` 和 ICU 头文件 |
| 宿主 ICU 77.1 被误用 | 确认 `PKG_CONFIG_PATH` 中依赖前缀优先；`php -i` 的 `ICU version` 必须是 79.1 |
| 数据打包方式不对 | 固定 `--with-data-packaging=library`；运行时检查 `IntlDateFormatter` 不报数据缺失 |
| 静态 intl 链接失败 | `PHP_REQUIRE_CXX` 应加 `-lstdc++`；检查 `php -n -m` 和 `ldd bin/php` |
| `.so` 符号链接名不稳定 | 以实际安装结果调整 artifact；必要时用 `lib/libicuuc.so.79` |
| 构建时间长 | ICU + PHP 两次构建；CI 用临时根，失败保留现场 |
| shared 的 ini 写错 | intl 是普通扩展，用 `extension=intl.so`，不要用 `zend_extension` |

### 5.9 验收命令

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

cargo run -- plan php@8.6
cargo run -- audit php@8.6
tests/local-ci-intl.sh
```

## 6. 后续扩展初步分析

只列依赖和特殊点，版本线、feature 和 CI 在轮到该项时再定。

| 扩展 | 依赖 / 特殊点 | 预估风险 |
| --- | --- | --- |
| `gmp` | 新增 `gmp` dep；`--with-gmp`，pkg-config `gmp >= 4.2` | 低；GMP 用 autotools，产物 `libgmp.so` |
| `soap` | 依赖已有 `libxml`；`--enable-soap` | 低；内置、支持 shared |
| `pgsql` | 新增 `libpq` dep；`--with-pgsql`，pkg-config `libpq >= 10.0` | 中；要决定 libpq 是单独构建还是从 PostgreSQL 源码取子目录 |
| `pdo_pgsql` | 同 `libpq`，另需 PDO 已启用 | 中；和 pgsql 共用依赖，适合连续做 |
| `ldap` | 新增 OpenLDAP dep；`--with-ldap`，pkg-config `lber ldap` | 高；OpenLDAP 构建参数多，SASL 是独立 feature |
| `bcmath` | 无依赖；已静态编入 | 低；是否改成组件事项见 §9 |
| `exif` | 无依赖；已静态编入 | 低；同上 |
| `opcache` | 无依赖；已编入；`config.m4` 硬编码 static | 低；只能 `static`，不能 shared |
| `mongodb` | 先确认 PECL 包是否自带 libmongoc/libbson | 中高；依赖来源和 PHP 8.6 兼容性 |
| `pcov` | 无外部依赖 | 低；先确认 PHP 8.6 可编 |
| `memcache` | 无外部依赖 | 中；老扩展，PHP 8.6 兼容性待实测 |
| `mailparse` | 无外部依赖 | 低；先确认 PHP 8.6 可编 |
| `ast` | 无外部依赖 | 低；先确认 PHP 8.6 可编 |
| `grpc` | gRPC core / protobuf / abseil / c-ares / OpenSSL / zlib，构建重 | 高；放最后 |

上表的依赖版本不预设共用。按 §3.3.1 判断：OpenSSL / libxml2 / ICU 这类按 PHP 系列
分线；只有像 `libffi` 这种 soname 和消费者 API 都稳定、且实测过的，才共用一条线。
“候选版本能编”不是共用依据。

建议顺序：

```text
intl
  -> gmp
  -> soap
  -> pgsql + pdo_pgsql
  -> ldap
  -> pcov / ast / mailparse / memcache
  -> mongodb
  -> grpc
```

## 7. 每项完成后的回写规则

每完成一个扩展，在 §8 追加一条记录，字段固定：

```text
扩展：
现象：
根因：
新约束：
落点（文档 / recipe / 代码 / 测试）：
```

只有能复用的约束才升级为规则：

- 影响所有扩展的写法 -> 更新 `docs/ADD-RECIPE.md` 或 `docs/CONTRACT.md`；
- 只影响某个依赖的构建细节 -> 留在本文档 §8；
- 能用测试守住的 -> 加到对应的 `tests/local-ci-*.sh` 或 Rust 单测。

## 8. 已收经验

初始观察（尚未经过 intl 实跑验证）：

- `ldap` 是 PHP 内置扩展，不是 PECL；用户清单里的分类需要纠正。
- `bcmath`、`exif`、`opcache` 已经存在，不需要“新增才能用”；是否改成组件是独立决定。
- `opcache` 的 `config.m4` 用 `PHP_NEW_EXTENSION(..., [no], ...)` 硬编码 static，
  不能提供 shared 模式。
- ICU release 包的构建目录在 `icu/source`，当前 `dep` 没有源码子目录字段；第一版
  在 recipe 里 `cd`，不扩核心。
- ICU 构建不需要 `--disable-renaming`；数据打包用 `--with-data-packaging=library`。
- PECL 扩展在 PHP 8.6 上可能因 `XtOffsetOf` / `zval_dtor` 等 API 变化编不过；
  每个都要实测，不能只看 PECL 版本号。
- 依赖版本不是越新越好：7.4 / 8.0 的 OpenSSL / libxml2 / libcurl 已经按系列分线，
  只有 zlib / libffi / oniguruma / sqlite 这类才共用。新增扩展先用 §3.3.1 判断，
  不能因为候选版本能编就套到所有系列。

## 9. 待确认

1. `intl` 第一版只做 PHP 8.6（ICU 79.1）；7.4 ~ 8.5 是否现在一起做？如果做，
   按 §3.3.1 给每个系列选当时的 ICU 线，不直接复用 79.1。
2. `intl` 默认用 `static`（与内置扩展一致）还是 `shared`（少改产品二进制）？
3. `bcmath` / `exif` / `opcache` 是否要改成可管理的组件？
   - 改成组件可以支持 `remove` / `--disable-default-component`，但会改动现有默认行为；
   - 不改则保持现状，文档只记录“已存在”。
4. `ldap` 第一版是否包含 `--with-ldap-sasl`（需要额外构建 Cyrus SASL）？
5. 依赖源码子目录：接受 intl 在 recipe 里 `cd icu/source`，还是给 `dep` 增加统一的
   `source_path` 字段？
6. 后续顺序是否按 §6 的建议执行？
