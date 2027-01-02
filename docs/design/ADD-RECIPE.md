# 添加或更新 recipe

本文件说明新增产品、版本线、组件、升级补丁号、更换下载地址时怎么改，以及
`source.toml` 下载地址的判定规则。字段含义见 [CONTRACT.md](CONTRACT.md)，版本数据规则见 `AGENTS.md`
第 4 节。

## 1. 改哪里

| 改什么 | 动哪些文件 |
| --- | --- |
| 升补丁号、换下载地址 | 对应包的 `packages/**/source.toml` |
| 新增版本线 | 对应包的 `packages/**/source.toml` + 消费方 `package.toml` 的 `[compat]`（构建逻辑不同时加 `[compat.<线>].recipe`）/ `[components.<名>.deps]` / `[deps]`（单系列）或 `[components.<名>.deps."<系列>"]` / `[deps."<系列>"]`（多系列），必要时 `bundles/product/<产品>/<产品>@<系列>.toml`（default Tag；非默认 Tag 为 `<产品>-<tag>@<系列>.toml`） |
| 换默认线 | `bundles/product/<产品>/<产品>@<系列>.toml` |
| 新增组件 / 改构建参数 | `packages/components/<产品>/<名字>/`（`package.toml` + Recipe） |
| 新增可下载组件（dep / 组件 / 工具） | 对应 package 目录的 `package.toml` + `source.toml`（含 `[upstream]` 或 `[upstreams.<名字>]`）+ Recipe（漏了查询规则时 `cargo test -p phprt-upstream` 会失败） |
| 新增内置组件（bundled）事实 | 产品包 `package.toml` 的 `[component_recipes]`（有独立 Recipe）、`core_components`（仅固定核心）与 Recipe 的 `bundled_disable`；默认可配置扩展还要进默认 Bundle 的 `[default_components]` |
| 默认启用的组件集合 | `bundles/product/<产品>/<产品>@<系列>.toml` 的 `[default_components]` |
| 新产品 | `packages/product/<产品>/`（`package.toml` + Recipe + `_profile.star` + `source.toml`；可另放 `share/`）+ `bundles/product/<产品>/<产品>@<系列>.toml` |
| 新增 / 升级构建期工具 | `packages/tools/<名字>/` + `source.toml`；无源码工具只在 `package.toml` 写 `version` 与 Recipe；有补丁 / 变体 / 使用差异时可放 `share/` |
| 编译器版本档位 | 产品系列 Recipe 的 `TOOLCHAIN` |
| 可选：记录包 / 功能的使用配置、知识与测试 | 对应包目录下 `share/`（见 §1.1） |

补丁号默认只写在 `source.toml`。Recipe 不写补丁号；Bundle 只写版本线，除非用声明性
`pin` 固定当前 Bundle 的补丁（`pin` 引用的版本也必须在 `source.toml` 里存在）。state
只记录实际装过的 `line` / `version`，作为 `--lock` 的版本来源，源码仍从 `source.toml`
取（见 [LOCK.md](../manual/USER.md)）。例外：没有源码包的工具（如 xcaddy 的 `go install`）
版本写在 `packages/tools/<名字>/package.toml` 的 `version`，不建 `source.toml`；一旦有
`source.toml`，`package.toml` 不能再写 `version`，加载时报错。

### 运行时数据目录

纯数据依赖（没有 `.so` / `.a`，例如 Lua 模块）仍然装进自己的 `{prefix}`，并声明要
部署到产品树的目录：

```python
runtime_dirs = ["share/lua/5.1"]
```

安装阶段 phprt 把这个目录复制到产品树的同样相对路径，并写 `.phprt-files.json`；
目录不存在、不是目录或两个依赖同路径文件内容不同都会报错。该字段不进 `build_id`。

## 1.1 包内 `share/`：可选的使用配置与知识留存

把包相关的使用配置、经验记录和测试脚本放在包自己的 `share/` 里，是一个**可选做法，
不是强制约束**。目的很简单：让配置方法、补丁 / 变体差异、踩坑和实测结果跟着包走，
以后人和 agent 打开这个包就能回顾，不必从对话记录或记忆里重新找，也不用每次重复问。
如果本次新增了产品、组件、依赖库或工具，或者给现有包增加了运行期配置 / 启动方式 /
运行时库 / 服务集成，觉得值得留下记录时，就可以写；不写也不影响构建。

四类包各自有独立的 `share/`，与 `package.toml` 同级；按包的职责分开写，便于查找：

| 包类型 | 目录（可选） | 通常放什么 |
| --- | --- | --- |
| 产品 | `packages/product/<产品>/share/` | 产品级安装 / 启动 / 服务配置（如 systemd unit、产品 my.cnf）、产品完整烟测；一般不写某个依赖库或组件的内部细节 |
| 组件 | `packages/components/<产品>/<名字>/share/` | 该组件自己的配置模板、集成方式、组件级烟测；一般不写父产品或其他组件的使用说明 |
| 依赖库 | `packages/dep/<名字>/share/` | 该库的编译 / 链接 / 运行时加载示例、pkg-config / 环境变量说明和最小验证；一般不写消费它的某个产品的配置 |
| 工具 | `packages/tools/<名字>/share/` | 该工具自身的补丁 / 变体 / 用法差异与验证记录（例如 meson 打补丁与不打补丁两类：各自何时选用、行为差异、适用版本和限制）；一般不写某个产品的使用配置 |

**建议按包写各自的内容**：同一份 `share/` 和手册最好只写本包自己的使用材料，避免把
一个产品的配置写进另一个包，查找和回顾时更清楚。例如 PHP 的 `share/` 或
`docs/manual/PHP.md` 通常只写 PHP，不写 GreatSQL 的 my.cnf / systemd；GreatSQL 的
`share/` 也不写 PHP 扩展配置。多个包共用的规则写进 `docs/`。

`share/` 可以按实际需要包含以下内容，工具也可以只有一个 `NOTES.md`，没有额外配置 /
脚本时不需要凑文件：

- `NOTES.md`：安装命令、安装树位置、配置方式、边界 / 常见坑、变体或补丁差异、已实测
  结果和未验证项，以及希望后来者知道的原因；
- 配置模板，文件名常用 `.example` 结尾，按用途命名，例如 `*.conf.example`、
  `*.cnf.example`、`*.env.example`、`*.service.example`、`*@.service.example`、
  `*.service.d-*.conf.example`。把机器相关的路径 / 端口写成 `@TREE@`、`@WORK@`、
  `@PORT@` 等占位符，并在文件头注释写清替换方法和放置目标；
- 可运行测试脚本（`test.sh`、`*-test.sh` 或 `demo.sh`），可执行，通常使用临时目录
  （默认 `/tmp/opencode/...`，允许环境变量覆盖）、不冲突端口和独立实例；执行真实
  功能或配置断言，失败退出非 0，退出时清理进程和临时目录，不改动现有服务、宿主
  `/etc` 或系统 unit 目录。

可按包的形态选择要记录的内容，不必只写一段文字说明：

- 有 `systemd` 集成时：可记录 service / 多实例 service / drop-in / `EnvironmentFile`
  模板，写清 unit 名、路径占位符和 `systemctl daemon-reload` / 权限注意事项；测试脚本
  可用 `systemd-analyze verify` 检查渲染后的 unit，并尽可能用临时 service 做真实启动；
- 有运行时加载库时：配置模板可写出实际的 `Environment=LD_PRELOAD=...` 和/或
  `EnvironmentFile` 里的 `LD_PRELOAD=...`，需要 profiling 时写对应选项（如有）与
  my.cnf / 产品配置项；测试脚本建议验证实际映射 / 加载结果，而不只看启动退出码；
- 有服务配置时：可给最小可用 `.example`，注明与共享/现有实例隔离的方法和哪些选项由
  使用者按环境调整。

`share/` 是包的使用材料和本地验证入口，不会在 install 时复制进安装树；适合放可回顾
的文本、模板和脚本，临时构建产物、密钥、真实用户路径或机器专属状态不适合放进去。
面向用户的手册可以指向 `share/`，配置细节和测试脚本以包内 `share/` 为准时，就不用在
多个文档里重复维护。

## 2. 版本声明原则

只声明**我们主动适配**的版本：有兼容性判断、补丁、构建参数差异的线。

依赖线默认按 PHP 系列判断，**不默认共用**。判断顺序：

1. **消费者源码**：PHP `ext/<名字>` 用到的 API 在候选版本里是否还在、签名是否变了。
   先看 `config.m4` / `config0.m4` 和实际调用，再看目标版本的删除/变更记录。
2. **消费者构建检查**：`PKG_CHECK_MODULES` 的最低版本和模块名、`--with-*` 是否接受
   目录参数。这只给下界，不说明“越新越好”。
3. **依赖的兼容承诺**：`soname` / libtool version-info 是否变、major 是否声明 breaking。
   ABI 稳定只说明同 soname 的旧二进制还能跑，不说明旧 PHP 扩展能用新头文件编译。
4. **该系列的主流栈**：PHP 分支发布/维护期内，Fedora / Debian / Remi / PHP 官方 CI
   实际装的是哪条线。EOL 系列优先复现当时的稳定组合，安全更新只在该 major 线内追
   最新补丁，不跨 major。
5. **实测**：目标 PHP 系列 + 候选依赖线编译，至少检查 `php -m` 和该扩展的一个真实
   功能。

选线前还要看消费者的语言 / 编译器要求。扩展的 `config.m4` 可能钉死语言标准：例如
PHP 7.4 / 8.0 的 intl 强制 `-std=c++11`，而 ICU 74 起头文件要求 C++17，所以这两个
系列对 ICU 的硬上限是 73.2，和发行版主流栈无关；PHP 8.1 起 intl 才会在 ICU >= 74
时切到 `gnu++17`。这类上限要写在组件注释里。

只有源码兼容、实测通过、且不违背该系列主流栈时才共用一条线。`libffi` 3.8 的
soname 是 `libffi.so.8`，PHP 只要求 `>= 3.0.11` 并使用稳定 API，所以可以在所有系列
共用；OpenSSL 1.1.1 / 3.x、libxml2 2.11 / 2.15、ICU 这类会破坏旧系列源码编译或
偏离当时主流栈的，必须按系列分线。没有实测的系列不写进 `LINES` /
`PRODUCT_DEP_LINES`。但组件要覆盖产品支持的每个系列：暂时没实测的系列先标成待测并
记录，补测后再补线；不能把“只做最新系列”当成结论。

- 共用一条线时，在组件注释里写清依据（soname、PHP 最低版本、覆盖的系列），不需要
  逐个系列写约束；默认线仍只写在 bundle 的 `[deps]`，或约束剩下的唯一可用线。
- 例外必须写：某个系列与某条线不兼容（如 PHP 7.4/8.0 不能用 libxml2 2.12+，
  也不能用需要 OpenSSL 3.x 的 libcurl 8.23），写进组件或产品的约束，并注释原因。
- 主线默认只写一处：bundle 的 `[deps]`。组件约束只写“允许/不允许”的事实，
  不重复默认值。
- 看到 `注意: xxx 自动使用唯一可用线` 时：说明没有默认线，只是约束恰好只剩一条。
  要么在 bundle 里写明确默认（推荐），要么把约束收敛成只写例外。

### 2.1 什么时候新增版本线

新增一条线之前先回答四个问题，四个都说“是”才值得加：

1. **产品需要吗**：这个产品的构建或运行真的需要它（上游要求、修 bug、安全更新、依赖联动）。
2. **有必要主动适配最新吗**：最新版是我们想主动支持的目标，而不是“上游发了就加”。
   不追每个新版本；当前主线稳定就先用主线。
3. **产品支持吗**：recipe 的 `LINES` / 兼容矩阵允许这个系列用这条线，能编过、能跑。
4. **有特殊收益吗**：新功能、新 API、性能优化，或者修掉了当前主线上的问题。

四条都不成立就不加。不加不是缺漏，是刻意选择；“能编过”不等于“值得加”。

加线之后要：写 catalog 地址、跑 `phprt audit`、走完整构建验收，并在注释里写清适配理由。

给 agent 的边界：

- 不能拿“默认最新”当借口跳过已知的不兼容、构建失败或行为差异。
- 不能为了“可配置”新增未验证的线；每条线都要有 catalog 地址并通过构建。
- 不要把同一个默认线在每个系列里重复一遍，也不要靠约束恰好剩一条来隐式选线。

## 3. 先取真实下载地址

catalog 里的 `url` 必须是上游实际提供文件的地址。先查候选地址是否跳转：

```bash
curl -sSI --max-time 15 https://www.openssl.org/source/openssl-3.5.9.tar.gz | grep -iE '^(HTTP/|location:)'
```

输出示例：

```text
HTTP/2 301
location: https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz
```

## 4. 跳转怎么判定，怎么写

| 情况 | 写法 | 例子 |
| --- | --- | --- |
| 跳到另一个站点 | 写**跳转后的最终地址**，并加注释说明从哪跳来 | `openssl.org` → `github.com` |
| 同一发布方的临时签名或 CDN 跳转 | 写稳定的发布地址，不写带签名参数的临时地址 | `github.com` → `release-assets.githubusercontent.com` |
| 不跳转 | 写原地址 | `php.net`、`pecl.php.net`、`curl.se`、`nginx.org` |

跳转后换站点的地址必须写成最终地址，原因是下载器按 catalog 里的原始主机做三件事：

- 只有 `https://github.com/` 开头才追加镜像（`crates/download/src/candidate.rs`）
- GitHub 直连用 30 秒短超时，失败后尽快换镜像
- 站点并发按主机分桶，GitHub 主站和镜像共用一个桶

写成会跳转的旧地址时，这三条规则都按旧主机判断，等于全部失效。

注释写清跳转关系，便于下次升级时核对。示例：

```toml
# OpenSSL 官方发布页只做跳转：https://www.openssl.org/source/openssl-<版本>.tar.gz
# 会 301 到 GitHub Releases，所以这里直接写跳转后的最终地址。
[openssl]
"3.5" = { version = "3.5.9", url = "https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz", sha256 = "603f5602..." }
```

规则：

- 已有注释不删除。升级版本、换地址时同步更新注释内容，保留原意。
- 注释只解释「为什么是这个地址」，不复述版本号。
- 同一上游的 tag / 资产命名不统一时，只能手工写 catalog。例如 ICU 73.2 / 77.1 是
  `release-73-2` + `icu4c-73_2-src.tgz`，78.3 / 79.1 是 `release-78.3` +
  `icu4c-78.3-sources.tgz`；`upstream/*.star` 只覆盖能统一规范化的线，
  `catalog update` 对这类线报“无候选”是预期行为，不要为它扩通用正则。

## 5. 填 sha256

有官方校验值时写入 `sha256`。没有时先用 phprt 自带的下载把包拿全，再计算：

```bash
# 先写一条只有 version / url 的占位线（不写 sha256），再用 phprt 自带的下载拿全
cargo run -- install php@8.5 --downloads
cargo run -- install --type=runtime-lib <dep>@<线> --downloads   # 只加了依赖库时
tar -tzf <下载缓存>/<项名>/<包名> >/dev/null   # 确认包完整
sha256sum <下载缓存>/<项名>/<包名>
```

- 不要在下载未完成时算哈希：半截文件会得到一个能写进 catalog、但每次下载都校验失败
  的错误值。先 `tar -tzf` 能完整列出，再算。
- `sha256` 用于缓存校验，也用于下载完成后的校验。
- 没有 `sha256` 时只能按远端大小校验，见 [USER.md](../manual/USER.md) 第 8 节；回填前不要提交。
- 下载器直连失败会按 `phprt.toml` 的 `proxy_urls` 换镜像；外部下载器只作为缓存预热，
  不要用它拼 phprt 的分片缓存。

## 5.1 一条线的补丁数组

每条线是一个数组，保存这条线发布过的所有补丁。默认选择取数组中**版本最大**的
那个，和数组顺序无关；新补丁直接加进数组，旧补丁保留不删。
适用于产品、组件和依赖库的所有线：

```toml
"8.4" = [
    { version = "8.4.14", url = ".../php-8.4.14.tar.gz", sha256 = "..." },
    { version = "8.4.13", url = ".../php-8.4.13.tar.gz", sha256 = "..." },
]
```

- 每个元素的 `url` 必须是该版本的真实地址；有 `sha256` 时要能通过校验；
- 版本号在同一条线里不能重复；
- 显式安装旧补丁、`--lock`、`scheme --lock` 都按版本在数组里精确查找；
  找不到就报错，不会改用最大版本（见 [LOCK.md](../manual/USER.md)）。

少了旧版本时 `install php@8.4.13` 报错并列出该线可用的版本。

## 6. 新增版本线

除 catalog 外，还要同步：

- 外部组件：`packages/components/<产品>/<名字>/package.toml` 的 `[compat.<线>]`，
  线集合必须和 `source.toml` 一致；如果新线需要不同的 Star，在同一条 `[compat.<线>]`
  里写 `recipe = "<名字>-<线>.star"`，并在同目录新增该 Star（写法见 CONTRACT §4.2）
- bundled 组件依赖线：产品包 `package.toml` 的单系列 `[components.<名>.deps]` 或多系列 `[components.<名>.deps."<系列>"]`
- 产品自己对依赖的约束：产品包 `package.toml` 的单系列 `[deps]` 或多系列 `[deps."<系列>"]`
- 默认线变化：`bundles/product/<产品>/<产品>@<系列>.toml`
- 新增产品系列：产品包 `packages/product/<产品>/`（`package.toml`、Recipe、`source.toml`）+
  `bundles/product/<产品>/<产品>@<系列>.toml`

### 6.1 provider dep

用另一份源码填某个依赖槽、保持 ABI 时，新增一个包。包名写构建变体，源码段写源码：

```toml
# packages/dep/zlib-ng-compat/package.toml
name = "zlib-ng-compat"
catalog = "zlib-ng"

[provides."2.3"]
zlib = ["1.3"]
```

Recipe 只声明构建参数与产物：

```python
# packages/dep/zlib-ng-compat/zlib-ng-compat.star
def target(ctx):
    self = ctx["self"]
    return dep(name="zlib-ng-compat", version=self["version"], url=self["url"],
               sha256=self["sha256"],
               build=autoconf(configure=["--zlib-compat", "--prefix={prefix}"]),
               artifacts=["lib/libz.so"])

TARGET = target
```

- `source.toml` 的源码段和查询规则（`[upstream]` 或 `[upstreams.<名字>]`）按上游项目
  命名；同一个段可以被多个包共用（native 包和 compat 包），补丁只写一处。需要按版本线
  使用不同查询规则时参考 `packages/dep/libpq/source.toml`（18 / 19 线分别引用
  `pg18` / `pg19`）。
- `catalog` 默认按类型生成：Component 为 `{product}-{name}`，Dep / Tool 为 `name`；
  只有共用其他源码段时才显式写。包名和源码段不同、只填别的槽时
  只写 `[provides]`，例如 `libjpeg-turbo` 填 `jpeg`。
- `[provides]` 的校验见 [CONTRACT.md](CONTRACT.md) §4.1。
- 新包线必须同时写进 `[provides]`，否则这条线不能被选来填槽。
- compat 只影响这个包的构建参数，不写进包名；不要再拆一个 `-compat` 源码段。
- 默认使用 provider 时改 Bundle 的 `[deps]`：`zlib = "zlib-ng-compat@2.3"`；
  消费者 `package.toml` 继续写依赖槽的逻辑线。

## 7. 添加产品

### 7.1 产品 recipe

路径是 `packages/product/<产品>/<产品>.star`。`TARGET` 必须是 `product(...)` dict。

产品级共享 profile 放在 `packages/product/<产品>/_profile.star`，只定义 `PROFILE`；
系列 recipe 用 `profile = PROFILE`。需要按系列改工具或编译参数时用
`extend_profile(PROFILE, ...)`，规则见 [PRODUCT.md](PRODUCT.md)。

```python
TARGET = product(
    name = "nginx",
    series = "1.29",
    needs = ["pcre2", "openssl"],
    build = autoconf(configure = ["--prefix={tree}", ...]),
    artifacts = ["sbin/nginx"],
    profile = PROFILE,
    desc = "nginx 1.29 本体",
)
```

- `name` 必须和目录名一致，`series` 必须和文件名一致。
- `version` / `url` / `sha256` 由 catalog 注入，不要写死。没有源码包的产品
  （目前只有 FrankenPHP）例外：在 `package.toml` 写 `version`，不提供
  `source.toml`，也不要在 catalog 里加下载条目；`profile.modes` 也可以为空。
- `bundled` / `bundled_disable` 是“产品源码包里自带哪些组件、没选中时怎么关闭”。
- `profile` 定义组件怎么挂到产品上，见 [CONTRACT.md](CONTRACT.md) 第 6 节。
- `prepare` 在产品源码准备（包括 fold 外部组件复制进产品源码树）之后、configure
  之前执行，和组件 `prepare` 一样写 shell 命令并进构建签名；用于产品级的前置生成，
  例如 PHP 源码树有外部扩展链接/复制时执行 `./buildconf --force` 重新扫描 `ext/`。
- `_profile.star` 里的 `tools` 声明构建期工具和版本区间；gcc / g++ 不在 `tools` 里，
  系列 recipe 用 `toolchain = TOOLCHAIN` 声明编译器档位。`post_install` 声明安装后
  写哪些文件、复制 CA、写组件 ini。
- 产品包 `package.toml` 的 `[deps]`（单系列）或 `[deps."<系列>"]`（多系列）可以约束依赖线。

#### 构建期工具 tools

工具分两类：

- 依赖或工具要编译 C++ 时，在自己的 recipe 里写 `toolchain = toolchain(gxx = [toolchain_range(min = "...")])`，
  最低版本按上游要求的 C++ 标准定并在注释里写依据；不要让产品替它声明 `gxx`。
- 宿主机命令（make / perl / m4 / cmake / nasm）：直接用 `tool(...)` 声明，
  不需要 catalog 记录；
- 可从源码构建的工具：在 `packages/tools/<名字>/<名字>.star` 写 `tool_target(...)`，
  并在同目录 `source.toml` 给版本线。

```python
# packages/tools/autoconf/autoconf.star
def target(ctx):
    self = ctx["self"]
    return tool_target(
        name = "autoconf",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = [tool("m4", min = "1.4")],
        build = autoconf(configure = ["--prefix={prefix}"]),
        artifacts = ["bin/autoconf"],
        desc = "构建期工具：phpize 需要 autoconf",
    )

TARGET = target
```

- 工具装到 `.phprt/build/tools/<名字>-<版本>-<签名前 8 位>`，跨产品复用；删 `.phprt/build/` 会重编。
- 工具不能声明 `needs`，只能声明 `tools`（工具依赖工具）。
- 编译器（`gcc` / `g++` / `gxx` / `cc` / `c++`）不能做成 Tool recipe，也不能写进
  `tools`；它们只属于产品 `toolchain`。
- catalog 里保留旧版本：一条线就是一个可选版本；节点可以用 `max` 收窄到旧版，
  同一次构建允许同名工具多版本并存。需要精确复现时 `--lock` 从 `state.tools` 取
  built 版本。
- 解析规则、签名和 `--downloads` 行为见 [TOOLS.md](TOOLS.md) 第 3 节。

#### 编译器档位 toolchain

产品需要限制或适配编译器时，在系列 recipe 里写 `TOOLCHAIN`：

```python
TOOLCHAIN = toolchain(
    gcc = [
        toolchain_range(min = "9", max = "13"),
        toolchain_range(min = "14", cflags = "-std=gnu17 -Wno-error=..."),
    ],
    gxx = [toolchain_range(min = "9")],
)

TARGET = product(name = "php", ..., toolchain = TOOLCHAIN)
```

- 档位不能重叠；`gcc` 档位只写 `cflags`，`gxx` 档位只写 `cxxflags`。
- 编译器太新需要兼容参数时加档位，不要用 `max` 把新编译器拒掉。
- 新系列要自己写完整的 `toolchain`，不要放进 `_profile.star`。

#### 产品域 domain

产品有专属的多选能力（PHP 的 sapi、线程模型，nginx 的编译模块）时，在**每个系列
自己的** recipe 里写完整的 `domain = {...}`，不要放进 `_profile.star`，也不要做共享
常量。段名就是命令行参数名，版本差异直接在该文件里体现；重复是允许的。

```python
TARGETS = {
    "cli": {
        "flags": ["--enable-cli"],
        "disable_flags": ["--disable-cli"],
        "artifacts": ["bin/php"],
    },
    "fpm": {
        "flags": ["--enable-fpm"],
        "disable_flags": [],   # 上游没有该参数时不要写
        "artifacts": ["sbin/php-fpm"],
        "config": {
            "user": {"type": "string", "flags": "--with-fpm-user={value}"},
        },
    },
}
TARGET = product(
    ...,
    domain = {
        "sapi": TARGETS,
        "thread_safety": {
            "support": ["nts", "zts"],
            "nts": {"flags": []},
            "zts": {"flags": ["--enable-zts"]},
        },
    },
)
```

- 每个条目至少写 `flags`；`disable_flags`、`config`、`requires` 按实际上游能力写。
- 不要根据 `--enable-*` 推断存在 `--disable-*`。必须查该版本的 `configure --help`
  或 `configure.ac`；不支持的禁用参数就不写，未选中时不生成。
- 默认选择写在 `bundles/product/<产品>/<产品>@<系列>.toml` 的 `[sapi] default` / `[thread_safety] default`，
  recipe 不写默认。
- 新增系列时同步检查：该系列声明的条目、bundle 默认值、条目的 configure 参数
  三者一致。`plan <安装目标>@<系列>` 和真实构建各跑一次。
- 规则见 [DOMAIN.md](DOMAIN.md)。

FrankenPHP 的 `domain` 不是多选段，而是产品输入表，声明也只有它自己用：

```python
DOMAIN = {
    "php_path": {
        "flag": "php-path",
        "required": True,
        "kind": "dir",
        "bin": True,
        "desc": "已经装好的 PHP 树",
        "hint": ["先安装带 embed 的 ZTS PHP"],
    },
}
TARGET = product(..., domain = DOMAIN)
```

- 输入名固定（`php_path`），命令行是 `--<flag>`，校验在 `src/domain/frankenphp.rs`。
- bundle 不写 `[php_path]`；默认值不适用，必填输入由用户显式给或 state 沿用。
- `bin = True` 时构建环境把 `<值>/bin` 前置到 PATH。

### 7.2 组件 recipe

默认路径是 `packages/components/<产品>/<名字>/<名字>.star`。单 Star 组件示例：

```python
def target(ctx):
    self = ctx["self"]
    return component(
        name = "lua-nginx-module",
        product = "nginx",
        source = "external",
        modes = ["dynamic"],
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["luajit"],
        env = {
            "LUAJIT_INC": "{dep:luajit}/include/luajit-2.1",
            "LUAJIT_LIB": "{dep:luajit}/lib",
        },
        desc = "OpenResty lua-nginx-module，动态模块",
    )

TARGET = target
```

- `product` 必填；`source` 是 `bundled` / `external`。
- 同一组件的不同版本线需要不同构建逻辑时，在 `package.toml` 的每条 `[compat.<线>]`
  里用 `recipe` 指向同目录的独立 Star；完整示例见 `packages/components/php/swoole/`
  （`swoole` 的 4.8 / 5.1 / 6.0 / 6.2 / 6.3 分别使用 `swoole-<线>.star`，仍是同一个
  组件包 `swoole`），契约见 CONTRACT §4.2。
- bundled 组件由产品 recipe 的 `bundled` 列表推导；`source_path` 覆盖产品 profile 的
  `bundled_path`（PHP 默认 `ext/{name}`）。
- external 组件必须有 catalog 的 url/version。
- `modes` 必须在该产品 profile 的 `modes` 里。PHP 内置扩展默认 `static`；上游
  `config.m4` 支持 `$ext_shared` 时同时写 `["static", "shared"]`，并在 `tools` 里加
  `autoconf`（shared 走 standalone / phpize）。上游硬编码 `ext_shared=no` 的（如
  PHP 的 `libxml`）只写 `static`，并在 recipe 注释里写明依据。
  上游强制 shared 的（如 7.4~8.4 的 `opcache`）只写 `["shared"]`，并用
  `default_mode = "shared"` 覆盖 profile 的 `static` 默认值。
- 同一个扩展在不同系列可能来源不同：例如 `imap` 在 8.3 及以前内置、8.4 起改走
  PECL；`xmlrpc` 在 7.4 内置、8.0 起改走 PECL。实现方式见 §7.3.1。
- 组件自己的开关写 `features`；有条件的能力用 `requires` 声明，不要写成
  `target(ctx)` 里的 `if`。
- 需要宿主机命令的 feature 用 `requires.commands`，不要塞进 `needs`。
- 整个 recipe 或某条版本线只支持部分原生平台时，用顶层 `PLATFORM` 或
  `LINES.<线>.platform`；feature 用 `requires.platform`。只允许
  `target_arch` / `target_os` / `target_family` / `target_pointer_width` /
  `target_endian` / `unix` / `windows`，发行版条件留给 bundle。
  自动选线会跳过不支持的线；显式指定不支持的线直接报错。
- 上游源码需要先改再编时，用 `prepare` 写 shell 命令；命令在构建前于源码目录执行，
  幂等（重复执行无副作用），会进构建签名。standalone 组件在自己的节点执行；fold 的
  external 组件在产品 `./configure` 之前执行，bundled fold 组件不执行。
  外部扩展同时支持 `static` 和 `shared` 时必须两种模式都声明和验证；static fold
  会把组件源码复制进产品源码树的 `bundled_path`（如 PHP 的 `ext/{name}`），并解析
  组件声明的 `tools`（如 buildconf 用的 autoconf）。
- `runtime_ignore` 是组件级运行时审计白名单（SONAME -> 理由）：只跳过该组件 standalone
  产物 `DT_NEEDED` 中出现、由某个 dep 提供、但不在本节点声明闭包里的告警。仅在已知
  上游版本线把库的加载交给宿主进程时按版本线写（如 swoole 4.8 / 5.1 的 `libbrotli`），
  不要用它掩盖漏写 `needs`；复制、`ldd` 解析和 RPATH 检查不受影响。
- 依赖的集成参数写 `dep_configure`，key 是 `needs` 里的依赖名，或某个 feature 的
  `needs` 里的条件依赖。

### 7.2.1 用 pkg-config 核对 needs 和 artifacts

写 dep / 组件 recipe 时，`needs`、`shared.artifacts`、`static.artifacts` 最容易漏。
dep 前缀里带 `.pc` 文件的话，先查一遍再写：

```bash
P=.phprt/opt/<名字>-<版本>-<build_id>/lib/pkgconfig   # 有的包在 share/pkgconfig

PKG_CONFIG_LIBDIR=$P pkg-config --libs <包名>
PKG_CONFIG_LIBDIR=$P pkg-config --static --libs <包名>
PKG_CONFIG_LIBDIR=$P pkg-config --print-requires-private <包名>
PKG_CONFIG_LIBDIR=$P pkg-config --variable=libdir <包名>
```

| 命令 | 拿到的信息 | 用来核对 |
| --- | --- | --- |
| `--libs` | 链接这个库时暴露的直接 `-l` | `shared.artifacts` 是否覆盖消费者会链的库 |
| `--static --libs` | 展开 `Requires.private` / `Libs.private` 后的静态闭包 | `static.artifacts` 和 `needs` 有没有漏 |
| `--print-requires-private` | 只有私有依赖名 | `needs` 漏没漏最直接 |
| `--variable=libdir` | 真实 lib 目录 | `ls` 对照 `.so` / `.a`、软链和 SONAME |

实例（webp，`libsharpyuv` 就是这样漏掉的）：

```bash
P=.phprt/opt/webp-6d911315/lib/pkgconfig
PKG_CONFIG_LIBDIR=$P pkg-config --libs libwebp
# -L.../lib -lwebp
PKG_CONFIG_LIBDIR=$P pkg-config --static --libs libwebp
# -L.../lib -lwebp -lm -lsharpyuv -lm
PKG_CONFIG_LIBDIR=$P pkg-config --print-requires-private libwebp
# libsharpyuv
```

`libwebp.pc` 写着 `Requires.private: libsharpyuv`，所以 `libwebp.so.7` 的 `DT_NEEDED`
里有 `libsharpyuv.so.0`。只声明 `lib/libwebp.so` 就会漏复制，运行时静默落到系统
`/lib64`。写了 `--static --libs` 或 `--print-requires-private` 这一步，就不会漏。

注意：

- 用 `PKG_CONFIG_LIBDIR` 而不是 `PKG_CONFIG_PATH`。前者替换默认搜索目录，后者是
  前置；用 `PATH` 会让系统 `.pc` 参与查询，可能查到别的版本。
- 输出是链接名 `-lfoo`，不是文件名，也不是 SONAME。还要 `ls` 那个 libdir、用
  `readelf -d` 确认实际是 `libfoo.so` 还是 `libfoo.so.1`。
- 同一个包有多个 `build_id` 前缀时，shared 和 static 是不同目录，别查错。
- `.pc` 的包名和 recipe 的槽名可能不同（`zlib-ng-compat` 提供的是 `zlib.pc`），
  按实际包名查。

phprt 自己也用这套机制：`build_env` 给每个 dep 前缀加 `lib/pkgconfig` 和
`share/pkgconfig`；静态节点的包装脚本在 `PHPRT_PKG_STATIC=1` 时给查询补
`--static`，shared 节点不补，避免把 `Libs.private` 里的静态库拉进 `.so`；shared 的 dep
链接了 static 依赖时例外，补 `--static`（见 CONTRACT.md 变体一节）。
手工核对时要自己显式写 `--static`。

这是**声明侧的检查**，不是运行时保证。它查不到的情况：

- dep 不带 `.pc`（如 bzip2），只能看 `readelf -d` 和 `ls`；
- `.pc` 自己漏写 `Requires.private`，所以它对“上游声明”也只如实反映；
- `--static` 会混进 `-lm` / `-lpthread` / `-ldl` 这类系统库，不要当成 artifacts 条目。

实际加载由安装后的运行时审计负责：`readelf -d` 查 `RPATH`，`ldd` 查整条传递链，
dep 提供的 SONAME 解析到非预期目录就报错，见
[DEPENDENCY-LAYOUT.md](../history/completed/DEPENDENCY-LAYOUT.md) §7.3。两边分工：
pkg-config 管声明，审计管实际。

### 7.2.2 依赖来源

来源能力属于使用依赖的产品 / 组件，不属于库本身。新增一个可切换来源的依赖时：

```python
needs = [
    need(
        "icu",
        sources = ["bundled", "managed", "system"],
        configure = {
            "bundled": ["-DWITH_ICU=bundled"],
            "managed": ["-DWITH_ICU={dep:icu}"],
            "system":  ["-DWITH_ICU=system"],
        },
    ),
]
```

- 只想要 managed 的依赖继续写裸字符串（`needs = ["libaio"]`），不要写
  `need(..., sources=["managed"])`。
- 默认来源写 bundle `[dep_sources]`；多来源的槽没有默认会直接报错。
- `bundled` / `system` 等价于没有这个依赖：不选线、不加载 dep recipe、不下载 /
  构建。参数里不能出现 `{dep:名字}`。
- 版本线只对 managed 有意义；非 managed 时写 `--dep 名字=<线>` 会报错。

### 7.3 PHP 版本事实

新增或适配一个 PHP 版本时，在 `packages/product/php-<系列>/package.toml` 登记内置
组件，在本目录的产品 Recipe 写 `BUNDLED_DISABLE`：

```python
# packages/product/php-8.5/php.star
BUNDLED_DISABLE = {
    "openssl": "--without-openssl",
    "libxml": "--without-libxml",
    "dom": "--disable-dom",
    ...
}
```

规则：

- 内置组件清单在 `package.toml` 显式登记：有独立 Recipe 的扩展写到 `[component_recipes]`；
  `core_components` 只放无法单独拆分的 PHP 核心扩展和内部组件（date/filter/hash/json/
  pcre/random/reflection/spl/standard、lexbor/uri 等）。上游可 static/shared 或可关闭的
  默认内置扩展（含 pdo / session）必须有 Recipe，并加入默认 Bundle 的
  `[default_components]`；`mysqlnd` 不单独登记，随 mysqli / pdo_mysql 隐式构建；清单从
  该 PHP 版本的 `configure --help` / 源码 `ext/` 查出来。
- `bundled_disable` 是每个 bundled 组件的关闭参数，一个组件一个参数，允许写成字符串，
  不允许列表或空格。
- 只有 PHP 会**自动启用**的内置扩展才必须写关闭参数。PHP 默认就关闭的扩展（如 intl）
  不需要加 `--disable-intl`：加了只会改产品签名，让已有安装树在第一次 `add` 时重编
  PHP。
- 只列 phprt 需要控制的 bundled 组件；`--enable-filter` 这类基础参数不放进表里。
- 未适配的 PHP 系列先写最小 `[component_recipes]` / `core_components`、`bundled_disable` 和默认 Bundle，等适配时再补全。

#### 7.3.1 同一扩展在不同系列来源不同

PHP 升级时会把扩展移出核心或并入核心。7.4 ~ 8.6 范围内的例子：

| 扩展 | 内置 | 外部（PECL） |
| --- | --- | --- |
| `imap` | 7.4 ~ 8.3 源码存在但未构建 | 8.4 起（`ext/imap` 只剩 tests） |
| `xmlrpc` | 7.4 源码存在但未构建 | 8.0 起 |

目前这两个扩展在仓库里按未构建名字处理，没有 Recipe；以后真加 recipe 时按这里的步骤写。

这种组件按系列区分来源，做法是：

- 各产品系列的 `bundled` 只列该系列真正内置的扩展；外部系列的 `bundled` 里不写。
- component recipe 用 `ctx["is_bundled"]` 决定 `version` / `url` / `sha256`：
  内置时取 `ctx["product_version"]`，`url` / `sha256` 留空；外部时取 `self`。
- `[compat]` 只覆盖外部来源的系列，`source.toml` 里只放这些系列的线。
- bundle 顶层的默认线只写在外部来源的系列；内置系列不写，靠 `bundled` 加载。
- 默认 mode 跟着 source 走：内置 `static`，外部 `shared`；组件可以用 recipe 的
  `default_mode` 覆盖，选择时也可以显式写。
- 选线和 `LINES` 的产品范围校验只对外部来源的系列生效；内置系列即使 recipe 带
  `LINES` 也不参与选线，不需要版本线。

### 7.4 默认启用

默认集合写在 Bundle：

- `bundles/platform/fedora43.toml`（默认）与 `debian13.toml`（非默认）：跨产品共享的 `[deps]` / `[dep_sources]` / `[dep_options]`；
- `bundles/product/<产品>/<产品>@<系列>.toml`（default Tag）与 `<产品>-<tag>@<系列>.toml`（非默认 Tag）：产品形态默认和覆盖。

Product Bundle 使用固定布局：`[product]`（Header + 产品 `features`）、`[components]`
（外部组件默认线）、`[deps]`、`[dep_sources]`、`[dep_options]`、`[component_options]`、
domain 段、`[target...]` 和文件最后的 `[default_components]`，例如：

```toml
[product]
product = "php"
series = "8.5"
package_name = "php"
tag = "default"

[components]
swoole = "6.2"

[component_options.openssl."8.5"]
features = ["argon2"]

[component_options.gd."8.5"]
features = ["jpeg", "webp", "freetype"]

[dep_options.libxcrypt."4.5"]
variant = "static"

[default_components]
openssl = {}
curl = {}
libxml = {}
```

规则：

- `[component_options.<组件>."<作用域>"]` 提供“组件被选中时”的默认 `mode` / `features` /
  `deps`，不决定是否默认安装；外部组件作用域是版本线，bundled 组件作用域必须是当前
  产品系列。
- `[dep_options.<槽>."<包@包线>"]` 提供依赖 / Provider 默认 `features` / `variant`；
  同名包可写 `"<包线>"`，按最终 `(slot, package, package_line)` 匹配，逻辑线只参与约束。
- `[default_components]` 决定默认安装集合，条目只能是 `{}`，必须放在文件最后。
  旧 `[component_presets]` / `[dep_features]` / `[dep_variants]`、顶层裸 Header /
  组件线 / `features`、内联默认组件 Options 都会被拒绝并给出迁移提示。
- 默认组件可以写产品包 `[component_recipes]` 登记且有 component recipe 的 bundled 组件，也可以
  写兼容当前系列的外部组件；外部组件按 profile 的 source 默认 mode 安装。
- 有依赖的 bundled 组件必须和依赖一起进入方案；`component_options.deps` 转发按最终
  依赖槽 / Provider / 包线校验，漏写或不可达报错。
- 未适配的产品系列不写 `[default_components]`，等价于空表。
- 未知 feature / mode / variant 名始终报错；已声明但当前条件不满足时，Bundle 默认告警
  并丢弃该 feature，CLI / State 显式选择报错。
- State 只保存带作用域的显式 Options，Bundle 默认不写入 State；旧 State 迁移为
  `migrated` 快照（同作用域生效、换线 / 换 Provider 不继承，`show` 标明来源）。
- 平台条件表写 `[target."<triple>"...]` 或 `[target.'cfg(...)'...]`，可覆盖 `deps` /
  `dep_options` / `component_options` / `default_components` 和白名单 domain 默认；
  `target` 是保留字段。

### 7.5 PHP 8.5 当前默认

PHP 7.4–8.6 的 zlib / jpeg 依赖线在 `bundles/platform/fedora43.toml`：
`zlib = "zlib-ng-compat@2.3"`、`jpeg = "libjpeg-turbo@3.1"`。各系列 `[deps]` 不重复；
消费者 recipe 的 zlib 允许线仍是逻辑线 `1.3`，jpeg 槽同样只写逻辑线 `3.1`。
`bundles/product/php/php@8.5.toml` 当前形态（节选）：

```toml
[product]
product = "php"
series = "8.5"
package_name = "php"
tag = "default"

[components]
swoole = "6.2"
xdebug = "3.5"
ssh2 = "1.5"
# ...其余外部扩展

[deps]
openssl = "3.5"
libcurl = "8.23"
# ...其余依赖默认线

[sapi]
default = ["cli"]

[thread_safety]
default = "nts"

[component_options.ffi."8.5"]
mode = "shared"

[component_options.openssl."8.5"]
features = ["argon2"]

[component_options.gd."8.5"]
features = ["jpeg", "webp", "freetype"]

[component_options.zip."8.5"]
deps = { libzip = ["encryption"] }

[component_options.sqlite3."8.5"]
deps = { sqlite = ["column_metadata"] }

[component_options.pdo_sqlite."8.5"]
deps = { sqlite = ["column_metadata"] }

[default_components]
openssl = {}
curl = {}
libxml = {}
zlib = {}
sqlite3 = {}
pdo_sqlite = {}
zip = {}
# ...其余默认扩展
```

`[components]` 是外部组件默认线，`[deps]` 是依赖库默认线；bundled 组件没有版本线，
不能写 `[components]`。`swoole` / `xdebug` / `gd` 等不在默认集里，需要 `add` 或
`--component` 显式选择；选中时使用匹配作用域的 `[component_options]`。默认集只在
首次写 State 时 seed，Bundle 默认 Options 不落盘。

### 7.6 PHP 8.6 当前默认

PHP 8.6.0 已正式发布；`bundles/product/php/php@8.6.toml` 与 PHP 8.5 一样使用
`[product]` / `[components]` / `[component_options]` / `[default_components]` 布局。
外部组件默认线只有当时支持 8.6 的版本（`ssh2 = "1.6"`、`amqp`、`ast`、`mailparse`、
`parallel`、`opentelemetry`、`mongodb`、`inotify`、`dio`、`ev`、`excimer`、`deepclone`、
`xhprof`、`brotli`、`zstd`）；`gd` 在 8.6 新支持 `tiff` / `heif` / `imagequant` /
`uhdr`，均可通过 `--component gd=feature:[...]` 或 `[component_options.gd."8.6"]`
显式启用。`php-full-ext@8.6` / `php-zts-embed@8.6` 通过各自 `[product].tag` 与
`[components]` 隔离，不跨文件混用产品 Options。

## 8. 新增 recipe 的防错清单

loading 时会直接拒绝下列写法，不会静默忽略：

| 场景 | 规则 |
| --- | --- |
| 任何 `Target` | 只能写 contract 里的字段；未知字段直接报错（`host_tools` 已删除） |
| dep / component / tool 的 `tools` | 不能写编译器 `gcc` / `g++` / `gxx` / `cc` / `c++`；编译器只属于产品 `toolchain` |
| tool recipe | 有 catalog 段时只能 `tool_target(...)`；没有 catalog 段时要么只做系统检查，要么在 recipe 里写 `version` + `make`（无源码工具）；不能有 `needs`、产品 / 组件字段 |
| toolchain | 至少声明 `gcc` / `gxx` 之一；档位不能重叠；`gcc` 只写 `cflags`、`gxx` 只写 `cxxflags` |
| component | `product` / `modes` 必须和产品 profile 对得上；默认 mode 必须在 `modes` 里，不写才按 profile 推导；bundled 必须出现在产品 `bundled` 里 |
| bundle | 组件默认线必须在 `LINES[线].product` 里包含该系列，且线在 catalog 里；写错直接报错，不会自动改用唯一可用线 |
| bundle 平台表 | 只允许 `[target...]` 覆盖 `deps` / `dep_options` / `component_options` / `default_components` 和白名单 domain 默认；未知键、越界 cfg key、同层标量冲突都直接报错；`target` 不进入 domain |
| recipe 平台声明 | `PLATFORM` / `LINES.<线>.platform` / `requires.platform` 只允许 Target 键；产品平台不满足立即报错，组件 / 依赖只在进入最终依赖图后检查 |
| dep | 必须有 version / url；不能写产品 / 组件字段、`prepare`、`dep_configure`、`dependency_sources` |
| 依赖来源 | 能力写在消费边的 `need(name, sources=[...], configure={来源: [...]})`；`sources` 非空、每个来源都要有参数；dep recipe 不声明来源 |
| 产品系列 | 必须同时有 `packages/product/<产品>/<系列>.star` 和 `bundles/product/<产品>/<产品>@<系列>.toml`（Header `product` / `series` / `package_name` / `tag`）；catalog 系列集合要和 recipe 一致；catalog 没有该产品段时 recipe 必须写 `version` |

新增后至少跑：

```bash
cargo run -- plan <安装目标>@<系列>
cargo run -- audit <安装目标>@<系列>
cargo test --workspace
```

`plan` 会打印本次解析到的工具（host / store）和编译器档位；工具或档位有问题会在
下载前报出来。

**编译器 wrapper 两条路径**（[USER.md](../manual/USER.md) §10.3.2）：新 dep、组件、产品默认走 wrapper。

- 只有一条路径能编过、或装出来的结果不对时，在 recipe 顶层声明 `ccwrap = "required"` 或
  `"forbidden"`，注释写源码依据（文件和行号）和现象；不要靠改 bundle 默认绕过。
- 不写 `ccwrap` 时两条路径都要能编过（见 §9）。

## 9. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo run -- install php@8.5 --downloads
```

`--downloads` 会按 catalog 地址真实联网下载。网络受限时先设代理：

```bash
cargo run -- install php@8.5 --downloads --proxy http://127.0.0.1:10808
```

下载完成后再跑完整安装：

```bash
cargo run -- install php@8.5
```

新 dep / 组件 / 产品两条传参路径各完整编一次：

1. 默认（走 wrapper）。编完看批次日志目录的 `ccwrap-leak.log`：有宿主目录的 `-I` / `-L` 时，
   在 recipe 里关掉对应的可选项（例：net-snmp 的 `--without-nl`）；不能关的在 recipe 注释里写明原因。
2. 环境变量路径：复制一份资源目录（`packages/` 用软链接，`bundles/` 复制），在复制的 Platform Bundle
   加 `[toolchain.ccwrap]` `enabled = false`（测依赖库），或在 Product Bundle 加
   `[product_build.ccwrap]` `enabled = false`（测产品 / 组件），用 `--resources <复制的目录>` 在新根目录编。
   `plan` 里对应节点应显示 `ccwrap     env`。

两次都要成功，`ldd` 结果都落在 opt / 安装树。

带 `.pc` 文件的新 dep，安装后至少跑一次 §7.2.1 的 `--libs` 和 `--static --libs`，
确认 `needs` / `shared.artifacts` / `static.artifacts` 没漏。装完的树再用 `ldd`
核对一遍，避免库静默落到系统目录。

### 9.1 扩展自带测试

新加或升级组件后，要跑上游源码里的测试，不只看 `php -m`。以 intl 为例：

```bash
TREE=.phprt/php-8.6.0
SRC=<local_build_dir>/build-php@8.6/php/php-8.6.0   # 默认 .phprt/build/build-php@8.6/php/php-8.6.0

NO_INTERACTION=1 TEST_PHP_EXECUTABLE="$TREE/bin/php" \
  "$TREE/bin/php" -n "$SRC/run-tests.php" -q -j"$(nproc)" \
  -p "$TREE/bin/php" "$SRC/ext/intl/tests"
```

规则：

- shared 模式用安装树自己的 `php.ini` / `conf.d` 加载扩展；**不要**把
  `extension_dir` 指到组件的 `build/modules`，否则树里其它 shared（ffi、ssh2 等）
  会全部加载失败。
- `--EXTENSIONS--` 是 PHP 8.1 才有的：7.4 / 8.0 的 `.phpt` 不带，要手动
  `-n -d extension_dir=<树内 ext 目录> -d extension=<名字>.so`。
- 8.3 / 8.4 也有不带 `--EXTENSIONS--` 的用例（如 intl 的 `gh17469.phpt`），所以
  run-tests 的 `-n` 不能全局加；只有明确需要屏蔽 php.ini 的系列才加。
- 失败按三类记录：构建失败、加载失败、本地化数据差异。旧 PHP 系列 + 新 ICU 的
  `dateformat_*` 失败通常是 CLDR 期望值变化，不是扩展坏了；要写清原因，不要直接
  判为不支持。
- 测试目录放在项目的构建目录下，不写进安装树；原始输出归档到
  `tests/ci/history/<批次>/logs/`。
