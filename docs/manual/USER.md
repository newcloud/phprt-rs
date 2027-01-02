# phprt 用户手册

## 适用范围

本手册说明 phprt 的通用操作：命令行、项目配置、子命令与组件、安装流程、编译、下载、解压、输出、状态文件、锁定、宿主缺命令和 catalog 检查。命令示例默认在项目根执行，`--root` 默认是当前目录。

产品专用内容见 [PHP.md](PHP.md)、[NGINX.md](NGINX.md)、[GREATSQL.md](GREATSQL.md)、[PGSQL.md](PGSQL.md)、[REDIS.md](REDIS.md)、[BEANSTALKD.md](BEANSTALKD.md)、[KAFKA.md](KAFKA.md)、[OCI.md](OCI.md)；recipes 定制见 [RECIPES.md](RECIPES.md)；文档导航见 [README.md](README.md)。

<a id="toc"></a>
## 目录

- [1. 安装与目标](#install-targets)
- [2. 项目配置](#config)
- [3. 子命令与组件](#commands)
- [4. 使用流程](#flow)
- [5. 状态文件](#state)
- [6. 输出](#output)
- [7. 锁定与旧补丁](#lock)
- [8. 下载](#download)
- [9. 解压](#extract)
- [10. 编译与安装](#build)
- [11. 宿主缺命令](#host-commands)
- [12. catalog 更新](#catalog)
- [13. 校验与退出码](#validation)

<a id="install-targets"></a>
## 1. 安装与目标

<a id="cli-overview"></a>
### 1.1 命令行总览

```bash
phprt [-c <配置>] [--resources <目录>] [--platform-bundle <名字>] [--root <目录>] \
      [--global --prefix <目录>] <子命令> <安装目标>@<系列> [组件或目标] [选项]
```

| 参数 | 默认值 | 说明 |
| --- | --- | --- |
| `-c` / `--config` | `<root>/phprt.toml` + `<root>/phprt.local.toml` | 配置文件；指定后整体替换默认的两个配置文件，显式指定的文件不存在时报错 |
| `--resources` | 自动查找 | 资源目录（含 `packages/` 和 `bundles/`）；覆盖 `phprt.toml` 的 `resources`；显式值必须存在且含 `packages/`、`bundles/` |
| `--platform-bundle <名字>` | 状态记录；无记录时唯一 `default = true` | 选择 `bundles/platform/*.toml` 里的 Platform Bundle，取文件里的 `name`（如 `debian13`）；优先级 CLI > `state.platform_bundle` > 默认条目；全局参数，可写在子命令前后 |
| `--root` | `.` | 项目根目录；本地模式的工具目录默认 `<root>/.phprt` |
| `--internal-dir` | 无 | 本地模式专用；覆盖 `local_internal_dir`，可绝对或相对 |
| `--build-dir` | 无 | 覆盖 `local_build_dir`（本地）/ `global_build_dir`（全局）；可绝对或相对。本地默认 `<工具目录>/build`（即 `.phprt/build`），全局默认 `~/phprtbuild` |
| `--opt-dir` | 无 | 覆盖 `opt_dir`（本地）/ `global_opt_dir`（全局）；依赖库的共享存储。本地默认 `<工具目录>/opt`（即 `.phprt/opt`），全局默认 `~/phprtopt` |
| `--backup-dir` | 无 | 覆盖 `local_backup_dir`（本地）/ `global_backup_dir`（全局）；可绝对或相对 |
| `--download-dir` | 无 | 覆盖配置文件里的 `download_dir`；两种模式都可用 |
| `--log-batch <名字>` | 无 | 批次日志目录名，也是任务名。install / build / update / add / remove 总会开一个批次（不传时任务名是命令行本身，目录名是 `<命令行哈希前 8 位>-<时间>`），这次运行的 console 输出和全部构建日志写进 `<build-dir>/logs/<目录名>/`（build-dir 按 `phprt.toml` 的 `local_build_dir` / `global_build_dir` 或 `--build-dir` 确定，默认 `.phprt/build`）。写了它 stderr 会变成管道，进度条改为逐行输出。详见 §10.5 |
| `--parallel` | CPU 数 - 1 | 整机同时运行的编译任务总数；覆盖配置文件里的 `parallel`。每个节点的 make 都是完整的 `-j<parallel>`，分层并发时由一个共享 make jobserver 保证总数不超过它（见 §10.3.1）。所有子命令都接受。shell 里 export 的 `MAKEFLAGS` / `CMAKE_BUILD_PARALLEL_LEVEL` 不起作用 |
| `--nodes` | 按 `--parallel` 自动 | 同时构建的节点数；覆盖配置文件里的 `nodes`。`1` 表示按构建顺序逐个构建（见 §10.3.1） |
| `--global` | 关 | 全局模式：产品直接装到 `--prefix`，不生成项目安装树和入口 |
| `--prefix` | 无 | 全局模式的安装目录；`--global` 时必填，如 `/usr/local/php` |

有两种安装模式：

- **本地（默认）**：安装树、状态、入口都在项目里（`<root>/.phprt`；PHP 选中 `cli` 时还有 `<root>/myphp-<系列>`，非默认 Product Bundle 可在 `[sapi]` 写 `entry` 换名，如 `php-zts-embed` 用 `myphp-zts-<系列>`）。
- **全局（`--global --prefix <目录>`）**：安装树就是 prefix，状态和完成标记在 prefix 里，不生成项目入口；下载、解压、备份默认在 `~/phprtdownloads`、`~/phprtbuild`、`~/phprtbackup`。判定逻辑相同，提示里用绝对路径并带上 `--global --prefix`。

<a id="global-install"></a>
### 1.2 全局安装

把产品装到项目外的目录（如 `/opt`），状态和完成标记放在 prefix 里；不生成项目入口：

```bash
phprt --global --prefix /usr/local/php install php@8.5 --sapi="cli"
/usr/local/php/bin/php -v

phprt --global --prefix /usr/local/php install php@8.5 --sapi="cli,fpm"
/usr/local/php/sbin/php-fpm -v

phprt --global --prefix /usr/local/php add    php@8.5 swoole
phprt --global --prefix /usr/local/php remove php@8.5 swoole
phprt --global --prefix /usr/local/php list   php@8.5
phprt --global --prefix /usr/local/php scheme php@8.5
```

| 内容 | 位置 |
| --- | --- |
| 安装树 | `--prefix` 指定的目录（如 `/usr/local/php`） |
| 状态 / 完成标记 | `<prefix>/.phprt-state.json`、`<prefix>/.phprt-installed` |
| 源码解压 | 默认 `~/phprtbuild`，`--build-dir` 或 `global_build_dir` 可改 |
| 依赖共享存储 | 默认 `~/phprtopt`，`--opt-dir` 或 `global_opt_dir` 可改 |
| 下载缓存 | 默认 `~/phprtdownloads`，`download_dir` 或 `--download-dir` 可改 |
| ini 备份 | 默认 `~/phprtbackup`，`--backup-dir` 或 `global_backup_dir` 可改 |

重复安装、`--reinstall` / `--reset`、add/remove 的判定和本地一致；重装会把 `<prefix>` 改名成 `<prefix>-backup-<日期>`，提示里会给出实际路径。同一个 `--prefix` 只对应一个 `安装目标@系列` 实例；用另一个安装目标或系列安装到已有 prefix 会报身份冲突，请换 `--prefix` 或先移除旧实例。

<a id="targets"></a>
### 1.3 目标

所有涉及产品的命令都写 `安装目标@系列`：

```bash
phprt install php@8.5
phprt install php-zts-embed@8.6
phprt install php-full-ext@8.6
phprt install nginx@1.29
phprt plan php@8.5
```

- `安装目标` 由 Product Bundle 的逻辑 Product 和 `tag` 生成：`tag = "default"` 时就是
  逻辑 Product（如 `php`、`nginx`、`greatsql`），非 default Tag 是
  `{product}-{tag}`（如 `php-zts-embed`）。逻辑 Product 仍决定 Recipe / Component /
  Package 归属，安装目标只决定选哪个 Product Bundle 和独立安装实例路径。
- `系列` 是产品版本线，如 `8.5`、`1.29`；也接受该线上的补丁号（如 `php@8.5.12`、
  `php-zts-embed@8.6.1`）。补丁必须属于该安装目标候选 Bundle 引用的 Product Package
  的系列；同时匹配多个系列时报歧义错误。
- 同一个逻辑 Product、同系列可以选择不同 Tag 的 Bundle（例如 `php@8.6`、
  `php-zts-embed@8.6` 和 `php-full-ext@8.6`）；不会在缺少 default Bundle 时自动选择其他 Tag。
- 可用安装目标用 `phprt available` 查询，见 §3.7。
- 一条命令只处理一个产品。多产品就写多条命令：

```bash
phprt install php@8.5
phprt install nginx@1.29
phprt list
```

```text
error: install 只接受一个产品，例如 phprt install php@8.5；多个产品请分多条命令
```

没有默认产品、默认版本或当前上下文；`phprt add swoole`、`phprt install 8.5`、`phprt --php 8.5 plan` 都直接报错。

<a id="config"></a>
## 2. 项目配置

<a id="config-load"></a>
### 2.1 加载顺序

默认按顺序加载，后者覆盖前者，且只覆盖它写出的键：

```text
内置默认值
    < <root>/phprt.toml        项目默认配置，随仓库提交
    < <root>/phprt.local.toml  本机覆盖配置，进 .gitignore
    < 命令行参数
```

`phprt.local.toml` 是可选的，通常只写本机不同的几项，例如：

```toml
# phprt.local.toml，不进 Git
download_dir = "/data/downloads"
local_build_dir = "/data/build"
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
```

表（如 `[catalog]`）逐键合并，数组和标量整体替换。用 `-c/--config` 指定其他文件时整体替换上面两个文件，不自动叠加本地覆盖（显式指定但不存在会报错）。文件不存在时全部用默认值。

资源根包含同级的 `packages/` 和 `bundles/`，按下面的顺序确定：

```text
1. --resources <目录>
2. phprt.toml / phprt.local.toml 的 resources
3. <root>（需含 packages/）
4. 可执行文件所在目录（需含 packages/）
```

- 第 1、2 项是显式指定：必须存在且同时包含 `packages/` 和 `bundles/`，否则直接报错并
  说明来源（`--resources` 还是配置文件），不向默认位置回落。配置里的相对路径按
  `<root>` 解析，绝对路径原样使用。
- 第 3、4 项只在候选目录有 `packages/` 时命中；第 3 项命中时资源根是 `<root>`，
  否则命中可执行文件同级目录。安装包解压后，从其他项目目录执行时会使用可执行文件
  同级的 `packages/` 与 `bundles/`。
- 候选目录都必须有 `packages/` 且里面至少有一个 `package.toml`；全部落空时报错并列出
  尝试过的路径。
- 本次命令的读取和写回都使用最终确定的资源根；`catalog update` 和在线补丁检查只写回
  `packages/**/source.toml`（每个包自己的 `source.toml`）。不自动复制到项目，也不切换
  目录；写入失败时直接报错并给出路径。

<a id="config-sample"></a>
### 2.2 完整配置

```toml
# ---- 两种模式共用 ----
# 资源目录（含 packages/ 和 bundles/）；空时按项目根、可执行文件同级目录自动查找。
# 相对路径按项目根解析。
resources = ""

# 下载缓存；空时本地用 local_internal_dir/downloads，全局用 ~/phprtdownloads。
download_dir = ""

# ---- 本地模式（默认）----
# 工具目录（状态、安装树、缓存、备份）；空用 .phprt。可绝对或相对（相对项目根）。
# 项目根是 /www/blog 时：空 → /www/blog/.phprt，data → /www/blog/data，/opt/php → /opt/php。
local_internal_dir = ""

# 源码解压目录；空用 local_internal_dir/build（默认 .phprt/build）。可绝对或相对（相对项目根）。
# 依赖工作区按 build_id + opt 根隔离（deps/src/<包名>/<stem>-<short8>-<opt8>/），工具跨产品共享（tools/src）；
# 产品和组件按 build-<安装目标>@<系列> 分目录；锁在 .locks/ 下。
local_build_dir = ""

# 依赖库的共享存储；空用 local_internal_dir/opt（默认 .phprt/opt）。可绝对或相对。
# 依赖按 <包名>-<版本>-<8 位 build_id> 存放，跨产品复用。
opt_dir = ""

# 组件 ini 备份目录；空用产品 recipe 的默认位置（local_internal_dir/backup）。
local_backup_dir = ""

# ---- 全局模式（--global）----
# 只在 --global 时使用；相对 $HOME，也可以写绝对路径。
# 默认：~/phprtbuild、~/phprtopt、~/phprtbackup
global_build_dir = ""
global_opt_dir = ""
global_backup_dir = ""

# ---- 编译 ----
# 整机同时运行的编译任务总数；不写用 CPU 数 - 1，最少 1。--parallel 优先。
# parallel = 8
# 同时构建的节点数；不写按 parallel 自动定，1 表示逐个构建。--nodes 优先。
# nodes = 4
# 编译器 wrapper 的调用日志和泄漏审计（批次目录的 ccwrap.log / ccwrap-leak.log，§10.3.2）。
# 不写等于开，false 关闭；没有命令行参数。
# ccwrap_audit = false

# 运行时共享库布局：product-local（默认）/ shared-opt。
#   product-local：共享依赖复制到产品树的 lib/phprt，安装后写 $ORIGIN RPATH；
#                  产品树自包含，opt 可删，整树可搬迁。
#   shared-opt：   不复制；编译期给入口 ELF 写指向 opt 的绝对 RPATH。
#                  产品树依赖 opt 存活，不能单独搬走。
# 项目级选择，不提供同名 CLI 开关；phprt.local.toml 可覆盖；切换后必须重建。
dependency_layout = "product-local"

# 下载镜像，见本手册 §下载。
enable_github_proxy_download = "enable"
proxy_urls = ["https://gh-proxy.com/"]

# Go 模块代理：enable 时注入构建子进程的 GOPROXY；disable（默认）沿用宿主 go 配置。
goproxy_enable = "disable"
goproxy = ""

# Go 运行时来源：auto（构建环境里有满足版本的就用，否则用本地）/ local（只用本地）/
# system（只用构建环境里的，没有或不满足直接报错）。
goruntime = "auto"

# Go 的三个缓存目录（GOCACHE / GOMODCACHE / GOPATH）：
# local（放 <build>/goruntime/，默认）/ system（用构建环境自己的）/ auto（跟随实际用的 Go）。
gocache = "local"

# ---- 主线补丁检查 ----
# install / update / add / remove 在真正下载或编译前是否询问检查上游最新补丁。
# false = 不问、不查，直接用本地；default_answer 只能是 y / n。
[catalog]
ask_before_online_update = true
default_answer = "y"
```

并发数不进构建签名：改配置、加 `--parallel` / `--nodes`、换一台核数不同的机器，都不会触发重编。

`dependency_layout` 决定运行时共享库从哪里找，两种取值共用同一份声明闭包
（`needs` + 已启用 feature 的 `needs`）：

| 值 | 行为 |
| --- | --- |
| `product-local`（默认） | 共享依赖复制到 `{tree}/<产品 runtime.lib_dir>`（PHP / nginx / GreatSQL / FrankenPHP 是 `{tree}/lib/phprt`），入口产物写 `$ORIGIN` 相对 RPATH；产品树自包含，opt 可删 |
| `shared-opt` | 不复制；入口产物链接时写指向 `opt/<包名>-<版本>-<build_id>/lib` 的绝对 `DT_RPATH`；产品树依赖 opt 存活 |

- 复制按声明图求上界，不按真实 `DT_NEEDED` 精确裁剪；读 ELF 只用于安装后的双源对照诊断。
- 安装后会跑审计：清空 `LD_LIBRARY_PATH` 用 `ldd` 验证每个入口产物的非系统依赖都解析到预期目录；`product-local` 安装树里所有非符号链接 ELF 不允许残留指向本次构建 opt 的绝对 `RPATH` / `RUNPATH`（`shared-opt` 的入口 rpath 本来就指向 opt，不做这项检查）。声明闭包和实际 `DT_NEEDED` 不一致时告警，解析失败、库落到系统目录或残留 opt 绝对 rpath 时报错。组件 recipe 可以用 `runtime_ignore`（SONAME -> 理由）按版本线跳过“由宿主进程加载、未在声明闭包里”的告警；复制与解析检查不变。
- `dependency_layout` 和解析后的 opt 根都进构建身份：切换布局或改 shared-opt 的 opt 根会触发重建。
- `shared-opt` + `--global` 要求 opt 目录是绝对路径（默认 `~/phprtopt` 满足）。
- 产品把某个依赖自己装进产品树目录时，用产品 profile 的 `runtime.self_managed` 声明，phprt 不复制、也不写它的 opt rpath；见 [PRODUCT.md](../design/PRODUCT.md)。

<a id="config-priority"></a>
### 2.3 优先级与对应关系

优先级：命令行参数 > `phprt.local.toml` > `phprt.toml` > 内置默认值；用 `-c` 时这两个文件换成指定的那一个。对应关系：`--resources`/`resources`、`--internal-dir`/`local_internal_dir`、`--build-dir`/`local_build_dir`、`--opt-dir`/`opt_dir`、`--download-dir`/`download_dir`、`--backup-dir`/`local_backup_dir`、`--parallel`/`parallel`、`--nodes`/`nodes`；全局模式对应 `--build-dir`/`global_build_dir`、`--opt-dir`/`global_opt_dir`、`--backup-dir`/`global_backup_dir`。本地模式的相对路径按项目根解析；全局模式的相对路径按 `$HOME` 解析。

<a id="commands"></a>
## 3. 子命令与组件

<a id="command-list"></a>
### 3.1 子命令

| 命令 | 说明 | 写状态 | 改方案 |
| --- | --- | --- | --- |
| `list` | 扫描 `.phprt/*/state.json`，列出当前项目的安装实例 | 否 | 否 |
| `show <安装目标>@<系列> [--installed\|--pending]` | 查看该安装实例的组件及状态 | 否 | 否 |
| `available [--product <逻辑产品>] [--series <系列>]` | 列出仓库声明的全部 Product Bundle 及其安装目标 | 否 | 否 |
| `graph <安装目标>@<系列>` | 按当前方案打印依赖边，只包含本次构建闭包内的节点 | 否 | 否 |
| `plan <安装目标>@<系列> [目标] [--json] [--lock]` | 求解并输出构建计划 | 否 | 否 |
| `build <安装目标>@<系列> [--tag <TAG>] [--runtime-base <镜像>] [--load]` | 从已安装树产出最小 OCI 运行镜像；详见 [RUNTIME-IMAGE.md](RUNTIME-IMAGE.md) | 否 | 否 |
| `install <安装目标>@<系列\|补丁> [--reinstall\|--reset] [--lock] [--downloads]` | 下载、解压、编译并安装；只接受一个产品 | 默认是，`--downloads` 否 | 否 |
| `install <安装目标>@<系列> '组件列表' [目标]` | 用给定列表定义方案并构建（迁移 / 重建） | 是 | 替换 |
| `update <安装目标>@<系列> [--downloads]` | 保持方案和版本线，在该产品线上重新解析补丁并构建 | 默认是，`--downloads` 否 | 否 |
| `scheme <安装目标>@<系列> [--lock]` | 打印一条可复制执行的重建命令；`--lock` 附精确补丁 | 否 | 否 |
| `add <安装目标>@<系列> <组件> [--force] [--lock]` | 把组件加入方案并立即增量构建 | 是 | 是 |
| `remove <安装目标>@<系列> <组件> [--force] [--lock]` | 移出方案并删掉产物；静态组件重编 | 是 | 是 |
| `audit <安装目标>@<系列> [--json]` | 对照上游选项清单检查 recipe 的处置 | 否 | 否 |
| `catalog update [--dry-run] [--fill-sha256] [组件名...]` | 查上游最新补丁，写进 `packages/**/source.toml`（写前备份） | 否（改源码索引） | 否 |
| `buildimages add <引用> [--name <名字>] [--offline]` | 拉取并缓存 OCI 构建镜像 | 否（用户级缓存） | 否 |
| `buildimages list` | 列出本地缓存的镜像和实例 | 否 | 否 |
| `buildimages use <安装目标>@<系列> --image <镜像> [--instance-name <名字>] [--force]` | 用指定镜像新建或复用实例 | 是 | 否 |
| `buildimages use <安装目标>@<系列> --instance <名字> [--force]` | 复用已有实例 | 是 | 否 |
| `buildimages use <安装目标>@<系列> --host [--force]` | 回到宿主构建 | 是 | 否 |
| `buildimages rm <镜像> [--force]` | 删除镜像缓存；还有实例使用时拒绝 | 否 | 否 |
| `buildimages rm-instance <实例> [--force]` | 删除构建实例 | 否 | 否 |

<a id="command-args"></a>
### 3.2 通用参数

`install` / `update` / `plan` 另外支持：

| 参数 | 说明 |
| --- | --- |
| `--component <SPEC>` | 选择组件；可重复。`install` / `update` 成功后写入最终方案，`plan` 只预览不写状态 |
| `--dep <SPEC>` | 依赖槽的选择：`槽=版本线` / `槽=包@版本线` 简写，或 `槽=version:线,provider:包,source:来源,variant:形态,feature:[开关]`；可重复，也可用 `;` 写多条 |
| `--feature <SPEC>` | 产品 feature 集合表达式：在 bundle 默认上加减，`名字` 开启，`-名字` 关闭，`-*` 先清空默认；逗号分隔或重复。`--feature=` 清空表达式，`--feature=-*` 是显式空集合；值以 `-` 开头时必须写成 `--feature=-名字`，否则被当成另一个参数；成功后写进 state |
| `--disable-default-component <NAME[,NAME...]>` | 禁用该产品系列的默认组件；逗号分隔或重复，两种写法等价；`all` 清空当前基线，只能单独指定 |
| `--static` | 静态构建意图（PHP / nginx）：能 fold 的组件选 `static` 编入产品本体；主 unit 的依赖建 static 变体；本次 CLI 显式写了 mode（`shared` / `dynamic`）的组件除外；违反组件声明的 `constraints`（`conflicts()`）时直接报错；不触发 embed SAPI |
| `--strip` / `--no-strip` | 持久启用 / 禁用 Product Strip（Product、Builtin / External Extension 安装树）；构建成功后写入 state |
| `--strip-build-environment` / `--no-strip-build-environment` | 持久启用 / 禁用 Build Environment Strip（Dep、phprt 管理的 Tool）；构建成功后写入 state |
| `--lto` / `--no-lto` | 持久启用 / 禁用 Product LTO（Product、组件、扩展）；只覆盖 Product 的 `enabled`，具体配方取 `packages/toolchain.toml` 的 `[compilers.<族>.lto]`；构建成功后写入 state |
| `--lto-build-environment` / `--no-lto-build-environment` | 持久启用 / 禁用 Build Environment LTO（Dep）；只覆盖 Build Environment 的 `enabled`，具体配方取同一能力表；构建成功后写入 state |
| `--toolchain <FAMILY>` | 本次强制选择一整套工具链（当前支持 `gcc` / `clang`）：编译器、binutils 组和该族自带的 Linker（`clang` = clang + llvm-ar/nm/strip + lld）；只在 `install` / `update` / `plan` / `add` 接收；缺命令时报错，不走 Bundle 回退 |
| `--sapi <SPEC>` | PHP 的构建目标；如 `cli`、`cli,fpm=user:www-data,group:www-data`、`cli,embed-static`。见 [../design/DOMAIN.md](../design/DOMAIN.md) |
| `--thread-safety <VALUE>` | PHP 的线程模型；如 `nts`、`zts` |
| `--configure=ARG` | 追加给 PHP configure 的参数；每次一个，可重复。见 [../design/DOMAIN.md](../design/DOMAIN.md) |
| `--modules <SPEC>` | nginx 的编译模块；如 `http_ssl,http_v2` |
| `--php-path <PATH>` | FrankenPHP 的 PHP 树；必须已经装好、带 embed（`libphp.so` 或 `libphp.a`）和 ZTS。见 [PHP.md](PHP.md) |

持久化组件方案用 `add` / `remove`；`install` / `update` 把最终方案（包括 `--component` 和 `--disable-default-component` 的结果）写进 state，只预览用 `plan`。`--sapi` / `--thread-safety` / `--configure` / `--modules` / `--php-path` 在 `install` / `update` / `plan` 上接收；`add` / `remove` 沿用 state 里的选择。`--linker` 与 `--toolchain` 在 `install` / `update` / `add` / `plan` 上接收。`--feature` 在 `install` / `update` / `plan` 上接收。Strip 的四组开关在 `install` / `update` / `plan` 上接收；`add` / `remove` 沿用 state 里的策略。全局 `--platform-bundle` 在解析 Bundle 的命令上生效，选择规则见 §3.5。

Strip 是安装实例的持久构建策略，不是一次性命令开关：首次安装从 Platform Bundle 的 `[build_environment.strip]` 取默认值，Product Bundle 的 `[product_build.strip]` 按字段覆盖 Product Strip；两个范围分别保存到 `state.strip`，后续命令只覆盖对应的 `enabled`。`--reinstall` 保留 state 中的 Strip 策略（切换 Platform Bundle 也保留旧策略）；需要采用新 Bundle 配置时用 `--reset`。`scheme` / `scheme --lock` 的导出命令末尾带 `--strip`/`--no-strip` 和 `--strip-build-environment`/`--no-strip-build-environment`。

LTO 也是安装实例的持久策略，和 Strip 一样分成两个独立作用域：Build Environment LTO 管 Dep，Product LTO 管 Product、组件和扩展。Platform Bundle 的 `[toolchain.lto] enabled` 只给 Build Environment LTO 平台默认值；Product Bundle 的 `[product_build.lto] enabled` 才决定 Product LTO 默认值，未配置时默认关闭，不继承 Platform 的 LTO 开关。两个作用域分别按 CLI > `state.lto.<作用域>.enabled` > 对应 Bundle > 关闭解析：Product 的 Bundle 层是 Product Bundle，Build Environment 的 Bundle 层是 Platform Bundle。`--lto`/`--no-lto` 只覆盖 Product，`--lto-build-environment`/`--no-lto-build-environment` 只覆盖 Build Environment；四者在 `install` / `update` / `plan` 上接收，同组互斥；`add` / `remove` 沿用 state。`--reinstall` 保留两组 state 策略，`--reset` 重新采用 Bundle 默认；旧 state 缺失 `lto` 的已安装实例两个作用域按关闭，v15 单一 `lto.enabled` 迁移为两个作用域都取旧值。`scheme` / `scheme --lock` 末尾始终带两组显式开关。

- 当前 `fedora43` 平台默认启用 Build Environment LTO（GCC 配方 `-flto=auto -ffat-lto-objects`，以 `packages/toolchain.toml` 的 `[compilers.gcc.lto]` 为准），`debian13` 平台默认关闭；该平台开关不决定 Product LTO。
- nginx 和 GreatSQL 的 Product Bundle 写 `[product_build.lto] enabled = true`，Product LTO 默认开启；PHP 的 Product Bundle 不配置该表，Product LTO 默认关闭。
- PHP 7.4–8.6 的 recipe 顶层 `lto = "on"`，但 PHP 的 Product Bundle 不配置 `[product_build.lto]`，默认关闭；显式加 `--lto` 才开启，`--no-lto` 关闭，依赖仍按 Build Environment LTO 构建。PHP 8.6 由 php-src 的 `Zend.m4` 在检测到 `-flto` 时自动给 `LDFLAGS` 追加当前架构的 `-ffixed-*`（x86_64 为 `-ffixed-r14 -ffixed-r15`）；PHP 7.4–8.5 的 recipe 通过 `ctx["lto"]` 在 LTO 开启时用动态 profile 给 `LDFLAGS` 追加同类固定寄存器参数，并用 `php_lto_prepare` 修补旧版 libtool 的 `build/ltmain.sh` 让共享链接透传 `-flto` / `-ffixed-*` / `-fno-lto`；不支持该架构映射时解析期报错。这样 Zend HYBRID VM 的全局寄存器保持开启且参与 LTO。
- Product LTO 开启时产品、组件、扩展按当前编译器族配方注入 CFLAGS/CXXFLAGS 和链接参数；Build Environment LTO 开启时依赖注入同类参数；构建工具不注入。未实现的编译器族或 Linker 组合在解析期报错，提示改 `--linker` 或关对应作用域。
- 对应作用域的 LTO 开启且 Strip 开启时，产品树 / 依赖前缀里的 `.a` 静态库固定用 `--strip-debug`（GNU `strip` 或 `llvm-strip`，按编译器族），忽略配置的 `static_library_args`：只去调试信息，保留 fat 对象里的 LTO 段（`.gnu.lto_*` / `.llvm.lto`），这些库之后被链接时仍能参与跨库 LTO；`--strip-unneeded` / `--strip-all` 会删掉 LTO 链接需要的符号，LTO 时不用。归档里有 LLVM bitcode 成员（如 GreatSQL 在 Clang 下上游只加 `-flto`）时，Strip 工具处理不了，整个归档跳过，LTO 内容原样保留，原因写在该节点构建日志末尾（`strip: … 跳过（保留 LTO 内容）`），不打印到终端；LTO 关闭时出现 bitcode 成员报错。可执行文件和共享库仍按各自有效 Strip 策略处理。
- 不支持 LTO 的依赖在 recipe 里写 `dep(..., lto = "off")`（如 libaio 的 `.symver` 内联汇编）；只跳过该节点的 LTO 注入和身份记录，其他依赖仍按 Build Environment LTO。
- 使用上游原生 LTO 开关的 recipe 写 `lto = "self"`，通过 `ctx["lto"]` 读取当前作用域开关（Product Recipe 读 Product LTO，Dep Recipe 读 Build Environment LTO）；phprt 不注入统一 LTO 参数和 AR/RANLIB，但仍按开启处理 Strip 与身份，`build.json` 的 `lto` 记录带 `mode: "self"`。GreatSQL 用该模式按 `ctx["lto"]` 动态传 `-DWITH_LTO=ON/OFF`。

`--feature` 控制产品自己的布尔编译开关（如 nginx 的 `xcrypt`、GreatSQL 的 `rocksdb` / `router`）：

```bash
phprt install nginx@1.31 --feature=-xcrypt         # 在 bundle 默认集合上关掉 xcrypt
phprt install nginx@1.31 --feature xcrypt          # 在默认集合上开 xcrypt
phprt install nginx@1.31 --feature=-*,xcrypt       # 精确集合，只有 xcrypt
phprt install nginx@1.31 --feature=-*              # 显式空集合，一个都不开
phprt install nginx@1.31 --feature=                # 清空表达式，回到 bundle 默认
phprt install greatsql@8.4 --feature rocksdb       # 默认集合再加 RocksDB
phprt install greatsql@8.4 --feature router        # 默认集合再加 MySQL Router
phprt show greatsql@8.4                            # 看每个 feature 的默认值 / 当前值 / 说明
```

- 语法是 `名字` / `-名字` / `-*`，逗号分隔，也可重复；每一项都在 bundle 默认集合上加减，
  `-*` 先清空默认（`-*,a,b` 是精确集合）。旧写法 `...`、`[]` 报错并提示新写法。
- 多个 `--feature` 按顺序合成，后一个在前一个的结果上加减；同一列表里
  `x` 和 `-x` 同时出现直接报错。
- 不写 `--feature` 时按 bundle 默认值构建，默认行为不变。
- 表达式写进 `state.json` 的 `features`；bundle 默认值不写回 state。
- 未选中的 feature 会应用 recipe 里声明的关闭参数（如 `-DWITH_ROCKSDB=OFF`），
  避免上游默认 ON 的选项被悄悄编进来。
- 选中的 feature 可以带入依赖、额外 configure 参数、产物和安装后验证；产物直接
  落在同一个安装树，不需要另装一个产品。
- 改变 feature 集合会改变方案和指纹，`install` 会提示用 `--reinstall` 覆盖旧安装树。

`--static` 是一次性的静态构建意向：

```bash
phprt install php@8.5 --static
```

- `--static` 表示“要一个静态链接的产品”：主 link unit（产品和 fold 组件）按静态
  链接，它用到的依赖建 `static` 变体（只有 `.a`）。同时，能 fold 的组件
  （`modes` 里有 `static` 且 strategy 是 fold）会从默认的 shared 改成 static，
  编进产品本体；只有不能 static 的组件（例如 `swoole` 只声明 `shared`）保持动态。
  nginx 的 `static` 就是 `--add-module` 编进 nginx 本体，`dynamic` 仍是
  `--add-dynamic-module` 的 `modules/*.so`。
- `--static` 的优先级高于 bundle / state 记住的默认 mode，但低于本次 CLI 显式
  写的 `name=mode:...`。
- 本次 CLI 显式写 `name=mode:shared` / `name=mode:dynamic` 的组件优先于
  `--static`：它是独立 link unit，链接 shared 前缀，它的依赖也按 shared 变体构建。
  例如 `install php@8.6 --static --component gd=mode:shared` 只有 gd 和不能 static
  的组件是动态，其余能 static 的组件都静态编入 PHP；nginx 的
  `'lua-nginx-module=mode:dynamic'` 则保留 `modules/*.so`，此时 pcre2 的
  `constraints` 会报错（dynamic 模块借本体符号）。
- bundle 里的默认 mode 只是默认值。8.5 / 8.6 的 `ffi = { mode = "shared" }`
  在 `--static` 下会被改成 static，`libffi` 也用 static 变体；要让 ffi 保持
  动态，需要在本次 CLI 显式写 `ffi=mode:shared`。
- 同一个依赖被主 unit 和 shared 组件同时需要时，会按需建两份：两个 opt 目录、
  两个 `build_id`，目录名都是 `<包名>-<版本>-<8 位 build_id>`，不加 `-static` / `-shared`
  后缀。
- static 变体在 `CFLAGS` / `CXXFLAGS` 里追加 `-fPIC`：静态库可能被链进产品产出的
  共享库（PHP embed 的 `libphp.so`、共享扩展模块），不加会在链接时报
  `R_X86_64_32 ... can not be used when making a shared object`。
- 不产出 PHP 的 `libphp.a`。PHP 自身是否产出静态 embed 库由 SAPI 决定：
  7.4～8.6 都可以用 `--sapi cli,embed-static` 选 `--enable-embed=static` +
  `lib/libphp.a`（7.4 为 `lib/libphp7.a`）；它和 shared 的 `embed` 互斥。
  两者都受 `--static` 影响，但 `--static` 本身不改 sapi。
- 意向写进 `state.default_static`，后续 `add` / 不带 `--static` 的 `install` 沿用；
  `install --reset` 清掉记住的意向。
- 依赖的默认变体可以写在 bundle 的 `[dep_options.<槽>."<作用域>"] variant`，例如 nginx
  默认 `[dep_options.libxcrypt."4.5"] variant = "static"`：不带 `--static` 时
  openssl / pcre2 / zlib 仍按 shared 构建，只有 libxcrypt 构建 static。Bundle 默认值
  不写入 State；`--dep 'libxcrypt=variant:shared'` 可覆盖它。
- 依赖只声明一种变体时按声明构建：静态主 unit 也按实际声明的变体链接。plan 会
  显示实际变体。
- 两种变体都不声明表示不区分变体：这类 dep 没有 `.a` / `.so`（如纯 Lua 数据包
  `lua-resty-core`），只构建一次，`plan` 里不显示变体，`build.json` 的 `variant`
  为空，`state.json` 的 `deps.<名字>.variants` 字段省略。
- dep 也可以声明 `constraints`，约束它自己这一份：某种变体或开了某个 feature 时，不能链接
  某种变体的依赖、或必须同时开另一个 feature（字段见 CONTRACT.md）。`plan` / `install`
  在构建前报错，例如：

  ```text
  error[libzip-static-needs-static-zstd]: dep:libzip 是 static、开了 zstd 时不能链接 shared 的 zstd
    本次：libzip static（主 unit）
    原因：libzip 1.12.1 CMakeLists.txt 第 265～269 行：libzip 是 static 时固定链 zstd::libzstd_static，zstd 只有 shared 时 configure 失败
    改法：
      去掉 zstd：--dep 'libzip=feature:[-zstd]'
      zstd 改不了 static：它和 --runtime-lib 共用，两边都必须是 shared
      libzip 改 shared：--dep libzip=variant:shared
  ```
- 组件声明 `constraints`（由 recipe 的 `conflicts()` 构造）时，`when` 成立且父产品
  主 unit 以被禁止的链接方式构建点名的依赖就报错；`fact.thread_safety` 则是禁止
  父产品使用某个线程模型。这是声明而不是默认行为：本次 `--static` 让该依赖变成
  static 时，`plan` / `install` 在构建前直接报错，指出规则 id、方向、当前请求和
  可改法（换 mode 或去掉 `--static`），不会把依赖悄悄换成 shared 继续构建。默认
  （无 `--static`）安装本来就请求 shared，天然满足只禁止 static 的规则。线程模型
  约束同样只报错不改写：`parallel` 在 NTS 上报 `error[parallel-zts]`，提示改用
  `--thread-safety zts --reinstall` 或移除组件；ZTS 下正常求解，`remove` 始终允许。
  `reason` 非空时按原文打印；为空时打印规则所在的 recipe 与 id。`plan` 的
  `constraints` 段会打印
  `dep:pcre2  (父产品主 unit)  only shared  ← lua-nginx-module(dynamic)  [pcre2-dynamic-module]`
  或 `thread_safety:nts  (父产品主 unit)  only zts  ← parallel(shared)  [parallel-zts]`。
  典型场景是 nginx 的 dynamic 模块从主程序解析 pcre2 符号：nginx 静态链 pcre2 时
  只抽入自己用到的对象，模块加载会缺 `pcre2_dfa_match_8`。
- `plan` / `plan --json` 的 dep 节点会显示 `variant shared` / `variant static`；
  同一个 dep 需要两个变体时会出现两个节点。

Linker 由能力表 `packages/toolchain.toml` 的 `[linkers.*]` 和 `packages/buildflow.toml` 的 `[flow.*.linker]` 声明，
按工具链生成组合，用户可以强制指定：

1. `--linker`：用户强制指定组合，用它。
2. 没写时用选中编译器族的 `[compilers.<族>] linker`：`gcc` = `bfd`，`clang` = `lld`。

Platform Bundle 不配置 Linker；`[toolchain]` 里写 `linker` / `linker_fallback` 会报错并提示
改用 `--linker`。

```bash
# 默认组合：gcc + ld.bfd，clang（LLVM 工具链：clang + llvm-ar/nm/strip）+ lld
phprt install php@8.5
phprt install nginx@1.31 --toolchain clang

# 强制指定组合：缺工具时报错，不回落
phprt install greatsql@8.4 --linker mold
phprt install php@8.5 --toolchain clang --linker bfd   # clang + GNU ld，走 LLVMgold
phprt install php@8.5 --linker system                  # 跟随 /usr/bin/ld，不注入 -fuse-ld
```

- 两种来源都是 Requirement：只尝试这一个值，不回退。`--toolchain clang` 缺 `ld.lld` 时
  报缺命令（宿主提示 `sudo dnf install lld` / `sudo apt-get install lld`，OCI 构建实例自动
  装包；开着 LTO 也先报缺命令，不提示关闭 LTO），不退回 GNU ld。`plan` 的 linker 段
  `source` 是 `cli` 或 `toolchain`。
- `system` 只能用 `--linker system` 显式选：不注入、不探测，用哪个 Linker 取决于
  `/usr/bin/ld` 的 alternatives，也不进构建指纹。
- `--toolchain clang --linker bfd` 做 Clang ThinLTO 时有已知问题：只在 `__builtin_assume`
  / `__builtin_unreachable` 条件里读过的 hidden TLS 变量会留下 `NOTYPE` 未定义符号，
  `ld.bfd` 报 `TLS definition ... mismatches non-TLS reference`（PHP ZTS 的
  `_tsrm_ls_cache`，clang 21.1.8 实测）；lld 链接同一批对象通过。
- 缺工具时只在 `host_commands` 里提示；容器里先自动装包，装好后再解析一次。
- `env` method 只保证变量在环境里，不保证 recipe 真的转发：watcher / frankenphp / nginx 已经
  显式把 `LDFLAGS` 接进各自的链接命令（nginx 用 `make LINK='$(CC) '"$LDFLAGS"`）；bzip2 / libaio / luajit 的 Makefile 不读
  `LDFLAGS`，本阶段是已知限制。
- 解析成具名 Linker 时，`inputs_digest()` 记录解析后的名字和用到的 Flow 声明；
  `--linker bfd` 与 gcc 默认的 `bfd` 指纹相同。`system` 不产生额外指纹。

编译器族由 `packages/toolchain.toml` 的 `[compilers.<族>]` 声明，一个族就是一整套工具链：`cc` / `cxx` 命令、`binutils` 组（`gnu` / `llvm`）和该组的 `ar` / `ranlib` / `nm` / `strip` 命令，以及自带的 Linker `linker`。当前 `gcc` 用 GNU 组（`ar` / `ranlib` / `nm` / `strip`）和 `linker = "bfd"`；`clang` 用 LLVM 组（`llvm-ar` / `llvm-ranlib` / `llvm-nm` / `llvm-strip`）和 `linker = "lld"`。选择和声明分开：

- 每次都选出一个编译器族，优先级为 `--toolchain` > `state.compiler`（非 `--reset`）> Platform Bundle 的 `[toolchain] compiler` + `compiler_fallback`（有序回退）> 默认 `gcc`。`fedora43`、`debian13` 不写 `compiler`，即默认 gcc；`fedora43clang`（`--platform-bundle fedora43clang`）写 `compiler = "clang"`，产品默认用 clang。`plan` 的 toolchain 段 `family` 后括号里是来源（`cli` / `state` / `bundle` / `default`）。`--toolchain` 和 state 记录都是硬要求，不走回退；已安装实例切换编译器族必须加 `--reinstall` 或 `--reset`。
- 环境变量 `CC` / `CXX` 不再决定产品和依赖用哪个编译器，改用 `--toolchain` 或 Platform Bundle；工具节点仍用宿主默认编译器（`CC`，缺省 `gcc`）。
- 选定后检查该族全部命令（编译器和 binutils 组）都在 PATH，探测 `cc` / `cxx` 的版本、`-dumpmachine` triple，并对 C 和 C++ 各做一次编译加链接冒烟测试；不支持或探测失败的族在解析期报错。选中的命令会注入产品、组件和依赖的环境 `CC` / `CXX` / `AR` / `RANLIB` / `NM`，CMake 节点额外传 `-DCMAKE_C_COMPILER=` / `-DCMAKE_CXX_COMPILER=`（binutils 由 CMake 按编译器 ID 自动选同族工具，Clang 优先 `llvm-ar` 等）；LTO 开启时 `AR` / `RANLIB` 换成 LTO 配方的归档工具。工具节点仍按宿主工具链构建。
- Strip 按选中族的 binutils 组选工具和参数分组：`llvm` 组用 `llvm-strip` 和 Bundle 的 `[*.strip.llvm]` 参数，`gnu` 组用 GNU `strip` 和 `[*.strip.gnu]` 参数；工具节点始终用 GNU 分组。
- recipe 只声明兼容性，不选编译器：产品的 `toolchain(clang = [...])` 档位只在选中 Clang 时生效（`gcc` / `gxx` 档位只在选中 GCC 时生效），选中族的版本不在任何档位里时报错；产品、依赖、组件可用 `compiler_conflicts = [compiler_conflict("clang", min = "", max = "", reason = "...")]` 声明不兼容的族或版本区间。`--toolchain` 或 state 选中的族命中任一冲突时解析期报错，指出节点和原因；Bundle 的 `compiler` / `compiler_fallback` 会跳过冲突的候选并继续下一个，全部不成立时汇总报错。`phprt audit` 的 `compilers` 段列出所有节点的档位和冲突声明。
- 实际选中的编译器身份写入 `state.compiler`，`scheme` 对其导出 `--toolchain <族>`；`plan` / `show` 的 toolchain 段显示族与来源。`add` 在目标未安装或方案已存在时也会校验并记录本次编译器选择，不会静默丢弃 `--toolchain`。宿主缺选中族的命令（如 `gcc` 或 `clang` / `clang++`）时进入统一的 `host commands` 缺失清单，OCI 构建实例在 LTO 激活之前自动装包后重试；宿主上报缺命令和安装方法，不提示关闭 LTO。冒烟测试失败等其他原因且 LTO 开启时，提示关闭对应作用域的 `--no-lto` / `--no-lto-build-environment`。LTO 配方只按选中的族取，不再从 `cc --version` 猜族。
- 当前只支持宿主探测，不下载受管 LLVM 工具链（宿主缺 clang 时提示安装命令，OCI 构建实例自动装包）。Clang 的 LTO 配方在 `[compilers.clang.lto]`：编译和链接都注入 `-flto=thin -ffat-lto-objects`（Clang 的最终链接必须带 LTO 参数），归档工具 `llvm-ar` / `llvm-ranlib`，Linker 只允许 `system` / `bfd` / `lld`（默认是工具链自带的 `lld`，`system` / `bfd` 只在用户 `--linker` 显式指定时出现）。Linker 是 `lld` 时用它自带的 LTO 后端，只做一次 `-fuse-ld=lld` 的 thin LTO 编译链接冒烟测试；否则用 `clang -print-file-name=LLVMgold.so` 找 bfd 插件，并做一次 thin LTO 编译链接冒烟测试；找不到插件或冒烟失败时解析期报错，提示安装提供 `LLVMgold.so` 的包或加 `--no-lto` / `--no-lto-build-environment`。插件内容摘要进 LTO 身份。工具节点仍按宿主工具链构建，其签名与 `build.json` 记录宿主实际编译器，不跟随显式选择的编译器族；因此显式选择编译器且构建顺序里有要从源码编译的工具时，宿主默认编译器（`CC`，缺省 `gcc`）也必须存在，缺失时和 clang 一样进入 `host commands` 缺失清单（OCI 构建实例自动装包）。
- `lto = "self"` 的产品（GreatSQL）在 Clang 下仍由上游 CMake 控制 LTO：`WITH_LTO=ON` 时上游加 `-flto`（Clang 下为 full LTO），phprt 不注入 thin 配方。PHP 在 Clang 下开 `--lto` 只注入 Clang 配方，不加 GCC 的 `-ffixed-*` 固定寄存器参数。同时让 configure 不使用 ifunc（`ax_cv_have_func_attribute_ifunc=no`），绕开 Clang LTO 链接 PHP ifunc 时的段错误；AVX2 等实现仍在运行时按 CPU 选用。

`--php-path` 只对声明了这个输入的 FrankenPHP 生效：相对路径按 `--root` 解析，写进 state 时存绝对路径；路径含空格或 `~` 直接报错。`--php-path=` 不能用来清空必填输入。

`--configure` 只对 PHP 生效，其他产品使用会报错。参数必须写成 `--configure=--disable-zend-signals`；值以 `-` 开头，用空格分开会被 clap 当成新选项。本次给了就整体替换 state 里记录的参数，没给就沿用；只传 `--configure=` 表示清空。参数按给定顺序追加在 configure 末尾，按原样传递，不展开模板，也不经过 shell。

`install` / `update` / `add` / `plan` 还接受构建环境参数：`--image <镜像>`、`--instance <名字>`、`--instance-name <名字>`。本地没有镜像时自动拉取，选择写进 state，后续命令沿用；`plan` 只预览不写 state。见本手册 §编译与安装的 buildimages 和 [OCI.md](OCI.md)。

`install` / `plan` / `add` / `remove` 还支持 `--lock`：按 state 记录的实际补丁解析当前方案，只锁当前闭包里的节点，不写状态。`state.tools` 里记录过的 built 工具版本也参与锁定，优先于宿主；宿主工具不锁。CLI 显式选择会整体覆盖版本线 + 补丁；`update` 不接受 `--lock`，它就是升级入口。语义见本手册 §锁定与旧补丁。

<a id="component-spec"></a>
### 3.3 组件

组件 spec 与 `add`、`--component` 共用：

```bash
phprt add php@8.5 swoole
phprt add php@8.5 'swoole=version:6.2,dep:libcurl[ssl]'
phprt remove php@8.5 swoole

phprt install php@8.5 --component swoole
phprt install nginx@1.29 --component lua-nginx-module
phprt install nginx@1.30 --component ngx-brotli
```

```text
spec := 名字 [= 属性:值 [, 属性:值 ...]]

属性 := mode:挂载方式
      | dep:依赖[feature,...]
      | component:组件[feature,...]
      | feature:[名字,...]
      | version:线
```

解析规则：

1. `--component` 和 `install` 的位置方案列表都可以写多个组件：用 `;` 分隔，也可以重复传 `--component`，两种写法等价。`[...]` 里的分号不参与切分。
2. `add` 一次只加一个组件；多个组件请分多条命令。`add 'a;b'` 会报“一次只能指定一个组件”。
3. `--dep` 同理：`--dep 'a=...;b=...'` 里的 `;` 分隔多个依赖，和重复传 `--dep` 等价。
4. 旧的逗号方案列表继续可读，`mode:` / `dep:` / `component:` / `feature:` / `version:` 开头的片段并入前一个组件。
5. 名字后面的 `=` 和 `:` 等价：`curl=mode:shared` 和 `curl:mode:shared`。
6. `mode:` 的取值由产品 profile 定义：PHP 是 `static` / `shared`，nginx 是 `static` / `dynamic`。不写时用组件的 `default_mode`；组件没写这个字段才按 source 取默认值（PHP：bundled→static、external→shared；nginx：bundled→static、external→dynamic）。
7. `dep:依赖` 打开这个依赖的集成：按 recipe 的 `dep_configure` 给组件加参数，不向依赖传 feature。
8. `dep:依赖[a,b]` 在打开集成的同时把 `a`、`b` 转给该依赖；feature 之间也可以用 `+`。组件 `dep:` 列表是 delta：只在依赖的默认集合上加减，不会把默认值替换掉。
9. `dep:依赖[-a]` 显式关闭依赖 feature `a`，包括 bundle 里的默认值（例如关掉 x86_64 默认开的 libjpeg-turbo `simd`）。关闭项会写进 state，后续命令继续生效；再写 `dep:依赖[a]` 会重新打开。同一个方括号里同时开和关 `a` 直接报错。要清掉默认值写 `dep:依赖[-*,a]`。
10. `component:组件` 打开 PHP 组件依赖的集成：按 recipe 的 `component_configure` 给当前组件加固定参数；不把 feature 转给目标组件。目标组件由父组件 recipe 的 `needs` / `feature.needs` 自动带入方案并排在父组件前，`component:` 只影响参数和转发，不创建依赖边。
11. `component:组件[a,b]` 在打开集成的同时把 `a`、`b` 转给目标组件；feature 之间也可以用 `+`。转发列表是 delta：只在目标组件默认 feature 集合上加减；`component:组件[-a]` 显式关闭目标 feature `a`，关闭项写进 state，再写 `component:组件[a]` 重新打开。目标组件自己的 `feature:[...]` 在这些转发请求上加减，写 `-*` 时替换。同一个方括号里同时开和关 `a` 直接报错。
12. `feature:[a,b]` 打开组件自己的编译开关；开关可能在选中时额外引入一个依赖库或另一个 PHP 组件（如 `swoole=feature:[cares]` 会编 `c-ares`，redis 的 `feature:[session]` 会带入并依赖 `session` 组件）。必须带方括号；在 bundle `[component_options]` / state 上加减，关闭全部 feature 写 `feature:[-*]`，精确集合写 `feature:[-*,a]`。
13. `feature:` 在一次 spec 里只能出现一次，多个 feature 写在同一个方括号里；重复写同一个属性会报错。
14. 条件 feature（如 openssl 的 `argon2`、redis 的 `session`）在产品系列、依赖线或原生平台不满足时：CLI / State 显式选择直接报错并说明缺哪一条；Bundle 默认（来自 `[component_options]` / `[dep_options]`）告警并丢弃。错误文本会带上 Recipe 文件、`requires` 字段和当前平台事实。
15. 不写 `feature:` 时，选中组件使用匹配其作用域的 bundle `[component_options.<组件>."<线或系列>"]` 默认值；写了就覆盖默认值。State 只保存显式 Options，旧 State 会迁移为 `migrated` 快照并在 `show` 中标明。
16. `version:线` 指定组件自己的版本线；依赖库用 `--dep`。
17. 同一个组件只能出现一次；同一个依赖、同一个 component 目标、同一个 version 只能出现一次；`dep:` 按依赖名区分，`component:` 按目标组件名区分，同名的两条也报错。

示例：

```bash
# swoole 走 bundle 的 6.2 线
phprt add php@8.5 swoole
phprt install php@8.5

# swoole 固定 6.0 线，并把 ssl/nghttp2 转给 libcurl
phprt install php@8.2 --component swoole=version:6.0,dep:libcurl[ssl,nghttp2]

# 关掉 bundle 默认的 libjpeg-turbo SIMD，让 gd 链接非 simd 的依赖条目
phprt add php@8.6 'gd=mode:shared,dep:jpeg[-simd]'

# openssl 打开 argon2（需要 PHP 8.4+ 且 openssl 3.5/4.0）
phprt install php@8.5 --component 'openssl=feature:[argon2]'

# 选中 xsl 会自动带入依赖的 dom / libxml 组件
phprt plan php@8.5 --disable-default-component libxml --component xsl

# 把 feature 转给组件依赖（格式示意；配方需声明 component_configure）
phprt install php@8.5 --component 'swoole=version:6.3,feature:[sqlite],component:pdo[extra]'

# nginx 动态模块
phprt add nginx@1.29 lua-nginx-module
phprt install nginx@1.29

# Brotli 压缩（ngx_http_brotli_filter_module / ngx_http_brotli_static_module）
phprt install nginx@1.30 --component ngx-brotli
```

### 3.3.1 依赖 spec（`--dep`）

`--dep` 选择依赖槽。版本线和旧写法等价：

```bash
phprt install php@8.5 --dep openssl=4.0
phprt install php@8.5 --dep 'openssl=version:4.0'
phprt install php@8.5 --dep 'zlib=zlib-ng-compat@2.3'
phprt install php@8.5 --dep 'zlib=provider:zlib-ng-compat,version:2.3'
```

一次写多条用 `;`（等价于重复 `--dep`）：

```bash
phprt install php@8.5 --dep 'openssl=version:4.0;zlib=provider:zlib-ng-compat,version:2.3'
```

属性表：

| 属性 | 值 | 含义 |
| --- | --- | --- |
| `version` | 版本线或补丁 | 依赖槽的版本线；也可以写精确补丁 |
| `provider` | 包名 | 实际提供该依赖槽的包，如 `zlib-ng-compat`；必须和 `version:` 一起用 |
| `source` | `managed` / `bundled` / `system` | 谁来提供这个库 |
| `variant` | `shared` / `static` | 依赖构建成静态库还是动态库 |
| `feature` | `[开关,...]` | 依赖自己的 feature，在默认集合上加减；`-名字` 显式关闭，`-*` 先清空默认 |

- `source` 有 `managed` / `bundled` / `system` 三种。只有产品 / 组件在 recipe 的 `need()` 里为该槽声明了来源，才可以选 `source:`；没有声明的槽只能是 managed，写了会报错（例如 `component:intl 的 icu 没有声明来源`）。
- 默认链是 CLI > state > bundle 的 `[dep_sources]`。消费边只允许一个来源且 bundle 没写默认时直接用；允许多个来源却没人选时直接报错，不猜。
- `[dep_options.<槽>."<包@包线>"]` 按槽与最终依赖身份指定 `features` / `variant`；同名包可简写为 `"<包线>"`。只在依赖以 managed 进入闭包且作用域匹配时生效，不写入 State；未知 feature 名始终报错，条件不满足的默认 feature 告警丢弃，可用 `--dep '<槽>=variant:...'` / `--dep feature:` 覆盖。
- `managed`：phprt 独立构建，进共享 opt，可复用。`bundled`：产品源码自带。`system`：宿主提供。后两者都等价于没有这个依赖：不选线、不下载 / 解压 / 构建、不生成节点，只把消费边给的那条 configure 参数交给上游。
- 版本线只对 `managed` 有意义。来源是 bundled / system 时写 `--dep 名字=<线>` 会报错；要 phprt 构建请写 `--dep '名字=source:managed,version:<线>'`。
- `variant` 和组件的 `mode` 不是一回事：`mode` 说组件怎么挂，`variant` 说依赖产哪种库。优先级是 CLI `--dep variant:` > State 显式 variant（作用域匹配）> `--static` / `default_static` 静态意向 > 匹配的 Bundle `dep_options.variant` > 按 link unit 自动推导。显式 `variant:` 覆盖该 dep 的所有消费者；recipe 没声明这种变体时报错。
- `feature` 的三层规则和产品 `--feature` 一致：在 bundle 默认 / state 上加减，`-*` 先清空
  （精确集合写 `-*,a`）。组件 `dep:依赖[...]` 是同样的加减。名字必须是依赖契约里
  存在的 feature；显式开关写进 state，后续命令继续生效。

```bash
# 关掉 gd 的 jpeg 依赖默认 SIMD（保留其他默认值；jpeg 目前只有 simd）
phprt install php@8.6 --component gd --dep 'jpeg=feature:[-simd]'

# 在 libcurl 默认集合上追加 brotli
phprt install php@8.5 --component curl --dep 'libcurl=feature:[brotli]'

# 在 libcurl 默认集合上追加命令行程序（curl / wcurl / curl-config）
phprt install php@8.5 --dep 'libcurl=feature:[bin]'

# 让动态 curl 扩展链接静态 libcurl
phprt install php@8.5 --component curl=mode:shared --dep 'libcurl=variant:static'

# GreatSQL 的 ICU 改用 phprt 构建或宿主提供
phprt install greatsql@8.4 --dep 'icu=source:managed'
phprt install greatsql@8.4 --dep 'icu=source:system'
```

<a id="build-targets"></a>
### 3.4 构建目标

```bash
phprt install php@8.5 --sapi="cli"
phprt install php@8.5 --sapi="cli,fpm=user:www-data,group:www-data"
phprt plan php@8.5 --sapi="fpm"
```

优先级：CLI `--段名` > `state.sections.段名` > bundle 的 `[段名] default`。语法复用 `--component` 的逗号/`[...]` 切分规则；target 名、配置项名排序后参与构建身份。细节见 [../design/DOMAIN.md](../design/DOMAIN.md)。

<a id="scheme-plan"></a>
### Strip 配置（Bundle）

Platform Bundle 用 `[build_environment.strip]` 配置 Build Environment Strip（同时作为 Product Strip 的默认值）：

```toml
[build_environment.strip]
enabled = true

[build_environment.strip.gnu]
executable_args = "--strip-unneeded"
shared_library_args = "--strip-unneeded"
static_library_args = "--strip-debug"
```

Product Bundle 可用 `[product_build.strip]` 按字段覆盖 Product Strip（不改变 Dep / Tool）：

```toml
[product_build.strip]
enabled = true

[product_build.strip.gnu]
executable_args = "--strip-unneeded"
shared_library_args = "--strip-debug"
static_library_args = "--strip-debug"
```

两张表都可再写 `[...strip.llvm]`，字段与 `gnu` 相同，用于选中 `llvm` binutils 组
（`--toolchain clang`）时的 `llvm-strip` 参数。未声明时 `enabled = false`、两组参数都用
上述默认值；参数只支持 `--strip-debug` / `--strip-unneeded` / `--strip-all` 三个选项。
用哪一组由本次编译器族的 binutils 组决定，不在 Bundle 里选。Recipe 不声明
Strip；Strip 在安装收尾按文件事实处理 ELF 可执行文件（含 PIE）、共享库和非 thin
静态库，跳过普通文件、符号链接、`ET_REL` 和 thin archive。完整规则和失败恢复见
[../design/CONTRACT.md](../design/CONTRACT.md)。对应作用域的 LTO 开启时，静态库归档只做 `--strip-debug`，保留 LTO 段；归档里有 LLVM bitcode 成员（如 GreatSQL 在 Clang 下产出的 `.a`）时整个归档跳过，原因写进节点构建日志，LTO 关闭时出现 bitcode 成员报错（见上文 LTO 说明）。

### LTO 配置（Bundle）

Platform Bundle 的 `[toolchain.lto]` 只给 Build Environment LTO 默认开关；Product Bundle 的 `[product_build.lto]` 决定 Product LTO 默认值，不写按关闭（两者都只允许 `enabled` 布尔值）：

```toml
# bundles/platform/fedora43.toml：依赖默认开启 Build Environment LTO
[toolchain.lto]
enabled = true

# bundles/product/nginx/nginx@1.29.toml：产品默认开启 Product LTO
[product_build.lto]
enabled = true

# bundles/product/php/php@8.5.toml：不配置 [product_build.lto]，Product LTO 默认关闭
```

具体参数不写在 Bundle，由 `packages/toolchain.toml` 的 `[compilers.<族>.lto]` 提供：

```toml
[compilers.gcc.lto]
compile = ["-flto=auto", "-ffat-lto-objects"]
link = []
archive_tool = "gcc-ar"
ranlib_tool = "gcc-ranlib"
allowed_linkers = ["system", "bfd", "mold"]
excluded_arches = ["riscv64"]
```

`[toolchain.lto]` 只给 Build Environment LTO 提供 Platform 默认；`[product_build.lto]` 只给 Product LTO 提供 Product Bundle 默认，不写时按关闭，Platform 的 `[toolchain.lto]` 不会自动启用 Product LTO。两个开关分别解析、分别写入 `state.lto.product.enabled` / `state.lto.build_environment.enabled`，`scheme` 始终导出 `--lto`/`--no-lto` 与 `--lto-build-environment`/`--no-lto-build-environment` 两组显式开关。非 CLI 默认启用落在配方排除架构上时关闭并在 `plan` 文本输出 `reason`（JSON 字段 `note`），显式开启对应作用域报错；GCC 启用时探测 `liblto_plugin.so`、Clang 启用时探测 `LLVMgold.so`，并把插件内容摘要记入身份。

recipe 顶层 `lto` 只用于 Product / Dep：`"on"`（默认）由 phprt 按族配方注入；`"off"` 让节点不参与 LTO（Product 开启时拒绝 Product LTO，Dep 只跳过该节点，如 libaio）；`"self"` 由 recipe 自己用 `ctx["lto"]` 控制上游开关，phprt 不注入统一参数和 AR/RANLIB，如 GreatSQL 的 `WITH_LTO`。PHP 7.4–8.6 使用 `"on"`：8.6 由上游 `Zend.m4` 自动补固定寄存器链接参数，7.4–8.5 由 recipe 用 `ctx["lto"]` 按架构把固定寄存器参数加入动态 profile 的 `LDFLAGS`。完整规则见 [../design/CONTRACT.md](../design/CONTRACT.md) 的 LTO 策略。

### 3.5 构建方案

```text
无 state：
    方案 = bundle 的 [default_components] - --disable-default-component + --component
有 state：
    方案 = state.components - --disable-default-component + --component
```

- 默认值来自 Platform Bundle（`bundles/platform/*.toml`，由 `--platform-bundle <名字>` / `state.platform_bundle` 选择；未指定时要求有且只有一个 `default = true`，当前默认 `fedora43.toml`，`debian13.toml` 和 `fedora43clang.toml`（同 fedora43，默认编译器族为 clang）是非默认可选配置）和 Product Bundle（`bundles/product/<产品>/<产品>@<系列>.toml`，默认 Tag；非默认 Tag 为 `<产品>-<tag>@<系列>.toml`），优先级 Product > Platform。Product Bundle 用 `[product]` 表写固定 Header（`product` / `series` / `package_name` / `tag`）和产品 `features`，`[components]` 写有独立版本线的组件默认线；`[default_components]` 只放默认安装集合（条目 `{}`，必须是文件最后一个表），组件被选中时的默认 `mode` / `features` / `deps` / `component_deps` 写 `[component_options.<组件>."<作用域>"]`（外部组件用版本线，bundled 组件用当前产品系列；`component_deps` 是组件名到转发 feature 列表的表）。依赖默认 Options 写 `[dep_options.<槽>."<包@包线>"]`。默认组件可以写 bundled 组件，也可以写兼容当前系列的外部组件，外部组件按 profile 的 source 默认 mode 安装。每个安装目标独立安装实例。
- Platform Bundle 的选择优先级是 CLI `--platform-bundle` > state 记录的 `platform_bundle` > 唯一 `default = true`；它只决定共享默认值，不改变 `[target...]` 对实际执行环境的平台判断。重复的 `name`、多个 `default = true`、没有默认项或找不到指定名字都直接报错。安装 / 首次写入方案时记录到 `state.platform_bundle`，后续 `add` / `remove` / `update` / `scheme` / `show` 沿用；已安装实例切换 Platform Bundle 需要用 `install --reinstall --platform-bundle <名字>` 或 `install --reset --platform-bundle <名字>`，普通命令会拒绝并提示。
- `[default_components]` 只在首次初始化方案（`active=false`）时、由最终执行环境的 `run_body` seed；已有方案不会自动补新默认项。OCI 的 `buildimages use` / 命令转发只准备构建环境，不会提前 seed 或把 state 标记为 active。要把新默认组件加到已有树，用 `add <安装目标>@<系列> <组件>=mode:<方式>`。
- `[component_options]` 只提供选中组件时的默认 Options，不会默认安装组件。
- `--disable-default-component openssl` 从本次方案扣除；`install` / `update` 成功后的最终方案落盘，`plan` 只预览。
- `--disable-default-component all` 清空当前基线：没有 state 时清空 bundle 的 `[default_components]`，已有 state 时清空 `state.components`；之后 `--component` 按需加回，可以重新加入与默认组件同名的组件。`all` 只能单独指定。
- 8.5 起 PHP 的 opcache 强制静态编入：`remove opcache` 或 `--disable-default-component opcache` 只改方案 / state，`php -m` 仍然有 `Zend OPcache`；7.4~8.4 的 opcache 是 shared，可以真正移除。
- 名字可以逗号分隔，逗号后的空格可写可不写：`openssl,curl`、`openssl, curl` 等价；连续逗号（`openssl,,curl`）、重复名字、不在默认集里的名字都直接报错。
- 具名禁用和 `--component` 同名同时出现 → 报错；`all` 模式下允许 `--component` 重新加入默认组件。
- `scheme` 导出的组件之间用 `;` 分隔，旧的逗号列表仍可读；依赖的显式 `source` / `provider` / `variant` / `feature` 用属性形式导出，只有版本线时保留 `--dep 槽=线` 简写。
- `install` / `update` 默认把最终方案写进状态（包含 `--component` 的组件）；`--downloads` 不写。
- `plan` / `graph` 只做本次预览，不写状态。
- `add` 持久化添加并立即编译；`remove` 持久化移除并删产物。
- 全新项目上 `add` / `remove` 会先把当前系列的默认集 seed 进 state；该版本还没装过时 `add` 只记方案，不代跑 `install`。

```bash
phprt install php@8.5 --disable-default-component openssl
phprt install php@8.5 --disable-default-component "openssl, curl, libxml"
# 默认组件全不要，只按需加几个（结果相当于最小安装）
phprt install php@8.5 --disable-default-component all --component "curl,mysqli,pdo_mysql"
phprt plan php@8.5 --disable-default-component all --component "curl,mysqli"
phprt add php@8.5 xdebug
phprt remove php@8.5 xdebug
```

recipe 的组件依赖由 `needs` / `feature.needs` 里的 `component("名字")` 声明，选中父组件时依赖组件自动进入方案并排在父组件前（如 `xsl` 会带入 `dom` 和 `libxml`，`pdo_pgsql` 会带入 `pdo`）；只有选中相关 feature 时才带入 feature 的组件依赖。依赖组件只进入本次方案的构建闭包，不写回 `state.components`；state 仍保存显式选中的组件。显式 `component:组件[...]` 只用于组件间 feature 转发和 `component_configure` 的固定参数，不创建依赖边；目标组件未进入方案时显式转发报错，bundle 默认转发告警并丢弃。

<a id="version-lines"></a>
### 3.6 版本线

`--component` / `add` 的 `version:` 选的是**版本线**，不是补丁号：

```bash
phprt install php@8.5 --component swoole=version:6.2
phprt install php@8.5 --component swoole=mode:shared,version:6.0,dep:libcurl[ssl]
```

- `6.2` 会从对应 `packages/**/source.toml` 查到当前最新补丁，如 `6.2.7`。
- 不能写 `6.2.7`；补丁由 `source.toml` 决定。
- 不写 `version:` 时使用 bundle 默认线，如 php 8.5 的 swoole `6.2`。
- `version:` 只作用于有独立版本线的组件；`openssl=version:4.0` 和 `curl=version:...` 都会报错：内置组件没有自己的版本线。
- 显式指定的线如果在 `LINES[线].platform` 里不支持当前平台，直接报错并显示声明来源；自动选线会先跳过这些线，不会静默换线。

依赖库的线用 `--dep`，它不会把组件加入方案：

```bash
phprt install php@8.5 --component swoole --dep openssl=4.0
phprt install nginx@1.29 --dep openssl=3.5
```

`--dep` 左边是依赖槽：同名依赖库，或 provider 声明能填的槽；给内置组件指库线时两个
参数分开写：

```bash
phprt install php@8.5 --component openssl --dep openssl=4.0
```

依赖线还可以写成 `包@线`，用 provider 包填依赖槽：

```bash
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3.3   # 精确补丁
phprt install php@8.5 --dep zlib=1.3                    # 省略包名 = 默认提供者（上游 zlib）

phprt install php@8.5 --dep jpeg=libjpeg-turbo@3.1      # 槽 jpeg，包 libjpeg-turbo
phprt install php@8.5 --dep jpeg=3.1                    # 唯一候选可省略包名
```

- 等号左边是依赖槽；右边是包名 + 源码段的线。省略包名时用同名包，没有同名包时要求只有一个候选。
- provider 是替代品，不是附加库：`zlib=zlib-ng-compat@2.3` 用 zlib-ng 的 compat 构建替换依赖槽 `zlib`，产出的仍是 `zlib.h` / `libz.so`，依赖方不用改。
- `jpeg` 没有同名包和同名源码段，只由 `libjpeg-turbo` 填充；包和源码段都叫 `libjpeg-turbo`，槽仍是 `jpeg`。
- PHP 7.4 ~ 8.6、nginx 1.29 ~ 1.31 的 `zlib = "zlib-ng-compat@2.3"` 和 PHP 7.4 ~ 8.6 的 `jpeg = "libjpeg-turbo@3.1"` 都在默认 Platform Bundle `bundles/platform/fedora43.toml`，产品系列 Bundle 不再重复；选择 `--platform-bundle debian13` 时同槽默认线来自 `debian13.toml`（如 `zlib = "1.3"`）。
- 选中结果写进 `state.deps`（`package` / `line` / `version`）；命令行显式传入时还会写进 `state.bindings`。`scheme --lock` 导出成 `--dep zlib=zlib-ng-compat@<补丁>`。
- Bundle 可以用 `{ version = "...", pin = "..." }` 固定当前 Bundle 的依赖或外部组件补丁版本，例如 `[deps.luajit] version = "2.1"; pin = "2.1-20261107"`（或 inline table `luajit = { version = "2.1", pin = "2.1-20261107" }`；顶层组件同理）。`pin` 只是 Bundle 内对选用补丁的锁定，不是禁用 catalog 更新：它本身不写入 `source.toml`，`catalog update` 仍照常更新该线上游补丁；install / update / add / remove 使用 pin 的补丁并跳过该依赖的自动补丁检查，不会在使用时自动升到线内新补丁。`pin` 必须属于 `version` 线且在该线 catalog 里存在，否则直接报错，不回落其他版本；只影响当前 Bundle，不影响其他 Bundle。解析具体补丁时 CLI 显式补丁 / `--lock` > Bundle pin > 线内最大补丁（pin 只在声明线和选中线一致时生效）。仓库中 `bundles/product/nginx/nginx@1.30.toml` 留有注释掉的 luajit pin 示例。
- `--dep zlib=zlib-ng@2.3` 报错：`zlib-ng` 是源码段名，不是包（包名是 `zlib-ng-compat`）。
- `--dep zlib-ng-compat=2.3` 报错：provider 包不能直接当依赖槽选择。
- `--dep zlib=openssl@3.5` 报错：openssl 没有声明能填 zlib。
- `--dep libjpeg-turbo=3.1` 报错：provider 包不能直接当依赖槽选择，要写 `--dep jpeg=libjpeg-turbo@3.1`。
- provider 声明见 [../design/CONTRACT.md](../design/CONTRACT.md) §4.1，模型见 [../design/PROVIDER.md](../design/PROVIDER.md)。

<a id="list-command"></a>
### 3.7 list / show / available

```bash
phprt list                       # 当前项目的安装实例
phprt show php@8.5               # 该安装目标的组件
phprt show php@8.5 --installed
phprt show php@8.5 --pending
phprt available                  # 仓库声明的全部安装目标
phprt available --product php --series 8.6
```

- `list` 只列安装实例，不接受位置参数和过滤选项。
- `show` 查看单个安装实例的方案和组件状态；`--installed` 和 `--pending` 互斥。
- `available` 列出仓库声明的可选安装目标；不带过滤参数时末尾另列 Platform Bundle（`名字 (default)` 表示默认项）；`--product` 过滤逻辑 Product，`--series` 过滤产品 Series（不是补丁版本）。`--platform-bundle` 不影响 available 的列表内容。
- `list` 的 `platform` 列显示该实例记录的 Platform Bundle（旧 state 或未写入时显示 `-`）；`show` 额外输出一行 `platform-bundle <名字>`。

`show` 的输出格式和组件状态见本手册 §输出。

`available` 的数据来自 `ProductBundleIndex`，按逻辑 Product 分组、组内按 Series
从大到小列出全部 Product Bundle；同一 Series 下默认目标在前，非 default Tag 的变体在后：

```text
php
php@8.6
php-full-ext@8.6
php-zts-embed@8.6
php@8.5
php@8.4

platform
fedora43 (default)
debian13
```

列表展示的是仓库声明的可选方案，不保证每个方案在当前平台都已通过 Recipe / 平台校验。

产品声明了 feature 时，组件表之前先打印默认值和当前值：

```text
series 1.31（nginx 1.31.10）

feature          default  current
xcrypt           on       on
```

<a id="audit-command"></a>
### 3.8 audit

`audit` 读已解压的上游源码，列出每个组件的上游 configure 选项，以及 recipe 的处置：

```bash
phprt audit php@8.5
phprt audit php@8.5 --json
phprt audit nginx@1.29
```

- 选项三态：`configure`（固定）、`feature 名字`（暴露）、`ignored: 理由`（不暴露）。
- 组件有「未处理」或 `ignored` 写了上游不存在的选项 → 退出码 1。
- 源码没解压 → 该组件算未审计，同样退出码 1，提示先安装一次。
- 选项来源由产品 profile 的 `audit` 决定；`none` 的产品（如 nginx）不要求盘点组件选项。
- 依赖库只给数量统计：库的选项大多由 recipe 固定，不要求全部做成 feature。
- 详见 [../design/FEATURES.md](../design/FEATURES.md)。输出示例见本手册 §输出。

<a id="flow"></a>
## 4. 使用流程

目标是把 `install` / `add` / `remove` 的职责分开，让“装好之后加扩展”变成一条命令，并且所有破坏性操作都先检查现场、可跳过、可回退。

<a id="command-semantics"></a>
### 4.1 命令语义

- `install` 确保该系列当前目标版本存在（首次 / 继续中断的安装），或明确要求某个补丁（升级 / 降级）；用组件列表时替换当前方案。
- `update` 保持方案和 version line，在线内跟随 catalog 最新补丁。
- `add` 加组件并立即增量构建；`remove` 删组件并删产物，必要时重编产品。
- `scheme` 导出一条可复制的重建命令。
- `plan` / `graph` / `show` / `list` / `audit` 只读，不写状态。

每个命令是否写状态、是否改方案的对照见本手册 §子命令与组件的表。

<a id="install-flow"></a>
### 4.2 install

这次会下载或编译时，先询问是否检查上游主线补丁；`y` 只更新本次闭包用到的组件主线，写回 `packages/**/source.toml` 后重新算方案。下面的判定矩阵和「catalog 里的目标补丁」都指检查后的结果；`n`、`--offline`、`--lock` 或非交互环境用本地数据。完整规则见本手册 §catalog 更新。

state 里有 `build`（OCI 实例）时，整条命令转发进实例执行：判定矩阵、签名和 state 规则不变，只多一条“已安装时切换镜像要 `--reinstall`”。流程和签名见 [OCI.md](OCI.md)。

<a id="install-matrix"></a>
#### 4.2.1 判定矩阵

| 现状 | 命令 | 行为 |
| --- | --- | --- |
| 没装过 | `install php@8.5` | 按 catalog 里的目标补丁安装 |
| 已装 8.5.12、完整，catalog 已升到 8.5.13 | `install php@8.5` | 仍按 8.5.12 解析；已装且方案一致时幂等成功（见 4.2.2） |
| 已装 8.5.12、完整，依赖补丁已前进 | `install php@8.5` | **拒绝**：提示“本次解析出的版本与已装不同，没有改动任何文件” |
| 已装 8.5.12、完整 | `update php@8.5` | 解析到 8.5.13 并构建，成功后 state 记录 8.5.13 |
| 已装 8.5.12、完整 | `install php@8.5.12` | 方案一致时幂等成功；不一致时**拒绝**并给出 `--reinstall` 和删掉重装两条命令 |
| 已装 8.5.12、完整，recipe 的构建参数改了 | `install php@8.5` | **不拒绝**：提示构建参数有变化，保留安装树按签名增量重编 |
| 已装 8.5.12、完整 | `install php@8.5.12 --sapi 'cli' --reinstall` | 下载、解压成功后旧树改名 `<安装目标>-<补丁>-backup-<日期>`，再全新安装 |
| 已装 8.5.12、完整，本次 `--sapi` 不同 | `install php@8.5 --sapi='cli,fpm'` | **拒绝**：已装方案与本次不同，提示 `--reinstall` 或删掉重装 |
| 已装 8.5.12、完整，只调整段条目配置或顺序 | `install php@8.5 --sapi='fpm=group:www-data,user:www-data,cli'` | 顺序不同不影响身份；配置值不同则拒绝并提示 `--reinstall` |
| 已装 8.5.12（无完成标记） | 任意 | 视为中断，继续安装 |
| 已装 8.5.12、完整 | `install php@8.5.13` | 升级：构建新树 → 成功后才写 state |
| 已装 8.5.13 | `install php@8.5.12` | 降级：重新走流水线，签名一致的节点跳过编译 |
| state 说装过、目标补丁的树不存在 | 任意 | 直接装（树被删过，没有要保护的东西） |
| `--downloads` | 任意 | 不判定，只取源码 |

判定发生在打印计划、下载之前，被拒绝时不联网也不写文件。catalog 里的补丁号只代表“本次解析到的目标”，不代表上游最新。

依赖复用判定也发生在打印计划之后、下载之前：按最终构建顺序算出每个依赖的 `build_id`
和 opt 条目是否完整，结果同时交给下载、解压、编译。命中复用的依赖不下载、不解压、
不编译，三段都显示复用状态。`--downloads` 不参与判定，仍然全量下载，见本手册 §8.1。

<a id="repeat-install"></a>
#### 4.2.2 重复安装

版本、方案、解析结果都一样时 `install` 是幂等的：不备份、不重编，打印现状后以 0 退出。`add` 之后顺手再跑一次 `install`、脚本里重复执行都不会报错。

```text
$ phprt install php@8.4.14
php 8.4.14 已安装（.phprt/php-8.4.14），方案与本次一致，没有改动
  要按现在这套重装（旧树改名备份后全新安装）：
    phprt install php@8.4.14 --sapi 'cli' --reinstall
```

方案相同、只有解析出的版本不同（catalog 的依赖补丁已经前进）时拒绝：

```text
$ phprt install php@8.4            # 已装 8.4.12，catalog 的依赖补丁已前进
error: php 8.4.12 已安装（.phprt/php-8.4.12），本次解析出的版本与已装不同，没有改动任何文件
  用本次方案覆盖（旧树改名为 .phprt/php-8.4.12-backup-<日期> 保留）：
    phprt install php@8.4.12 --reinstall
  旧树不要了（删掉后按本次方案全新安装）：
    rm -rf .phprt/php-8.4.12 && phprt install php@8.4.12
```

已装方案和本次不同（`--component`、`--sapi`、feature 等）时拒绝，退出 1：先给两份方案，再给两条可直接复制的命令。

```text
$ phprt install php@8.4 'swoole=mode:shared,xdebug=mode:shared'
error: php 8.4.14 已安装（.phprt/php-8.4.14），已装方案与本次不同，没有改动任何文件
  已装方案: phprt install php@8.4 'swoole=mode:shared' --sapi 'cli'
  本次方案: phprt install php@8.4 'swoole=mode:shared,xdebug=mode:shared' --sapi 'cli'
  用本次方案覆盖（旧树改名为 .phprt/php-8.4.14-backup-<日期> 保留）：
    phprt install php@8.4.14 --sapi 'cli' --reinstall
  旧树不要了（删掉后按本次方案全新安装）：
    rm -rf .phprt/php-8.4.14 && phprt install php@8.4.14 --sapi 'cli'
```

两条方案命令写的是完整展开后的组件列表；示例为了可读做了省略。

版本和方案都没变、只是 recipe 的构建参数改了（例如 `configure` 参数）时，不拒绝也不备份：

```text
$ phprt install php@8.5
已装版本不变，构建参数有变化：按签名增量重编，不备份原安装树
```

`install --component` / `--dep` / `--disable-default-component` 与普通 `install` 走同一套判定，方案不同同样会先停下并打印两份方案。

`--reinstall` / `--reset` 的改名发生在下载和解压成功之后，中途失败不会让原来的安装不可用；备份目录不自动清理。

完成标记是 `.phprt/<安装目标>-<补丁>/.phprt-installed`，最后一步原子写入，所以“目录在、标记不在”说明上次没装完；标记内容和写入时机见本手册 §编译与安装，与 state 的关系见本手册 §状态文件。

<a id="product-domain"></a>
#### 4.2.3 产品域

`--sapi` / `--thread-safety` / `--modules` 的效果：

```text
CLI --段名 > state.sections.段名 > bundle 的 [段名] default
CLI --thread-safety > state.thread_safety > bundle 的 [thread_safety] default
```

`--configure` 是 PHP 专用的追加入口：

```text
CLI --configure > state.configure > 空
CLI --php-path > state.inputs.php_path（必填缺失报错）
```

- 参数按顺序追加在段参数之后，原样传给 configure，不展开、不经过 shell；
- 本次给了就整体替换 state；只传 `--configure=` 清空；
- 属于构建输入，变化后按 `inputs` 差异增量重编，不改变方案指纹。

`--sapi` / `--modules` 的条目规则：

- 选中的条目应用它的 `flags`，允许它的 `config`；
- 未选中的条目应用 `disable_flags`，不接受 `config`；
- 没有 `disable_flags` 的条目不自动生成禁用参数；
- 条目的 `artifacts` / `verify` / `entry` / `post_install` 只在选中时生效；
- `requires` 不满足时报错，不自动补。

`install` 判定重复安装时比较方案指纹；段选择或线程模型变化会被视为“已装方案与本次不同”，需要 `--reinstall` 或删掉旧树重装；附加 configure 参数变化按 `inputs` 差异增量重编。条目名和配置名按字典序规范化，列表值保留元素顺序，所以下面两条构建身份相同：

```bash
phprt install php@8.5 --sapi='cli,fpm=user:www-data,group:www-data'
phprt install php@8.5 --sapi='fpm=group:www-data,user:www-data,cli'
```

`add` / `remove` 沿用 state 里的段选择；要改选择用 `install --sapi`。

<a id="tool-resolution"></a>
#### 4.2.4 工具解析

下载之前按最终顺序解析构建期工具：

```text
对每个节点：合并产品 profile.tools 与节点 tools（同名求交）
  --lock 且 state.tools 有满足区间的 built 版本 → 用锁定版本
  宿主满足区间                                  → host
  .phprt/build/tools 里已有满足区间的版本        → store（复用）
  catalog 里满足区间的最高版本                   → store（需要构建）
  都没有                                       → 记入缺失清单，最后汇总
```

- 缺失清单在解析阶段收齐再报，不只在第一个失败处停下；宿主缺命令、catalog 也没有可用 recipe 时，附上按发行版拼好的安装命令，见本手册 §宿主缺命令。
- 需要构建的工具节点排在最前面；宿主工具不产生节点。
- 工具源码和产品源码一起进入下载 / 解压清单，`--downloads` 也包含它们。
- 工具构建失败不写 state，也不写完成标记。
- gcc / g++ 不是工具：按产品的 `toolchain` 探测、选档、合并 CFLAGS，见 [../design/TOOLS.md](../design/TOOLS.md) §4。产品没有声明时跳过编译器版本检查；命令不存在时和工具缺失一起汇总。
- `plan` 不因工具缺失失败，在 `tools` 段显示“无法解析”，并在 `host commands` 段给出安装命令（工具 recipe 写了 `reason` 时带一句人话说明）；`install` / `add` / `remove` 汇总后一次报错。

<a id="add-flow"></a>
### 4.3 add

<a id="add-modes"></a>
#### 4.3.1 编译方式

- 组件的 `modes` 是契约，只能选其中列出的方式；违反时报支持列表。
- 未写 `mode` 时：
  - **bundled（内置）→ 报错，要求显式确认**，不静默取静态；
  - external（pecl 等）→ 取产品 profile 的 `defaults["external"]`（shared）。
- bundle 的 `[component_options]` 默认 mode 与 profile `defaults` 只约束默认求解，不替 `add` 做决定。

```text
$ phprt add php@8.5 gd
error: gd 是内置组件，add 时必须显式选择编译方式：
  phprt add php@8.5 'gd=mode:static'   # 编进产品，需要重编
  phprt add php@8.5 'gd=mode:shared'   # 编成动态扩展，不重编产品

$ phprt add php@8.5 'xdebug=mode:static'
error: component:xdebug 契约不支持 mode:static（支持：shared）
```

- 已在方案里且方式相同 → “已在方案里”，退出 0；
- 已在方案里但方式不同 → 拒绝，提示先 `remove` 再 `add`。

<a id="add-check"></a>
#### 4.3.2 磁盘一致性检查

| 现场 | 行为 |
| --- | --- |
| 不在方案，目标 ini 不存在 | 正常添加并编译 |
| 不在方案，目标 ini 已存在 | **拒绝**：可能是用户文件，不覆盖，`--force` 才覆盖 |
| 在方案，产物 + ini + `php -m` 一致 | 提示已安装，退出 0 |
| 在方案，缺 `.so` / ini / 模块未加载 | **拒绝**，列出差异，`--force` 重新编译登记 |

```text
$ phprt add php@8.5 swoole
swoole 已在方案里（shared），磁盘不一致：
  缺少 etc/conf.d/27-swoole.ini
  缺少 …/swoole.so
用 --force 重新编译并登记，或 phprt remove php@8.5 swoole
```

<a id="remove-flow"></a>
### 4.4 remove

<a id="remove-check"></a>
#### 4.4.1 检查与交互

| 现场 | 默认行为 |
| --- | --- |
| ini 在且未被修改，`.so` 在 | 备份 ini 后删除，打印删了哪些文件 |
| ini 被修改过（与安装时记录的哈希不同） | **拒绝**；TTY 下给差异摘要并问 `y/N` |
| ini 缺失 / `.so` 缺失 | **拒绝**，列出缺失项；`--force` 只更新方案 |
| 组件是 static（fold） | 提示重编 PHP 与预计时间，TTY 确认后执行 |

- 非 TTY 环境无法确认 → 一律拒绝并提示 `--force`；
- `--force` 跳过检查与确认，但仍执行 ini 自动备份（见 4.5）。

<a id="remove-static"></a>
#### 4.4.2 静态删除

静态扩展编进 PHP，删除需要原地重编，会覆盖 `.phprt/php-8.5.12/`：

```text
$ phprt remove php@8.5 gd
gd（static）需要和 php 一起重新 configure/make（约 3 分钟），并覆盖 .phprt/php-8.5.12/ 里的文件
建议先自行备份：
  cp -a .phprt/php-8.5.12 .phprt/php-8.5.12.bak-$(date +%F-%H%M)
继续？ [y/N]
```

- 只提示，不代做备份，不提供 `--backup`；
- 同一提示适用于所有会重编已装版本的操作：`add 'xxx=mode:static'`、`install <补丁> --reinstall`；
- 动态删除（只删 ini 和 `.so`）不提示备份。

<a id="remove-output-example"></a>
#### 4.4.3 删除结果

```text
$ phprt remove php@8.5 swoole
已备份 ini: .phprt/backup/20261117-163035_swoole.ini
已移除 swoole（shared），删掉 2 个文件：
  lib/php/extensions/no-debug-non-zts-20250925/swoole.so
  etc/conf.d/27-swoole.ini
已移除组件 swoole
已写入 /path/to/project/.phprt/php-8.5/state.json
```

`remove` 删除的是这个版本里的 ini 和产物，不改 `state.json` 以外的文件。

<a id="ini-backup"></a>
### 4.5 ini 自动备份

`add` / `remove` 改动 ini 之前默认先备份：

| 项 | 规则 |
| --- | --- |
| 目录 | 产品 profile 声明，相对工具内部目录；PHP 声明为 `backup`，即默认 `.phprt/backup/` |
| 文件名 | `<日期时间>_<组件名>.ini`，如 `20261117-163035_swoole.ini`；重名加 `-2` |
| 范围 | 只备份 ini；不备份 `.so`、不备份已装版本 |
| 时机 | `remove` 删 ini 前；`add` 会重写 ini 前 |
| 不备份 | ini 不存在；内容与将要写入的一致 |
| 失败 | 终止本次操作，提示可以加 `--no-backup-php-ext-ini` 跳过 |
| 参数 | `--no-backup-php-ext-ini` 跳过本次备份；`--force` 不隐含跳过 |

```text
$ phprt add php@8.5 xdebug --force        # 手改过 30-xdebug.ini
已备份 ini: .phprt/backup/20261117-163053_xdebug.ini
```

- 备份规则来自产品 profile 的 `backup(relative_dir, name)`；没声明的产品（如 nginx）不备份。
- 备份目录不写 state，也不是安装版本，`list` 不会把它当成安装产品；不自动清理。
- 只备份 ini，不备份 `.so`，也不备份安装版本本身。

<a id="scheme-flow"></a>
### 4.6 scheme

```text
$ phprt scheme php@8.5
phprt install php@8.5 'curl=mode:static,dep:libcurl[ssl],gd=mode:static,feature:[jpeg],swoole=mode:shared,xdebug=mode:shared' --sapi 'cli'
```

导出内容：

- 完整组件列表（含当时生效的默认组件）；
- 安装目标保留原来的 Tag：`scheme php-zts-embed@8.6` 导出 `phprt install php-zts-embed@8.6 ...`；`scheme --lock` 导出精确补丁 `php-zts-embed@<补丁>`（例如 `php-zts-embed@8.6.1`），不会退回逻辑 Product 的 default 目标；
- 每个组件的 `mode`、自己的 `feature`、依赖转授、用户钉的版本线；
- 有效段选择，写成 `--sapi '...'` / `--modules '...'`，线程模型写成 `--thread-safety nts|zts`；产品没有这个段时不写；
- 附加 configure 参数，写成 `--configure=ARG`；含空格或引号时给值加 shell 引号，如 `--configure='--with-foo=a b'`；
- 产品输入，写成 `--php-path=PATH`；值来自 state，含空格时给值加 shell 引号；
- 用户用 `--dep` 钉的依赖线，写成命令行上的 `--dep NAME=LINE`；
- **不含**补丁号、解析出的依赖线交集、feature 并集、recipe 的 configure 参数（只导出选择和用户附加的参数，不展开 recipe flags）；要连补丁一起复制用 `scheme --lock`，见本手册 §锁定与旧补丁。
- Platform Bundle 选择写成命令末尾的 `--platform-bundle <名字>`，保证默认条目以后变化时也能复现同一组默认值。
- Strip 策略写成显式的 `--strip` / `--no-strip` 和 `--strip-build-environment` / `--no-strip-build-environment`，保证复制执行沿用 state 中的策略。
- 构建环境是 OCI 实例时，命令末尾加 `--image <digest>`，并打印准备镜像的注释；实例名不导出。见 [OCI.md](OCI.md)。

导入就是 `install` 的第二个位置参数，并带同样的 `--sapi`：

```bash
phprt install php@8.5 'curl=mode:static,swoole=mode:shared,xdebug=mode:shared' --sapi 'cli'
```

- 列表是**完整方案**：直接替换，不与 bundle 默认集合并。
- 列表里的组件在 recipe 里找不到 → 报错并指出名字（`未知组件 component:xxx`）。
- `scheme` 只导出已保存的方案：该系列没有构建过时直接报错（`当前没有构建过 php 8.2`），不会凭空展示默认集。
- 同一份列表在别的机器上得到相同方案；补丁跟随 catalog。只在当前机器继续用已有选择时，导出命令里的段参数可以省略。
- 方案列表不能和 `--component` / `--disable-default-component` 一起用。
- 方案列表可以带 `--sapi` / `--configure`，和导出的命令一致。
- 空列表 `''` 表示一个组件都不选。
- 粘贴执行后如果和已装树一致，会按 4.2.2 的重复安装规则拒绝并说明配置一致。
- `scheme` 只打印一条命令，不提供差异或展开开关。

<a id="force-boundary"></a>
### 4.7 `--reinstall` / `--reset` 的边界

- `install --reinstall`：保持已安装的方案、版本线和 Bundle 身份，在“目标补丁已经装过”时等下载和解压成功后把现有树改名 `<安装目标>-<补丁>-backup-<日期>`（重名加 `-2`），再全新安装；补丁不同时不改名；
- `install --reset`：忽略已安装的组件、版本线和段配置，按当前 bundle 默认值和命令行参数重新求解，再按同样规则备份安装；reset 不改变安装目标和 Product Bundle 身份；Platform Bundle 不传 `--platform-bundle` 时保留 state 记录的选择，传了则切换；
- 已安装实例切换 Platform Bundle 必须用 `install --reinstall --platform-bundle <名字>` 或 `install --reset --platform-bundle <名字>`；`plan` / `graph` 可只用 `--platform-bundle` 预览，不写 state；
- 已安装实例的 `add` / `remove` / `update` / `reinstall` / `reset` / `scheme` / `audit` /
  `buildimages use` 都从 state / marker 恢复原目标与 Bundle 身份；原 Bundle 被删除、或
  同一 tag 指向了不同 `package_name` 时明确报错，不会静默切换 Bundle；
- `plan` / `add` / `remove` 等目标命令都按 `安装目标@系列` 解析；`update` 只更新当前
  实例原 Bundle 身份下的版本，不切换 Bundle；
- 段选择或条目配置与已装方案不同时，同样要 `--reinstall` 或 `--reset` 才能重建；
- 两者都不忽略下载失败、编译错误、校验失败；
- 不替代 ini 备份（备份仍需 `--no-backup-php-ext-ini` 才跳过）；
- `add` / `remove` / `buildimages` 的 `--force` 只跳过一致性和覆盖确认，不改安装方案；非 TTY 下这些命令需要确认的操作仍靠 `--force` 放行。

```bash
# 保持已安装的方案和版本线，重装一遍
phprt install nginx@1.31 --reinstall

# 忽略已安装的组件和版本线，按当前 bundle 默认 + 命令行参数重新求解
phprt install nginx@1.31 --reset
```

`--reset` 会丢掉通过 `add` 加进来的组件、之前的 `--sapi` / `--modules` / `--configure`
选择，以及安装时记录的依赖版本线和 Strip 策略，并按当前 Bundle + CLI 重新解析 Strip；
产品补丁、`--php-path` 输入和构建环境保留。旧安装树仍按上面的规则改名备份。
`--reinstall` 保留 state 中的 Strip 策略；切换 Platform Bundle 时也不会自动采用新
Platform 的 Strip 默认值，需要 `--reset` 或显式 Strip 开关。

<a id="flow-maintainer"></a>
### 4.8 维护者备注

设计目标：把 `install` / `add` / `remove` 的职责分开，所有破坏性操作都先检查现场、可跳过、可回退。

手工验收：

```bash
phprt install php@8.5.12 --sapi 'cli'  # 第二次：拒绝
phprt install php@8.5.12 --sapi 'cli' --reinstall   # 按现在这套重装
phprt install php@8.5.12 --sapi 'cli' --reset       # 忽略旧方案，按默认配置重装
phprt install php@8.5 --sapi 'cli,fpm' # 段选择变了：拒绝并提示 --reinstall
phprt install php@8.5                     # catalog 更新后：拒绝并提示 update

phprt add php@8.5 gd                      # 拒绝：内置扩展必须写 mode
phprt add php@8.5 'gd=mode:shared'        # 只编 gd，PHP 不动
phprt add php@8.5 'gd=mode:static'        # 提示备份已装版本，确认后重编
phprt add php@8.5 swoole                  # pecl：默认 shared；沿用 state 的段选择
phprt remove php@8.5 swoole               # 备份 ini → 删 ini + .so
phprt remove php@8.5 swoole --no-backup-php-ext-ini
phprt remove php@8.5 gd                   # 静态：确认 + 重编

phprt scheme php@8.5                      # 输出可直接执行的 install 命令（含 --sapi）
phprt install php@8.5 '…' --sapi 'cli' # 按导出命令重建
```

<a id="lib-standalone"></a>
### 4.9 单独安装依赖库（`--type=runtime-lib`）

不带产品，只把一个依赖库和它的依赖闭包编进 opt。用来单独测试或预先准备某个库，
不用为了它去编一个产品。`--type` 默认是 `product`，不写时命令行为不变。

```bash
phprt plan --type=runtime-lib lmdb@1.0              # 只打印计划：根库 feature、opt 前缀、build_id、是否复用
phprt install --type=runtime-lib lmdb@0.9
phprt install --type=runtime-lib zstd               # Platform Bundle [deps] 配了 zstd 主线
phprt install --type=runtime-lib openssl@3.5 --feature apps,zlib
phprt install --type=runtime-lib libvips@8.19 --dep glib=2.86  # 闭包里的其他库照常用 --dep 约束
phprt install --type=runtime-lib libtirpc@1.3       # 写包名，不写依赖槽
```

- **值**：`<包>[@线]`，写的是哪个包就装哪个包，不按 Platform Bundle 换成别的 provider：
  `zlib@1.3` 装 zlib 包，要 zlib-ng 写 `zlib-ng-compat@2.3`。写成依赖槽名（如 `tirpc`）、
  产品、组件或不存在的包时报错，并列出能执行的写法。
- **版本**：写了 `@线` 就用它；没写时用选中的 Platform Bundle `[deps]` 里这个包的线。
  没有时报错，不默认取最新线；Platform 的这一槽指向别的包时，两种写法都列出：

  ```text
  error: .../bundles/platform/fedora43.toml 的 [deps] 里 zlib 由 zlib-ng-compat@2.3 提供，没有 zlib 包的主线
    装 zlib 包:            phprt install --type=runtime-lib zlib@<线>（可用：1.3）
    装 Platform 默认实现:  phprt install --type=runtime-lib zlib-ng-compat@2.3
  ```

- **根库的配置**：版本写 `<包>@<线>`，feature 写 `--feature`（作用于根库自己的 feature，
  默认值取 Platform Bundle `[dep_options]`），形态写 `--lib-variant`。`plan` / `install` 第二行
  打印求值后的根库 feature（如 `  feature [jpeg]`），复用已有 opt 条目时用它确认参数生效。`--dep` 只写根库的
  依赖，写根库自己时报错：

  ```text
  error: --dep openssl 写的是本次安装的库本身；根库的配置不写在 --dep 里：
    版本:     phprt install --type=runtime-lib openssl@<线>
    feature:  --feature <名字>[,-名字]
    形态:     --lib-variant shared|static
  --dep 只写 openssl 的依赖
  ```

- **闭包里的其他库**：`--dep` > Platform Bundle `[deps]` > 唯一可用线（打印
  `注意: <槽> 自动使用唯一可用线 <线>`）；有多条线又没配置时报错要求 `--dep`。
  `--dep` 写闭包里没有的库报错。
- **形态**：根库和闭包分开写，默认都是 shared：

  | 参数 | 管什么 |
  |---|---|
  | `--lib-variant shared\|static` | 根库自己的库产物（`.so` / `.a`）；recipe 没声明这种变体时报错 |
  | `--deps-variant shared\|static` | 闭包里的依赖；单个依赖例外用 `--dep <槽>=variant:` |

  ```bash
  phprt install --type=runtime-lib openssl@3.5 --feature zlib                                            # libssl.so，libz.so
  phprt install --type=runtime-lib openssl@3.5 --feature zlib --lib-variant static                       # libssl.a，libz.so
  phprt install --type=runtime-lib openssl@3.5 --feature zlib --deps-variant static                      # libssl.so，zlib 链进去
  phprt install --type=runtime-lib openssl@3.5 --feature zlib --lib-variant static --deps-variant static # libssl.a，libz.a
  ```

  两个参数都不管 `bin`：`bin` 怎么链接自己的库由上游决定。例如 openssl 的 static 变体加
  `no-shared`，上游只产 `.a`，`--feature apps` 的 `bin/openssl` 只能静态链接自己的库。
  `--static` 在这里不明确（根库还是依赖），写了报错并提示这两个参数；产品写这两个参数也报错，
  产品的静态构建用 `--static`。
- **Strip / LTO**：`--strip` / `--lto` 作用于根库，`--strip-build-environment` /
  `--lto-build-environment` 作用于闭包里其余依赖；都按 Platform Bundle 默认加本次 CLI，
  不记录。`--toolchain`、`--linker`、`--image` / `--instance` 照常可用（构建镜像只用本次
  参数，不沿用）。
- **主线补丁检查**：和产品 install 一样，会编译时先询问是否检查上游补丁（§12.1），
  只查本次闭包；`--no-refresh` / `--offline` / 非交互环境跳过，`--refresh` 强制检查。
- **只装进 opt**：不建安装树、不写 state / 完成标记、不生成入口脚本；构建记录就是 opt
  条目里的 `build.json`。是否复用由 build_id 决定，要重编就删掉对应的 opt 目录。
- **参数按目标声明判断**：dep 没有 domain 段、产品输入和组件，`--sapi`、`--thread-safety`、
  `--modules`、`--configure`、`--php-path`、`--component`、`--disable-default-component`
  报错，写法和产品没声明时一样（如 `dep:lmdb 没有声明 sapi 段，不能使用 --sapi`）。
  依赖 state 或安装树的 `--reinstall`、`--reset`、`--lock`、`--no-backup-php-ext-ini`、
  `--runtime-lib` 报错。`show` / `remove` / `scheme` / `add` / `update` 写
  `--type=runtime-lib` 报「单独装的库没有 state」。

安装后检查：只查这次真正编译的条目，复用的不查。shared 条目对 `lib`、`lib64`、`bin` 下
每个动态 ELF：

1. `DT_RPATH` 含自己的 `<prefix>/lib`（有 `lib64` 时也含）；
2. 没有 `DT_RUNPATH`；
3. `DT_NEEDED` 里由闭包某个依赖提供的库，那个依赖的 `lib` 在 `DT_RPATH` 里；
4. 清空 `LD_LIBRARY_PATH` 跑 `ldd`，闭包依赖提供的库解析到它的 opt 前缀；`not found` 报错；
5. 解析到系统目录的库逐条打印，不报错。

static 条目检查 `lib` / `lib64` 里有 `.a`、没有 `.so`；`bin` 里的动态 ELF（如
`--feature apps` 的 `bin/openssl`）照样做 1～5。另外，闭包里 static 依赖的库名（`libz.a` →
`libz.so*`）出现在任何产物的 `DT_NEEDED` 里时报错：说明上游没用 opt 里的 `.a`，链到了别处的
共享库。1～4 和这一条有违规时命令失败（opt 条目已经写入），例如
lmdb 1.0 的 `Makefile` 覆盖了 `LDFLAGS`，`.so` 没有 RPATH：

```text
error: runtime-lib 安装后检查发现 1 条依赖隔离违规（opt 条目已写入）：
  .../opt/lmdb-1.0.2-8a1ff651/lib/liblmdb.so.1.0: DT_RPATH 缺自己的目录 .../opt/lmdb-1.0.2-8a1ff651/lib（实际：无）
```

检查查不出「闭包里没有某个库，构建却链到了系统同名库」（例如 sqlite 找到系统 `zlib.h`
就链 `-lz`）：这类库落在第 5 条的系统库列表里，只打印。

<a id="runtime-lib"></a>
### 4.10 和产品一起装运行时库（`--runtime-lib`）

产品不链接、但运行时要用 `dlopen` 加载的库（如 PHP FFI 用的 libvips），用
`--runtime-lib <包>[@线][=属性]` 和产品一起装。可以重复写。

```bash
phprt install php@8.5 --runtime-lib libvips@8.19
phprt install php@8.5 --runtime-lib 'libvips@8.19=feature:[...],deps-variant:static'
phprt add php@8.5 --runtime-lib lmdb@0.9        # 已装实例上追加
phprt remove php@8.5 --runtime-lib libvips      # 只写包名
phprt show php@8.5                              # 组件表之后打印运行时库表
```

- **值**：和 §4.9 一样只写包名（写依赖槽、产品、组件报错并提示写法）。不写线时取产品
  bundle `[deps]` > Platform `[deps]` 里这个包的线，都没有时报错。
- **值上的属性**：产品命令里 `--dep`、`--static` 属于产品，运行时库自己的配置写在值上：

  | 属性 | 作用 |
  |---|---|
  | `feature:[名字,-名字]` | 根库自己的 feature，在 state / Platform 默认上加减；`feature:[-*]` 清空 |
  | `deps-variant:shared\|static` | 只作用于运行时库独有的依赖（产品不用的，如 glib、expat）；和产品共用的依赖固定 shared |

  其他属性报错并说明原因：`version:`（和 `@线` 重复）、`lib-variant:` / `variant:`（根库
  固定 shared，`dlopen` 只能加载 `.so`）、`source:`（必须由 phprt 构建）、`provider:`
  （值本身就是包名）、`dep:`（闭包和产品一起求解，约束写 `--dep`）。`add` 再写同一个包时，
  `feature:` 在 state 上加减（`-*` 时替换），`deps-variant:` 写了就覆盖，没写的沿用 state。两个运行时库要同一个独有依赖的形态不同时报错。
- **和产品一起求解**：运行时库和产品在同一个进程里，同一个依赖只有一份。`--dep` 作用于
  产品闭包和运行时库闭包（产品不用 glib、libvips 用 glib 时 `--dep glib=2.86` 合法）。
- **共用的依赖两边都必须是 shared**：任一边是 static，进程里就有两份代码。产品用
  `--static` 时会报错并列出改法：

  ```text
  error: 产品和 --runtime-lib 共用的依赖必须两边都是 shared，否则进程里会有两份：
    libffi：产品这份是 static（主 unit），--runtime-lib libvips 也要加载它
    pcre2：产品这份是 static（主 unit），--runtime-lib libvips 也要加载它
    zlib：产品这份是 static（主 unit），--runtime-lib libvips 也要加载它
  改法：
    产品这份改 shared: --dep libffi=variant:shared --dep pcre2=variant:shared --dep zlib=variant:shared
    或去掉运行时库: 不写 --runtime-lib libvips
  ```

  只看 phprt 求出的形态；产品源码自带、没有声明成依赖槽的库判断不出来。
- **其他报错**：
  - 根库的依赖槽已经被产品链接（如 `--runtime-lib zstd@1.6`、`--runtime-lib zlib@1.3`）：
    改用 `--dep`；
  - `--dep <根>=...` 写根库：版本只从 `--runtime-lib <包>@<线>` 给；
  - `--dep <槽>=variant:...` 写在只属于运行时库闭包的槽上：`--dep` 的形态只管产品链接的那份，
    运行时库闭包的形态写 `deps-variant:`。
- **布局**：`product-local` 复制进安装树的 `lib/phprt`（产品 profile 的
  `runtime.lib_dir`）；`shared-opt` 把闭包的 opt `lib` 追加到产品入口产物 `DT_RPATH` 末尾。
  `deps-variant:static` 时独有依赖链进根库的 `.so`，`lib/phprt` 里没有它们。
- **state / scheme**：写进 state 的 `runtime_libs`（依赖槽 -> 包、线、`features`、
  `deps_variant`），`scheme` 原样导出，如 `--runtime-lib 'libvips@8.19=deps-variant:static'`。
  改属性按「构建参数有变化」增量重建。
- **add / remove**：不编产品，按增量 install 处理：产品和依赖按签名复用，只重新整理
  运行时布局；product-local 下 `remove` 后 `lib/phprt` 里只剩产品自己还在用的库。
  shared-opt 下 `remove` 只更新 state 和 scheme：产品入口 `DT_RPATH` 里已有的 opt 目录不删
  （安装期保留产物原有的 RPATH 条目），opt 条目也不删（opt 没有 GC），进程仍能 `dlopen`
  到它；命令会打印一行说明。`remove` 的值只写包名，写属性报错；组件名和 `--runtime-lib`
  一次只能写一种。`--no-backup-php-ext-ini` 和 `--runtime-lib` 同写报错。
- **show**：只列根库，`path` 是库文件实际位置（product-local 是安装树里的文件，
  shared-opt 是 opt 条目里的文件），没有运行时库时不打印：

  ```text
  runtime-lib      version    path
  libvips          8.19.0     .phprt/php-8.5.14/lib/phprt/libvips.so
  ```

<a id="state"></a>
## 5. 状态文件

状态文件记录**当前构建方案、已编译产物的状态，以及每个节点实际使用的版本**。
默认解析只复用版本线，补丁从 `packages/**/source.toml` 取；`--lock` 时把这里的
`version` 当作精确补丁，源码地址仍从同一份 `source.toml` 取（见本手册 §锁定与旧补丁）。

### 5.1 路径

```text
.phprt/<安装目标>-<系列>/state.json
```

下文用 `.phprt` 表示工具目录；实际名字由 `phprt.toml` 的 `local_internal_dir` 决定，
它相对项目根（`--root`），留空时才是 `.phprt`。例如项目根是 `/www/blog`，
默认状态文件就是 `/www/blog/.phprt/php-8.5/state.json`。

全局模式（`--global --prefix /usr/local/php`）没有项目目录：状态写在
`<prefix>/.phprt-state.json`，完成标记是 `<prefix>/.phprt-installed`。

按安装目标和系列存放：`php@8.5` → `.phprt/php-8.5/`，`nginx@1.29` →
`.phprt/nginx-1.29/`；非默认 Bundle 使用自己的安装目标，例如 `php-zts-embed@8.6` →
`.phprt/php-zts-embed-8.6/`，安装树 `.phprt/php-zts-embed-8.6.1/`、构建根
`.phprt/build/build-php-zts-embed@8.6/`、产品锁
`.phprt/build/.locks/product-php-zts-embed@8.6.lock`。默认目标 `php@8.5` 的路径与改造前
一致。补丁从 8.5.12 升到 8.5.13 时，方案和记录不会丢；安装树仍然是
`.phprt/php-8.5.13/`。不同安装目标、不同系列的 state 和路径互不影响；依赖 opt 仍按
包共享。

### 5.2 格式

当前 schema 版本是 17；`target` / `tag` / `package_name` / `platform_bundle` / `lto` / `compiler` 记录安装目标、Bundle 身份、两个作用域的 LTO 启用策略和显式选择的编译器身份，`component_bindings` 单独保存组件显式线，
`sections` / `thread_safety` / `features` / `tools` / `build` / `default_static` 等是
可选字段，旧文件没有它们时按兼容规则读取：

```json
{
  "version": 17,
  "active": true,
  "product": "php",
  "series": "8.5",
  "target": "php",
  "tag": "default",
  "package_name": "php",
  "platform_bundle": "fedora43",
  "lto": {
    "product": { "enabled": false },
    "build_environment": { "enabled": true }
  },
  "compiler": {
    "family": "clang",
    "cc": "clang",
    "cxx": "clang++",
    "version": "21.1.8",
    "cxx_version": "21.1.8",
    "triple": "x86_64-redhat-linux-gnu",
    "arch": "x86_64",
    "source": "cli"
  },
  "installed_version": "8.5.12",
  "bindings": {
    "zlib": { "package": "zlib-ng-compat", "line": "2.3" }
  },
  "component_bindings": {
    "swoole": { "line": "6.2" }
  },
  "sections": {
    "sapi": {
      "cli": {},
      "fpm": {
        "user": "www-data",
        "group": "www-data"
      }
    }
  },
  "thread_safety": "nts",
  "configure": ["--disable-zend-signals"],
  "inputs": {
    "php_path": "/home/z/testphp/phprtv3/.phprt/php-8.5.13"
  },
  "components": {
    "swoole": {
      "line": "6.2",
      "version": "6.2.5",
      "mode": "shared",
      "installed": true,
      "deps": { "libcurl": ["...", "ssl"] },
      "features": []
    },
    "openssl": {
      "line": "",
      "version": "8.5.12",
      "mode": "static",
      "installed": true,
      "deps": {},
      "features": ["argon2"]
    }
  },
  "deps": {
    "openssl": {
      "package": "openssl",
      "line": "3.5",
      "version": "3.5.9",
      "features": [],
      "variants": ["shared"]
    },
    "zlib": {
      "package": "zlib-ng-compat",
      "line": "2.3",
      "version": "2.3.3",
      "features": [],
      "variants": ["shared"]
    }
  },
  "tools": [
    { "name": "make", "version": "4.4.1", "provider": "host" },
    { "name": "autoconf", "version": "2.72", "provider": "store" }
  ]
}
```

| 字段 | 说明 |
| --- | --- |
| `version` | schema 版本，当前 18；v3–v12 文件读取时自动迁移（补 `sections` / `default_static` / 依赖 source、variant / 产品 feature 空值；v8→v9 给产品 / 依赖 feature 前补 `...`；v9→v10 新增 `target` / `tag` / `package_name`；v10→v11 新增 `platform_bundle`；v11→v12 把旧 State 已解析值按当时作用域记为 `migrated` 快照；v12→v13 新增 `strip`，缺失按关闭读取；v13→v14 拆出 `component_bindings`、把旧 `php-<系列>` `package_name` 归一为自然名；v14→v15 新增 `lto`，缺失按关闭读取；v15→v16 把单一 `lto.enabled` 拆为 `product` / `build_environment` 两个作用域；v16→v17 新增 `compiler`，缺失表示沿用默认行为；v17→v18 feature 表达式改成加减语义：去掉 `...`，原来的替换写法前补 `-*`，`[]` 改成 `-*`），更旧的直接报错 |
| `active` | 方案是否已经初始化。false 时下次 `run_body` 按当前 EffectiveBundle seed 默认组件；写过方案（包括空方案）后 `components` 就是权威列表 |
| `product` | 逻辑 Product（如 `php`），用于 Recipe / Component / Package 归属 |
| `series` | 产品系列 |
| `target` | 用户安装目标（不带 `@系列`），如 `php`、`php-zts-embed`；旧 State 缺失时默认为 `product` |
| `tag` | Product Bundle Tag；旧 State 缺失时默认为 `default` |
| `package_name` | Product Package 的自然定义名（例如 `php`，不是手写 id）；旧 State 缺失时按当前默认 Product Bundle 恢复并校验 |
| `platform_bundle` | 选用的 Platform Bundle 名字（`bundles/platform/*.toml` 的 `name`）；旧 State 缺失时按唯一 `default = true` 解析；后续命令沿用，切换需 `--reinstall` 或 `--reset` |
| `installed_version` | 最近一次成功安装的产品补丁版本；默认解析沿用它，`update` 才前进 |
| `bindings` | 用户显式指定的**依赖槽**版本线：`{line}` 或 `{package, line}`；bundle 默认线不写在这里 |
| `component_bindings` | 用户显式指定的**外部组件**版本线：`{line}`；与 `bindings` 分开保存，组件和依赖同名时互不覆盖；省略表示没有显式组件线 |
| `sections` | 产品段选择：段名 → 条目名 → 配置名 → 值；空/缺失表示沿用 bundle 的 `[段名] default` |
| `thread_safety` | 产品线程模型；空/缺失表示沿用 bundle 的 `[thread_safety] default` |
| `configure` | 追加给 PHP configure 的参数；CLI 给了就整体替换，没给沿用；空/缺失表示没有 |
| `features` | 产品 feature 的集合表达式：`名字` / `-名字` 在 bundle 默认上加减，`-*` 清空；bundle 默认值不写进来 |
| `inputs` | 产品输入的实际值：输入名 → 绝对路径。目前只有 FrankenPHP 的 `php_path`；CLI 给了就覆盖，没给沿用；空/缺失表示没有 |
| 旧 `targets` / `sapi` 键 | 读取时按 `sections.sapi` 处理；写回只写 `sections` |
| `components.<名字>.line` | 实际使用的版本线，如 6.2；bundled 组件为空 |
| `components.<名字>.version` | 实际补丁，如 6.2.5；`--lock` 把它当作精确版本 |
| `components.<名字>.mode` | 当前挂载方式，如 static / shared / dynamic；没显式选时写解析后的默认值 |
| `components.<名字>.installed` | 是否已经编译安装并通过产品启动校验 |
| `components.<名字>.deps` | 依赖名 → 转给它的 feature |
| `components.<名字>.component_deps` | PHP 组件名 → 转给它的 feature 表达式；空数组表示选中该组件集成但不转发 feature；只保存显式选择，组件依赖闭包本身不写回 state |
| `components.<名字>.features` | 组件自己的 feature 表达式；空列表表示显式空，preset 只在没有 state 时生效 |
| `deps.<名字>.package` | 具体包（recipe 名）；与依赖槽同名时也写出来，如 `zlib-ng-compat` |
| `deps.<名字>.line` | 源码段的线，如 `2.3`；源码段由 recipe 的 `CATALOG` 决定，不进 state；逻辑线由解析时求交 |
| `deps.<名字>.version` | 依赖实际补丁；`--lock` 把它当作精确版本，如 `2.3.3` |
| `deps.<名字>.features` | 依赖 feature 的集合表达式；组件 `dep:` 的 delta 合成后写在这里 |
| `deps.<名字>.variants` | 实际构建的变体集合：`["shared"]`、`["static"]` 或两者；省略时表示这个依赖不区分变体 |
| `tools` | 上次构建实际解析到的工具：`name` / `version` / `provider`（`host` / `store`）；旧文件没有这个字段 |
| `default_static` | 上次构建设定的静态意向；`--static` 时为 true。只影响后续增量构建、`add` 的默认挂载方式和主 link unit 的链接方式 |
| `build` | 构建环境：`mode`（当前只写 `oci`；`host` 等价于没有这个字段）、`image`（digest）、`image_ref`、`runtime`、`instance`；没有这个字段表示宿主构建 |
| `strip` | 两个独立的有效 Strip 策略：`product`（Product / Extension）和 `build_environment`（Dep / Tool）；每个范围包含 `enabled`、`tool`（`gnu` / `llvm`，按编译器族的 binutils 组）、`gnu` 参数，以及与默认值不同时的 `llvm` 参数；旧 state 缺失时已安装实例按关闭处理 |
| `lto` | 安装实例两个独立作用域的 LTO 启用策略：`{ "product": { "enabled": bool }, "build_environment": { "enabled": bool } }`；旧 state 缺失时两个作用域都按关闭处理，v15 旧值迁移后两处相同 |
| `compiler` | 显式选择的编译器身份：`family` / `cc` / `cxx` / `version` / `cxx_version` / `triple` / `arch` / `binutils` / `source`；未写表示沿用默认 `CC` / `CXX` 行为 |

旧 State 同时校验 `target == generate_target(product, tag)` 且 `product` / `series` /
`tag` / `package_name` 与当前解析到的 Bundle 身份一致；不一致或原 Bundle 被删除时明确
报错，不静默切换。旧 v4 文件里的 `deps.jpeg.package` 为 `jpeg` 或空时，读取时改成 `libjpeg-turbo`；
`bindings.jpeg.package` 只有显式写了 `jpeg` 才改，空值表示默认提供者，迁移后仍为空。
`line` / `version` / `features` 不变。包名改变会改变 opt 条目（`opt/jpeg-*` →
`opt/libjpeg-turbo-*`）：有 `inputs` 的标记按新签名增量重编，没有的旧树无法判断，
按提示 `--reinstall` 重装一次。

`build` 记录这次构建用的镜像和实例：

```json
"build": {
  "mode": "oci",
  "image": "sha256:...",
  "image_ref": "quay.io/fedora/fedora:43",
  "runtime": "youki",
  "instance": "php-build"
}
```

后续命令沿用 `instance`；实例是用户级全局对象，实例名和容器 id 不参与任何指纹，
镜像 digest 同时进方案指纹和节点签名。`scheme` / `scheme --lock` 在导出的命令末尾加
`--image <digest>`，目标机器按 digest 准备镜像；规则见 [OCI.md](OCI.md) §7、§8。

`tools` 按版本列，不按名字做 key，同名工具可以有多条；它是上次构建的解析结果，
不写进 `components` / `bindings`，也不参与方案指纹。`--lock` 复用其中
`provider = "store"` 的 built 版本；宿主工具不锁版本，换机器时重新探测，
详见本手册 §锁定与旧补丁。工具不再记在 `deps` 里。

`bindings` 是“保留的显式选择”。例如：

```bash
phprt install php@8.5 --component swoole=version:6.2
```

之后不带 `version:` 再执行 install，仍会停在 6.2，因为
`component_bindings.swoole = "6.2"`。bundle 只影响没有显式选择的组件。

`component_bindings` 的键是组件名（有独立版本线的外部组件，如 `swoole`）；
`bindings` 的键是依赖槽名（如 `openssl`）。内置组件没有自己的版本线，不会出现在
`component_bindings`；同名组件与依赖可分别保存，例如 `component_bindings.lz4` 和
`bindings.lz4` 互不覆盖。

选择 provider 时，`bindings` / `deps` 的 key 仍是依赖槽，值里写具体包：

```json
"bindings": { "zlib": { "package": "zlib-ng-compat", "line": "2.3" } }
```

包名和槽名相同时省略 `package`，例如 `"openssl": { "line": "3.5" }`。组件自己的
`line`（如 bundled `zlib` 的 `1.3`）仍然是逻辑线，和依赖包的 `2.3` 不同。

v3 的 `deps.<名字>.line` 可能是编码值 `zlib-ng-compat@2.3`，`bindings` 也可能是字符串。
读取 v3 时会在内存里改成 v4：拆出 `package: zlib-ng-compat` 和纯线 `2.3`，绑定的字符串
改成对象。包名不变，已装项目的方案、前缀和构建签名都保持原样。写回就是 v4，块外字段不变。

### 5.3 选线优先级

```text
CLI 显式 --component ...=version:线 / --dep NAME=线
  > state.bindings
  > bundle 默认线（组件写顶层，依赖库写 [deps]）
  > 组件只有一条线时直接用
```

产品域的优先级独立于版本线：

```text
CLI --段名 > state.sections.段名 > bundle 的 [段名] default
CLI --thread-safety > state.thread_safety > bundle 的 [thread_safety] default
CLI --php-path > state.inputs.php_path（必填输入缺失直接报错）
```

如果某个依赖被多个组件或产品约束，取所有约束的交集：

```text
allowed = catalog 里该依赖的线
        ∩ 产品 LINES[系列] 允许的线
        ∩ 每个已选组件允许的线
```

- CLI 显式线（或 `--dep` / `version:` 里的精确补丁）不在交集里 → 报错。
- bundle 默认线不在交集里 → 报错，不自动换线；要换必须用 `--dep` 显式指定。
- 没有任何声明且交集只有一个 → 自动使用并打印提示；交集有多个或为空 → 报错并列出候选。

`--lock` 在这之后再加一层：当前闭包内、且 state 有记录的节点改用 `state.*.version`。
CLI 显式选择整体覆盖 line + version，不会留下跨线组合。只有当前闭包里的节点参与，
已删除组件的残留不参与；详见本手册 §锁定与旧补丁。

Bundle `pin` 在选择线之后决定具体补丁：没有 CLI 显式补丁、也没有 `--lock` 版本时，
若 Bundle 为这个名字声明了 `pin` 且选中的线与 `pin` 声明的线一致，就使用该精确补丁；
否则取线内最大补丁。`pin` 版本不存在或不满足声明的版本线时直接报错。`pin` 只锁定
使用时的选用版本，`catalog update` 仍照常更新 catalog；示例见
`bundles/product/nginx/nginx@1.30.toml` 中注释掉的 `# luajit = { version = "2.1", pin = "2.1" }`。

### 5.4 读写时机

| 命令 | 读 | 写 | installed |
| --- | --- | --- | --- |
| `plan` / `graph` | 是 | 否 | 不变 |
| `list` / `show` | 是 | 否 | 不变 |
| `install` / `update` | 是 | 是 | 最终方案（含 `--component`）全部设为 true |
| `install` / `update --downloads` | 是 | 否 | 不变 |
| `add` | 是 | 是 | 新组件 false，编译成功后全部 true |
| `remove` | 是 | 是 | 删除条目 |

第一次写状态时从当前产品系列的 `bundle.default_components` 补种；php 8.5 会写入
默认内置扩展（openssl、curl、libxml、zlib、sqlite3 等）；nginx 默认不装第三方模块。
补种只发生一次；之后 `default_components` 变化不影响已有 state。`--disable-default-component all`
会跳过补种并清空当前 state.components，再叠加本次 `--component`。

State 只保存带作用域的显式 Options；Bundle 的 `[component_options]` / `[dep_options]`
默认值不写入 State，每次求解按当前最终身份重新匹配。旧 State 升级后按当时组件线 /
`package@package_line` 记为 `migrated` 快照（`show` 会标明来源）：同作用域生效、优先级
低于新的显式 State / CLI、高于当前 Bundle 默认；改线 / 换 Provider 后不继承并在成功同步
后清理。显式 `feature:[-*]` 保存在组件的 `features = ["-*"]`，不会被 Bundle 默认 feature
重新填充；没有显式 feature 的组件 features 为空列表。

`update` 保持当前方案和每条线，只为当前闭包重新取 catalog 的最新补丁，不自动换线；
成功后新版本写进 state，成为下一次 `--lock` 的基准。catalog 删掉了这条线时直接报错，
不静默迁移。

`--lock` 只影响解析，不改 state：不把锁定的补丁写回 `line` / `version`。

### 5.5 feature 规则

- 产品和依赖的 `features` 保存集合表达式，不保存求值结果；在 bundle 默认上加减，
  `-*` 清空。`--feature=` 只清空产品表达式。
- 组件 `dep:依赖[...]` 和产品 recipe 的 `deps` 是 delta：在默认集合上加减；多个组件
  对同一个依赖给出相反请求时，显式关闭优先。
- `--dep '依赖=feature:[...]'` 是依赖自己的表达式：在 state / 默认值上加减，`-*` 时替换；
  `dep:依赖[-名字]` 是显式关闭，写进 state 后继续生效。
- 组件自己的 `features` 以显式选择为准：CLI 写了 `feature:[...]` 就在 State 表达式上
  加减（`-*` 时替换），没写就沿用 State 显式值（作用域匹配时）；都没有时用匹配作用域
  的 `[component_options]` 默认值。
- `remove`：按剩余组件的 dep 重新计算，允许收窄。
- `component:组件[...]` 和 bundle `component_deps` 是组件间 feature 转发 delta；目标组件自己的显式 `feature:` 在转发请求上加减（`-*` 时替换），转发请求不写进目标组件的 state。`component_configure` 的固定参数只在 `component:组件` 被选中时生效。
- 状态里记录了每个组件的 `deps` / `component_deps` / `features`，所以 `add` 不会冲掉其他组件之前的选择。
- 状态里有、recipe 里没有的组件或 feature → 报错，要求手工处理。
- feature 的 `requires` 不满足（产品系列、依赖线或宿主机命令变了）→ 报错并提示改 state、
  装缺少的命令或换依赖线。

### 5.6 写入边界

`install` / `update` 做：

1. 解析版本线并查 catalog。
2. 求解。
3. 下载源码到 `.phprt/downloads/`（缓存命中跳过）。
4. 解压产品、组件和工具源码：工具在 `.phprt/build/tools/src/<名字>/<补丁>/`
   （跨产品共享），产品和组件的源码在
   `.phprt/build/build-<安装目标>@<系列>/<名字>/<补丁>/`。依赖不在这里统一解压：
   进入编译阶段后，每个依赖在自己的 dep 锁内按 `build-session` 决定是否解压到
   `.phprt/build/deps/src/<包名>/<stem>-<short8>-<opt8>/src/`（`build-session` 在工作区根）。
5. 按节点编译安装：不同安装目标可以并行，同一安装目标的安装由
   `.phprt/build/.locks/product-<安装目标>@<系列>.lock` 串行；同一依赖条目由
   `.phprt/build/.locks/dep-<包名>-<版本>-<short8>.lock` 串行，其中先完成的进程
   提交 opt 条目（`<opt>/<包名>-<版本>-<short8>`），后到的进程等待后直接复用。
   产品安装到 `.phprt/<安装目标>-<补丁>/`。构建日志在 `<build-dir>/logs/<批次目录>/`（见 §10.5.1）；默认目标
   沿用 `product-<安装目标>-<补丁>.log` / `component-<组件>-<补丁>.log`，非默认目标文件名
   包含安装目标以区分实例。
6. 按产品 profile 做运行时整理和校验；PHP 再写 `myphp-<系列>`（非默认 Product Bundle
   可用 `[sapi] entry` 换名，如 `php-zts-embed` 写 `myphp-zts-<系列>`；只有一个 PHP 系列时
   额外写 `myphp`）。
7. 写完成标记 `.phprt/<安装目标>-<补丁>/.phprt-installed` 和依赖记录
   `.phprt-deps.json`。
8. 更新 `state.json`。

`add` 把组件写进方案并立即增量构建；`remove` 改状态并删掉该组件的产物和 `conf.d`
ini（PHP），静态组件要和产品一起重编。全新项目上的 `add` / `remove` 会先把当前系列的
默认集 seed 进 state。

`remove` 会按剩余组件重新计算 deps 和 bindings：之前用 `--dep NAME=<线>` 显式建立的
绑定可能被丢掉，重新 `add` 时要再给一次。

`--disable-default-component` 从方案里扣除默认组件：首次 install 时影响
`default_components`，已有 state 时从 `state.components` 移除；`all` 清空当前基线。
它不修改 bundle，也不做依赖展开。

`--component` 在 `install` / `update` 成功时随最终方案写入 `state.components`；
`plan` 和 `--downloads` 不写状态。

`--downloads` 只做第 1～3 步，不解压、不编译、不写状态；下载、解压或编译失败时
命令直接退出，也不写状态文件。

### 5.7 安装树与完成标记

安装树目录和完成标记分工不同：

| 目录 | 标记 | 结论 |
| --- | --- | --- |
| 没有 | 没有 | 没装过 |
| 有 | 没有 | 上次失败或中断，可以继续 |
| 有 | 有 | 装完，标记里是补丁号和方案指纹 |

```text
.phprt/php-8.5.12/.phprt-installed
version=8.5.12
target=php
product=php
series=8.5
tag=default
package=php-8.5
scheme=a348356a…（sha256，方案指纹）
resolution=5d1c9e47…（sha256，产品补丁 + 各节点版本）
inputs=2f8a1b3c…（sha256，recipe 构建参数 + 选中项）
scheme_cmd=phprt install php@8.5 'curl=mode:static,swoole=mode:shared' --sapi 'cli'（写标记时的方案）
component=swoole mode=shared
ini=swoole etc/conf.d/27-swoole.ini
ini_hash=swoole 7397bc9b…（sha256）
artifact=swoole lib/php/extensions/no-debug-non-zts-20250925/swoole.so
```

- `target` / `product` / `series` / `tag` / `package` 记录这棵树所属的安装目标和 Bundle
  身份；恢复时校验 `target == generate_target(product, tag)` 且与 State / 当前 Index 一致，
  不一致明确报错。旧标记没有这些行时按兼容处理。
- `version=` 是校验字段：和期望补丁不一致时按“没有标记”处理，不把错的树当成装完。
- `resolution=` 是产品补丁和每个构建节点 `line` / `version` / `sha256` 的规范化哈希，
  只用于判断“方案相同、解析出的补丁是否相同”，不参与解析。
- `inputs=` 是构建参数指纹：recipe 的 `configure` / `make` / `mode` / feature 等、
  用户附加的 `--configure` 参数、有效 Product Strip 策略，加本次选中项；占位符不展开、
  不含宿主路径和编译器版本。版本相同而参数变了时，`install` 保留安装树、按签名增量
  重编，不备份也不拒绝。旧标记没有这一行时只比较 `resolution`。
- `component` 一行一个组件；`ini` / `ini_hash` / `artifact` 用组件名开头，可重复出现。
- 产物写的是展开后的实际路径（recipe 里的 `*` 已经展开），删组件时按它删文件。
- `ini_hash` 是安装时 ini 的内容指纹，`remove` 用它判断文件有没有被手改。
- `.phprt-deps.json` 记录这棵树链接了哪些 opt 条目（槽 → 变体 → 包名 / 版本 /
  `build_id`），只写不读，供人工排查；它不参与复用判定、`state`、`scheme` 和
  `--lock`。删掉只会丢失这份记录，不影响构建。
- state 记录的是**方案**，并按安装目标 + 系列存放；标记记录的是**这一棵安装树**，按安装目标 + 补丁存放。
- `state.installed_version` 指向当前生效的补丁。切回旧补丁仍会走一遍安装流水线，
  已编译节点靠工作目录里的 `.phprt-sig` 签名一致来跳过，见本手册 §编译与安装；
  marker 不承担编译缓存。
- `install` 用标记判断“这个补丁装过没有”：装过且方案、解析结果都相同就是幂等成功
  （不重编、退出 0）；方案不同或解析出的版本不同则拒绝，并给出覆盖和删掉重装两条命令；
  构建参数变了则保留安装树增量重编。细节见本手册 §install。
- 方案指纹和 `scheme_cmd` 都按解析后的 `mode` / `feature` 渲染，没显式选的组件也带上
  默认值，所以首装后立刻重跑同一条 `install` 会判定为一致。
- 默认只写系列时，产品补丁就是 `installed_version`，所以会命中上面的拒绝；
  要换补丁用 `update` 或显式写补丁号。
- `install --reinstall` / `install --reset` 在下载、解压成功后把已装的树改名
  `<安装目标>-<补丁>-backup-<日期>`，再全新安装；备份目录不是安装树，`list` 不会把它当成产品。
- `remove` 按标记里的记录删 ini 和产物，删完把标记里的组件和方案指纹一起改掉；
  静态组件走重编，标记由构建重新写。
- 标记不写进 state，也不参与 `list`。
- `.phprt/backup/` 存 `add` / `remove` 改动 ini 前的备份（可用 `local_backup_dir` /
  `--backup-dir` 改位置），不写 state、不写标记，
  `list` 不会把它当成安装产品。

<a id="output"></a>
## 6. 输出

### 6.1 `plan` 的结构

`plan` 的输出是 `Sim`：

```text
Sim { root, tree, dependency_layout, <段名>: {条目名: 配置}, toolchain, linker, tools, host_commands, order: [Node], runtime: [RuntimeReport] }
```

| 字段 | 说明 |
| --- | --- |
| `root` | `--root` 的展示值 |
| `tree` | `.phprt/<安装目标>-<产品版本>` |
| `dependency_layout` | `product-local` / `shared-opt`；文本输出在头部显示为 `layout` |
| `sapi` / `modules`（按段名展开） | 本次段选择：条目名 → 配置名 → 值；没有这个段的产品不出现该字段 |
| `toolchain` | 实际编译器档位；显式选择编译器族（`--toolchain` / state / Bundle）时还带 `family` / `source` / `note`，未显式选择且产品没有 `toolchain` 声明时为 `null` |
| `linker` | 本次 Linker 的偏好链和解析结果，字段见下 |
| `lto` | 本次两个作用域的 LTO：`product` 与 `build_environment` 各自包含 `enabled` / `source` / `family` / `compiler` / `compile` / `link` / `archive_tool` / `allowed_linkers` / `plugin` / `note`；文本形式在 `linker` 段后打印 `lto` 段，并分 `product` / `build_environment` 子段 |
| `tools` | 本次用到的构建工具（host + built）以及解析失败项 |
| `host_commands` | 宿主缺少的构建命令、安装命令，以及工具 recipe 写的一句话说明（`reasons`）；没有缺失项时为 `null` |
| `order` | 拓扑序节点数组；需要构建的工具节点排在最前面 |
| `runtime` | 入口节点的布局预览：`node` / `mode` / `rpath` / `copy`；`product-local` 的 `mode` 是 `install-time` 并给出复制目标，`shared-opt` 是 `link-time` 并给出绝对 opt rpath |

`linker` 字段：

| 字段 | 说明 |
| --- | --- |
| `strength` | `requirement`（`--linker` 或工具链自带，不回退）；没有编译器族声明 Linker 时为 `preference`（按 `system`） |
| `source` | `cli` / `toolchain`（选中编译器族自带）/ `implicit`（族没有声明 Linker，按 `system`） |
| `chain` | 候选，只有一项，如 `["lld"]` |
| `used_fallback` | 是否用了首选之外的候选；Linker 不回退，固定为 `false` |
| `value` | 解析后的值 `system` / `bfd` / `mold` / `lld`；全部不可用时为 `null` |
| `injected` | 是否向 Build Flow 注入参数；`system` 为 false |
| `executable` | 探测到的可执行文件；`system` 和不可用时为空 |
| `version` | 探测到的版本；同上 |
| `platforms` | 该条目允许的平台；`system` 为空 |

`Node` 字段：

| 字段 | 说明 |
| --- | --- |
| `id` | 产品 `product:<名字>@<版本>`；工具 `tool:<名字>@<版本>`；组件 / 依赖 `component:<名字>` / `dep:<名字>` |
| `kind` | `dep` / `component` / `product` / `tool` |
| `name` / `version` | 目标名和版本（补丁默认来自 catalog 或 Source Index；`--lock` 时用 state 指定、源码仍来自 catalog；无源码产品 FrankenPHP 用 `package.toml` 的 `version`） |
| `line` | 选中的版本线，如 `6.2`；bundled 组件为空 |
| `source` | 组件的来源 `bundled` / `external`；产品 / 依赖为空 |
| `mode` | 组件挂载方式，如 `static` / `shared` / `dynamic`；其他为空 |
| `strategy` | 挂载策略 `fold` / `standalone`；其他为空 |
| `url` | 源码地址；bundled 组件为空 |
| `source_path` | 组件在产品源码树里的相对路径；bundled 源码路径或 external fold 覆盖的复制目标 |
| `sha256` | catalog 里的校验和 |
| `unpack` | 解压目录；bundled standalone 组件显示拷贝出来的构建目录；预编译工具显示安装前缀；无源码工具不输出 |
| `prefix` | 安装前缀 |
| `needs` | 实际依赖的 `dep:*` / `component:*` / 产品节点；`component:*` 表示 PHP 组件依赖边 |
| `tools` | 本节点解析到的构建工具，如 `autoconf 2.72 (store)`、`make 4.4.1 (host)` |
| `for` | 工具节点专用：哪些节点需要这一版，按名字去重，如 `["xdebug"]`；其他节点为空 |
| `for_all` | 工具节点专用：`for` 覆盖本次全部非工具节点时为 `true`，文本显示 `all nodes` |
| `modules` | 组件提供的模块 |
| `deps` | 组件选中的依赖集成：`[{name, features}]`（dep 槽）；组件依赖转发不在此字段 |
| `features` | 该组件 / 依赖实际启用的 feature（含历史累计） |
| `configure` | 展开后的 configure 参数；产品节点末尾包含 `--configure` 追加的参数和 Linker 变量 / flags |
| `linker` | 本节点的 Linker 注入方式：`env:LDFLAGS` / `cmake-linker-type:MOLD` / `cmake-flags`；`system` 和工具节点不输出 |
| `inputs` | 产品输入：输入名 → 绝对路径；只有产品节点有，其他节点为空 |
| `steps` | standalone 组件的构建步骤 |
| `make` | dep / product 的 make 步骤 |
| `artifacts` | 预期产物 |
| `ini` / `ini_lines` | PHP shared 组件的 ini 文件和内容 |

### 6.2 路径规则

| 对象 | 值 |
| --- | --- |
| 安装树 | `.phprt/<安装目标>-<产品版本>` |
| 项目入口（PHP） | 选中 `cli` sapi 时写 `<root>/myphp-<系列>`；Product Bundle 可用 `[sapi] entry` 覆盖（`php-zts-embed` 为 `<root>/myphp-zts-<系列>`）；只有一个 PHP 系列时额外写 `<root>/myphp` |
| 依赖库 | `product-local`：`{tree}/<产品 profile 的 runtime.lib_dir>`；`shared-opt`：不从 opt 复制，入口产物 rpath 指向 `<opt>/<包名>-<版本>-<8 位 build_id>/lib` |
| dep 前缀 | `<opt>/<包名>-<版本>-<8 位 build_id>`；provider 用具体包名。本地 opt 默认 `.phprt/opt`，全局 `~/phprtopt` |
| 依赖记录 | `{tree}/.phprt-deps.json`（全局模式在 `<prefix>/.phprt-deps.json`）；记录本树链接的 dep `build_id`，只写不读，与 state 无关 |
| 运行时数据目录 | 依赖 recipe 的 `runtime_dirs` 声明的前缀内目录（如 lua-resty 的 `share/lua/5.1`）复制到 `{tree}/<目录>`；清单 `{tree}/.phprt-files.json` 记录本树部署的目录，卸载 / 重装时清理，目录不进 `build_id` |
| 源码缓存 | `<root>/.phprt/downloads/<包名>/<URL 最后一段>` |
| 依赖工作区 / 源码根 | `.phprt/build/deps/src/<包名>/<stem>-<8 位 build_id>-<opt8>/`，源码根是其下 `src/`；`build-session` 在工作区根；不同 `build_id` / opt 根隔离 |
| 解压目录（产品或组件） | `.phprt/build/build-<安装目标>@<系列>/<包名>/<源码目录名>`（默认，跟随 `local_internal_dir`） |
| 工具源码 / 安装根 | `.phprt/build/tools/src/<包名>/<源码目录名>`、`.phprt/build/tools/<名字>-<版本>-<签名前 8 位>`；跨产品共享 |
| Go 缓存 | `.phprt/build/goruntime/{gocache,gomodcache,gopath}`；`gocache = "system"` 时不注入，用构建环境的 |
| bundled standalone 组件源码 | `.phprt/build/build-<安装目标>@<系列>/<产品>/<产品源码目录名>/<source_path>` |
| bundled standalone 组件构建目录 | `.phprt/build/build-<安装目标>@<系列>/<组件名>/<产品>-<产品版本>` |
| 构建日志 | `<build-dir>/logs/<批次目录>/`（默认 `.phprt/build/logs/`）；非默认安装目标在文件名中包含目标名，默认目标沿用旧命名 |
| external 组件源码 | 下载地址最后一段，解压到产品构建根下 |
| ini | `{tree}/etc/conf.d/<ini>` |
| `.so`（PHP） | `lib/php/extensions/*/<name>.so` |
| `.so`（nginx dynamic） | `modules/*.so` |

源码目录名取 URL 最后一段（去掉查询串）并去掉 `.tar.gz` / `.tgz` / `.tar.xz` / `.txz` /
`.tar.bz2` / `.zip` / `.deb`。

`plan` 是只读预览，不复现构建环境，所以依赖前缀/工作区里的 `<build_id>` 显示成占位；
真实短 id 在 `install` 时算。

### 6.3 文本格式

先打印头部、toolchain 段（显式选择时显示 `family` / `source`）、linker 段、lto 段（含 `product` / `build_environment` 两组）、tools 段、host commands 段和构建顺序，再逐节点输出：

```text
phprt plan
  root    /home/z/project
  tree    .phprt/php-7.4.33
  sections sapi=cli

toolchain
  cc        gcc 15.3.1 (>= 14)
  cxx       g++ 15.3.1 (>= 14)
  triple    x86_64-redhat-linux / x86_64
  cflags    -std=gnu17 -Wno-error=incompatible-pointer-types

linker
  strength  requirement
  source    cli
  chain     bfd
  value     bfd
  injected  yes
  executable ld.bfd 2.45.1

tools
  ar  (host)
  autoconf 2.72 (store) -> .phprt/build/tools/autoconf-2.72-<build_id>  for ffi, opcache, xdebug
  make 4.4.1 (host)
  patchelf 0.19.3 (store) -> .phprt/build/tools/patchelf-0.19.3-<build_id>  for curl, ffi, ..., php
  ...

host commands
  missing   cmake nasm
  install   sudo dnf install cmake nasm

build order
   1. tool:autoconf@2.71        for xdebug
   2. tool:autoconf@2.72        for zlib
   3. dep:zlib                  2.3.3  package zlib-ng-compat
   4. dep:openssl               3.5.9
   5. component:curl            (bundled static)
  ...
  25. product:php@8.5.12
  27. component:xdebug          (external shared, line 3.5)
```

每个节点一段：

```text
[4/27] component:curl 8.5.12
  from       ext/curl
  prefix     .phprt/php-8.5.12
  needs      dep:libcurl
  tools      autoconf 2.72 (store)
  modules    curl
  dep        libcurl [ssl]
  features   ssl
  flag       --with-curl=...
```

provider 节点的槽名不变，构建目录和前缀用包名：

```text
[3/27] dep:zlib 2.3.3
  source     https://github.com/zlib-ng/zlib-ng/archive/refs/tags/2.3.3.tar.gz
  sha256     f9c65aa9...
  unpack     .phprt/build/deps/src/zlib-ng-compat/2.3.3-<build_id>-<opt8>/src
  prefix     .phprt/opt/zlib-ng-compat-2.3.3-<build_id>
  line       2.3
  linker     env:LDFLAGS
  configure  ./configure
  configure  --zlib-compat
  configure  --prefix=...
  make       make
  make       make install
  outputs    lib/libz.so
```

标签随节点变化：

- fold 组件：每个 `configure` 正向参数一行 `flag`，以及 profile 追加的参数。
- standalone 组件：每个构建步骤一行 `step`。
- product / dep：`configure` 每个参数一行，`make` 每个步骤一行。
- 组件选中的依赖集成输出一行 `dep        libcurl [ssl]`；选中的 feature 输出在
  `features` 行（与 dep 的 feature 共用这个字段）。
- product 的 `configure` 里每个 bundled 组件只出现正向参数或产品 recipe
  `bundled_disable` 的关闭参数其中一组，不会同时出现 `--without-x` 和 `--with-x`。
- 有值才输出：`source`、`from`、`sha256`、`unpack`、`needs`、`tools`、`modules`、`deps`、
  `features`、`outputs`、`ini`、`linker`（`system` 和工具节点不输出）。
- `tools` 段在宿主工具名后不带版本时显示 `(host)`；built 工具显示 `(store) -> 前缀`；
  解析不出来的显示 `名字 (无法解析: 原因)`。同名工具只要有一处解析不出，汇总列表就
  只留“无法解析”那条（节点自己的 `tools` 行照旧）。`plan` 不因工具缺失失败。
- `host commands` 段只在有缺失项时出现：`missing` 是命令名，`install` 是按发行版
  拼好的安装命令；未映射的包名单独一行 `unmapped`。工具 recipe 写了
  `need_packages(..., reason = ...)` 时，`missing` 后面每个命令一行
  `reason  perl：当前 perl 模块不全，需要安装完整的 perl 包`。
  识别不出包管理器时 `install` 写“未识别发行版，请用本机包管理器安装”。
  规则见本手册 §宿主缺命令。
- `toolchain` 段的编译器命令不存在时，该行显示 `gcc (缺少)`。
- 首次项目会把 bundle 的 `default_components` 算进方案；`plan` 输出里能直接看到这些节点。
- dep 的 `configure` 包含未启用 feature 的 `disable` 参数（如 `--without-ssl`）。

`build order` 里组件显示 `(source mode, line X)`；产品不显示版本，dep 显示线对应的
补丁；包名和槽名不同时追加 `package <包名>`。工具的 id 已带 `@版本`，不再重复版本号。
built 工具后面加 `for 消费者`；消费者覆盖全部非工具节点时写 `for all nodes`。

需要版本线的节点还会多一行：

```text
  line       6.2
```

### 6.4 JSON

`plan --json` 输出 `Sim` 的序列化，字段与上表一致。`Sim` 顶层始终带 `lto.product` 和 `lto.build_environment`（各自有 `enabled`、`source`；启用时还有族、编译器、配方参数、插件和允许的 Linker），文本形式在 `linker` 段后打印 `lto` 段并分两组输出。示例：

```json
{
  "root": ".",
  "tree": ".phprt/php-8.5.12",
  "sapi": {
    "cli": {}
  },
  "toolchain": {
    "cc": "gcc",
    "gcc": "15.3.1",
    "cxx": "g++",
    "gxx": "15.3.1",
    "triple": "x86_64-redhat-linux",
    "arch": "x86_64",
    "missing": [],
    "gcc_band": ">= 9",
    "gxx_band": ">= 9",
    "cflags": "",
    "cxxflags": ""
  },
  "tools": [
    {"name": "make", "version": "4.4.1", "provider": "host", "prefix": ""},
    {"name": "autoconf", "version": "2.72", "provider": "store", "prefix": ".phprt/build/tools/autoconf-2.72-<build_id>"}
  ],
  "host_commands": {
    "pm": "dnf",
    "missing": ["gcc", "g++", "cmake", "make", "m4"],
    "reasons": {},
    "unmapped": [],
    "install": "sudo dnf install gcc gcc-c++ cmake make m4"
  },
  "order": [
    {
      "id": "component:curl",
      "kind": "component",
      "name": "curl",
      "version": "8.5.12",
      "line": "",
      "source": "bundled",
      "mode": "static",
      "strategy": "fold",
      "url": "",
      "source_path": "ext/curl",
      "needs": ["dep:libcurl"],
      "deps": [
        {"name": "libcurl", "features": ["ssl", "nghttp2"]}
      ],
      "features": [],
      "configure": ["--with-curl=..."],
      "ini": "",
      "ini_lines": []
    }
  ]
}
```

`list`、`show` 和 `graph` 只有文本输出。

dep 节点有可选字段 `package`（具体包名）；`line` 是源码段的线，`unpack` / `prefix`
使用包名。普通节点和槽名等于包名时不输出 `package`。

`list` 不带参数：

```text
product        version      platform     tree
php@8.5        8.5.12       fedora43     .phprt/php-8.5.12
nginx@1.29     1.29.8       debian13     .phprt/nginx-1.29.8
```

`show <安装目标>@<系列>`：

```text
series 8.5（php 8.5.12）
platform-bundle fedora43
name             source    modes              version    status
curl             bundled   static,shared      8.5.12     installed
swoole           external  shared             6.2.5      pending
xdebug           external  shared             3.5.3      available
```

版本列是当前系列下 recipe 解析出的版本；bundled 组件跟随产品补丁。
没有 state 时，bundle `default_components` 里的组件显示为 `pending`，其他 recipe 显示
`available`。

### 6.5 下载、解压和编译输出

`install` / `update` 在计划之后输出下载过程；`--downloads` 只输出到下载结束。
所有下载日志走 stderr，stdout 仍然只有计划和结果行。

```text
源码缓存: .phprt/downloads
并发: 10 个文件（每站点 2），单文件分片 4（≥8 MB 才启用）
  [product] php 8.5.12             [██████████████████░░░░░░░░░░]  72%  10.04 MiB/13.94 MiB  3.41 MiB/s
  [deps] openssl 3.5.9             ⠹ 1.20 MiB
  [component] lua-nginx-module 0.10.29  ⠸ 等待
  [product] php 8.5.12             ✓ 完成（13.9 MB）
  [deps] libzip 1.12.1             ✓ 复用（跳过下载）
下载完成: 1 个，已存在 0 个，复用 1 个
```

- 进度框只在终端里启用；其他情况逐行输出。
- 还没轮到的行显示 `⠸ 等待`，不转圈，免得看起来在跑。
- 长度未知的文件显示转圈和已下载字节数。
- 缓存命中显示 `✓ 已存在（大小）`。
- opt 条目完整、本次会直接复用的依赖显示 `✓ 复用（跳过下载）`，不读缓存也不联网；
  `--downloads` 永远不会出现这一行，它要全量下载源码。
- 汇总里的“复用 N 个”按压缩包计，不按依赖节点计（同一源码包可能服务多个节点）。
- 单个文件失败显示 `✗ 失败: 原因`，末尾再汇总。
- 失败汇总见本手册 §下载。

下载之后按拓扑序解压产品、组件和工具源码，和下载共用同一套进度框；非终端或
`--ui plain` 时逐行输出：

```text
解压源码（按构建顺序，2 个）
[1/2] [product] php 8.5.12 解压 php-8.5.12.tar.xz → .phprt/build/build-php@8.5/php/php-8.5.12
[product] php 8.5.12 ✓ 解压完成
[tool] autoconf 2.72 ✓ 已解压
解压完成: 1 个，已存在 1 个，复用 0 个
```

- 已存在的解压目录显示 `✓ 已解压`，不再打印进度行。
- 依赖源码不在这一段；进入编译后每个依赖在 dep 锁内按 `build-session` 解压到
  `.phprt/build/deps/src/<包名>/<stem>-<short8>-<opt8>/src/`，解压前后更新会话的
  `extract` 状态；opt 条目完整时直接复用，不创建/修改工作区和日志。
- 解压失败显示 `error: 解压 <文件>: 原因`，退出码 1，不写 state。
- 解析细节见本手册 §解压。

解压之后按拓扑序编译，和下载/解压共用进度框。终端里是这样：

```text
编译并安装（按构建顺序，9 个）
  [deps] openssl 3.5.9             ✓ 已构建
  [deps] libcurl 8.23.0            ✓ 已构建
  [product] php 8.5.12 make        ⠹ 1m 20s
  [component] swoole 6.2.5         ⠸ 等待
```

- 正在执行的节点显示转圈和这个节点的已用时间；时间在走，说明没卡住。
- 同一节点从 `configure` 换到 `make`、`install` 时只换动词，秒表不回零。
- 还没轮到的节点显示 `⠸ 等待`，不转圈，免得看起来在跑。
- 已完成的节点显示 `✓ 已构建`，从进度框移出，固定成一行。
- 标签跟节点类型走：`[deps]` / `[component]` / `[product]` / `[tool]`；工具节点的
  下载、解压、编译都显示 `[tool]`，不是 `[deps]`。
- `--ui plain` 时逐行输出：

```text
编译并安装（按构建顺序，9 个）
[deps] openssl 3.5.9 ✓ 已构建
[3/9] [product] php 8.5.12 configure
[3/9] [product] php 8.5.12 make
[product] php 8.5.12 ✓ 完成
[component] swoole 6.2.5 ✓ 已构建
编译完成: 2 个，复用 0 个，已构建跳过 7 个
```

- 复用依赖显示 `✓ 已复用`，不执行命令、不写 `.phprt-sig`、不查产物，也不修改工作区和日志。
- 依赖失败后保留工作区、源码、构建目录和日志，会话记录失败步骤；重跑按会话恢复，
  日志追加写入。
- 失败显示 `✗ 失败`，末尾打印日志路径和末尾 40 行，退出码 1，不写 state。
- 细节见本手册 §编译与安装。

### 6.6 状态文件输出

`plan` 只打印计划，不写文件。

`install` / `update` 打印同样的计划、下载、解压和编译输出，然后追加：

```text
已写入 ./.phprt/php-8.5/state.json
```

`--downloads` 不写状态，只追加：

```text
源码已下载到 ./.phprt/downloads（未解压）
```

`add` / `remove` 不打印计划，只输出结果行。

`add`（该版本已装过，编译完成后）：

```text
已加入 xdebug（shared）并完成编译
已写入 ./.phprt/php-8.5/state.json
```

`add`（该版本还没装过，只记方案）：

```text
已加入 swoole（shared）；这个版本还没装过，先 phprt install php@8.5
已写入 ./.phprt/php-8.5/state.json
```

`add` 重复加、产物齐全：

```text
swoole 已在方案里（shared），产物齐全
```

`remove`（动态组件，先备份 ini）：

```text
已备份 ini: .phprt/backup/20261117-163035_swoole.ini
已移除 swoole（shared），删掉 2 个文件：
  lib/php/extensions/no-debug-non-zts-20250925/swoole.so
  etc/conf.d/27-swoole.ini
已移除组件 swoole
已写入 ./.phprt/php-8.5/state.json
```

`remove`（磁盘上已经没有可删的文件）：

```text
已移除 swoole（shared），磁盘上没有可删的文件
已移除组件 swoole
已写入 ./.phprt/php-8.5/state.json
```

`add` / `remove` 静态组件会先打印重编代价并确认，确认后重编，编译输出同 `install`。

文件格式见本手册 §状态文件。

### 6.7 audit 输出

```text
audit php@8.5

component:openssl
  source  .phprt/build/build-php@8.5/php/php-8.5.12/ext/openssl
  --with-openssl                     configure
  --with-openssl-argon2              feature argon2
  --with-openssl-legacy-provider     ignored: 会改变默认 TLS 行为，需要单独验证
  feature argon2                   默认开  requires product 8.4/8.5/8.6，dep:openssl 3.5/4.0
```

- 每个组件 / 依赖一个段落；`source` 是源码目录，`note` 说明为什么拿不到清单。
- 有 `state.tools` 时先输出 `build tools` 段，列出上次构建用到的工具和 provider；
  工具没有上游选项，不出现在组件段落里。
- `--json` 输出 `{product, series, components[], tools[]}`；每个组件的 `options[]` 是
  `{option, state, detail?}`，`state` 为 `configure` / `feature` / `ignored` / `missing`。
- `features[]` 带 `default_on`（当前系列 bundle 是否默认开）、`available`（requires 是否满足）
  和 `unavailable`（不满足原因；平台条件不满足时用统一平台诊断文本）。
- `requires` 文本会列出产品系列、依赖线、宿主机命令、`requires.platform` 表达式和
  `requires.thread_safety`（线程模型要求）。
- `audited=false` 的组件（产品 profile 的 `audit=none`）不要求处置选项。

<a id="lock"></a>
## 7. 锁定与旧补丁

`--lock` 把 state 里记录的补丁当作精确版本；不带 `--lock` 时只复用版本线，补丁仍取
catalog 当前值。state 是锁的唯一事实来源，没有独立 lock 文件。

### 7.1 默认行为

目标写 `<安装目标>@<系列>`（不是显式补丁），且 state 有 `installed_version` 时：

1. 产品补丁 = `state.installed_version`；`update` 除外。
2. 已有外部组件的 line = `state.components[].line`。
3. 已有依赖的 line = `state.deps[].line`。
4. bundled 组件的 line 不参与锁定；它的源码在产品 tarball 里，版本跟产品补丁。
5. 没有 state 记录的新组件 / 新依赖，按 bundle 默认线或唯一可用线解析。
6. 补丁仍按 catalog 当前值取；当前 Bundle 声明了 `pin` 时用 pin 指定的补丁，`--lock` 或 CLI 显式补丁仍优先于 pin。

优先级：

```text
CLI 显式产品补丁 / --dep / version:
  > state 记录的 line
  > bundle 默认线
  > 只有一条线时自动使用

具体补丁：CLI 显式补丁 / --lock > Bundle pin > 线内最大补丁
```

示例：

```bash
# catalog 把 php 8.5 升到 8.5.13，state 里装的是 8.5.12
phprt plan php@8.5
# product:php@8.5.12；已有 openssl 仍走 state 的 3.5 线，补丁取 catalog 当前 3.5.x
```

`install php@8.5` 因此不会再提示“已存在旧版本”，也不会自动升级；升级统一走
`phprt update php@8.5`。

显式写产品补丁仍然是覆盖：

```bash
phprt install php@8.5.13        # 明确要 8.5.13
phprt update php@8.5            # 跟随 catalog 升级到 8.5 线最新补丁
```

默认模式下，state 记录的产品补丁在 catalog 里不存在时直接报错，不回落最新版本：

```text
state 里的 php 8.5.12 不在 catalog（8.5 线可用：8.5.13, 8.5.12）；
用 phprt update php@8.5 升级，或在 catalog 里保留旧版本
```

`install <安装目标>@<系列> '组件列表'` 会替换当前组件方案：

- 不再使用旧 `state.components` / `state.deps` 的 line 作为 pin；
- 列表里的 `version:` / `--dep` 和 bundle 默认线决定新方案；
- 产品补丁仍按上一节处理（已有 `installed_version` 时保持）。

### 7.2 `--lock`

`--lock` 在默认行为上再锁补丁。支持的命名：

```bash
phprt plan    php@8.5 --lock [--json]
phprt install php@8.5 --lock
phprt add     php@8.5 swoole --lock
phprt remove  php@8.5 swoole --lock
phprt scheme  php@8.5 --lock
```

`update` 不接受 `--lock`；它就是升级入口。

规则：

1. 必须有 `installed_version`；没有安装完成的产品时报错：

   ```text
   当前没有安装完成的产品，--lock 没有可锁定的版本；
   先 phprt install php@8.5，或用 phprt scheme php@8.5 --lock 导出源项目的精确方案
   ```

2. 只锁当前闭包内、且 state 里有 `version` 记录的节点。
3. 新加入、state 里没有记录的节点仍取该线最大补丁；`--lock` 只锁已有记录。
   `scheme --lock` 例外：它要导出可复现命令，闭包内没有 state 记录的节点会用本次
   解析实际选中的 artifact version 补齐。
4. 该线的补丁数组里找不到锁定版本时报错，不回落：

   ```text
   lock 里的 zlib 1.3.2 不在 catalog（线 1.3 可用：1.3.3）；
   用 phprt update php@8.5 升级，或在 catalog 里保留旧版本
   ```

5. CLI 显式选择整体覆盖 binding（线 + 补丁一起换），不是只改补丁字段：

   ```text
   state:     openssl line=3.5 version=3.5.9
   CLI:       --dep openssl=4.0
   resolver:  openssl line=4.0 version=<4.0 线最大补丁>
   ```

   不允许出现 `line=3.5` 加 `version=4.0.x` 这种跨线组合。CLI 值先按 catalog 的
   line 精确匹配；不匹配时在各线的补丁数组里按版本号反查所属线；都找不到就报错并
   列出可用版本。组件用 `version:` 走同一套规则。

   provider 的显式值写成 `--dep zlib=zlib-ng-compat@2.3` 或
   `--dep zlib=zlib-ng-compat@2.3.3`：线是源码段的线，补丁是该段里的版本。
   换回默认实现时写 `--dep zlib=1.3`，state 的 `package` 回到 `zlib`。

6. 显式产品补丁：产品按显式补丁，其他已有节点仍按 lock。
7. `--lock` 不改变构建必要性。static / fold 组件改 PHP configure 时，PHP 仍会重编；
   `--lock` 只避免已有依赖被升级而多出的重编。
8. 构建工具也按 `state.tools` 锁定：`provider = "store"` 的 built 版本优先于宿主，
   保证“上次真的编过的 autoconf 版本”能被复现。同一名字有多个锁定版本时，取满足
   当前区间的最高的那个；锁定版本不满足当前要求、或不在 catalog 里时直接报错，
   不静默回退。宿主工具不锁版本，换机器重新探测。

`--lock` 和完整方案列表不能一起用：

```bash
phprt install php@8.5 --lock 'curl=mode:static,...'   # 报错
```

方案列表已经可以带精确版本；两个来源同时决定版本会互相覆盖。换机器复现用
`scheme --lock` 生成的命令。

`--lock` 只锁“当前闭包 ∩ state”里已有的补丁；已删除组件和历史依赖的残留不会
被带回解析。闭包外的旧补丁缺失不影响命令。两遍解析之间如果闭包发生变化，
`--lock` 会报错，普通命令只打印注意。

### 7.3 `update`

```text
update =
  保持当前 Scheme
  + 保持当前 version line
  + 重新为当前 dependency closure 选择 catalog 中最新 patch
```

例如：

```text
before:
php       8.5.12
swoole    6.2.6
openssl   3.5.9
zlib      1.3.2

catalog:
php       8.5.13
swoole    6.2.7
openssl   3.5.10
zlib      1.3.3

phprt update php@8.5
→ php       8.5.13
  swoole    6.2.7
  openssl   3.5.10
  zlib      1.3.3
```

- line 不变：`swoole` 仍在 6.2，`openssl` 仍在 3.5，`zlib` 仍在 1.3；
- 产品补丁取 catalog 当前（8.5 线 8.5.13）；
- 成功后新版本写进 state，成为下一次 `--lock` 的精确基准；
- catalog 删掉了 state 记录的线时直接报错，不静默换线；
- `update` 不受旧 `installed_version` 约束，否则它就升不动了；
- 当前 Bundle 用 `pin` 固定的依赖保持 pin 的补丁，不跟随 catalog 最新补丁，也不进入本次
  自动补丁检查；其他依赖仍正常升级。

### 7.4 `scheme --lock`

普通 `scheme` 只导出方案；`scheme --lock` 导出当时的解析结果：

```bash
phprt install php@8.5.12 \
  'openssl=mode:static,feature:[argon2],curl=mode:static,dep:libcurl[ssl],swoole=mode:shared,version:6.2.5,zlib=mode:static' \
  --dep libcurl=8.23.0 --dep openssl=3.5.9 --dep zlib=zlib-ng-compat@2.3.3
```

| 对象 | 导出方式 |
| --- | --- |
| 产品 | 目标写成 `产品@补丁` |
| 有自己版本线的外部组件 | `version:<补丁>`（catalog 里有旧补丁时写补丁） |
| bundled 组件 | 不写 `version:`，源码在产品 tarball 里 |
| 依赖库 | `--dep 名字=<补丁>` |
| provider 依赖 | `--dep 槽=包@<补丁>`，包名前缀不能省 |
| mode / feature / dep 转授 | 和普通 `scheme` 一样 |
| 段选择 | `--sapi '...'` / `--thread-safety`，来自 state.sections / bundle 默认值 |
| 附加 configure | `--configure=ARG`，来自 `state.configure`；只锁版本，不锁这些参数 |
| 产品输入 | `--php-path=PATH`，来自 `state.inputs`；只锁版本，不锁这些参数 |
| 构建环境 | state 有 `build`（OCI 实例）时，普通 `scheme` 和 `scheme --lock` 都在末尾加 `--image <digest>`，见 [OCI.md](OCI.md) §7；实例名不导出 |

- 只导出当前闭包里的节点：已删除组件留在 `state.deps` / `state.bindings` 的历史记录
  不写进命令；`bindings` 在渲染前按闭包过滤；
- 要求 state 有 `installed_version`，否则报错；
- 每个旧补丁都必须能在 catalog 里找到；找不到时直接报错，不生成一条执行会失败的假 lock；
- 版本来源是 state 记录优先；闭包里 state 没有 `version` 记录的节点，用本次解析
  实际选中的 artifact version 补齐；
- 不导出 built 工具版本：`scheme --lock` 只写产品补丁、组件和依赖版本；目标机器没有
  源项目的 `state.tools`，工具按当地宿主 / catalog 重新解析；
- bundled 组件的 `version` 是产品补丁，永远不会被当成它自己的源码版本；同名依赖库
  （如 dep openssl / dep zlib）仍按依赖导出；
- 默认提供者的依赖也会导出成 `--dep zlib=zlib-ng-compat@2.3.3`。重放时它成为 CLI 显式线，
  会写进 `state.bindings`；原项目只走 bundle 默认时 `bindings` 为空。

### 7.5 catalog 的补丁数组

适用于产品、组件和依赖库的所有版本线。

每条线是一个数组，保存这条线发布过的所有补丁；默认选择取数组中版本最大的补丁，
和数组顺序无关：

```toml
[zlib]
"1.3" = [
    { version = "1.3.3", url = "https://zlib.net/fossils/zlib-1.3.3.tar.gz", sha256 = "..." },
    { version = "1.3.2", url = "https://zlib.net/fossils/zlib-1.3.2.tar.gz", sha256 = "..." },
]
```

规则：

- 新版本直接加进数组，旧版本保留不删除；
- 每个元素的 `url` 必须是该版本的真实地址，不能只写版本号；`sha256` 可以不写（或写空串），
  这时下载只按远端大小校验（§8），新加的线先这样写、用 `--downloads` 下好包再回填；
- 默认取最大版本；显式安装旧版本、`--lock`、`scheme --lock` 按版本精确查找；
- state 只记版本，不复制 `url` / `sha256`；catalog 是唯一源码来源；
- 旧版本缺失时命令直接报错，不自动改用最大版本。

<a id="download"></a>
## 8. 下载

`install` / `update` 在求解完成、打印计划之后，先把本次方案需要的源码包下载到
`.phprt/downloads/`，再交给解压阶段；`--downloads` 只做下载这一步。

### 8.1 触发方式

```bash
phprt install 8.5                 # 下载（命中跳过）→ 解压 → 写 state
phprt install 8.5 --downloads     # 只下载，不解压、不写 state
phprt install php@8.5 --component swoole --downloads
phprt install php@7.4 --component swoole --offline
```

- 方案 = state 里的组件 - `--disable-default-component` + 本次 `--component` 点名的组件（`all` 清空基线），和 `install` 完全一致；`--downloads` 只下载，不写 state。
- 下载清单直接来自求解结果，不单独再算一遍；缓存命中就跳过。
- 下载之前已经判定过依赖复用：条目完整的依赖不下载，显示 `复用（跳过下载）`。
  `--downloads` 不参与这个判定，仍然全量下载源码，供之后离线安装；缓存为空时
  `--downloads --offline` 仍然会失败。
- 下载失败时命令退出 1，**不写 state**，也不会进入解压。
- `--downloads` 成功时只打印缓存位置，不改 state。
- 解压行为见本手册 §解压。

### 8.2 下载清单

| 节点 | 是否下载 | 缓存路径 |
| --- | --- | --- |
| `php` | 是 | `php/<URL 最后一段>`，如 `php/php-8.5.12.tar.xz` |
| `dep` | 是 | `<项名>/<URL 最后一段>`，如 `openssl/openssl-3.5.9.tar.gz` |
| `ext`（非内置 ext（origin 推导为 pecl）） | 是 | `<项名>/<URL 最后一段>`，如 `swoole/swoole-6.2.5.tgz` |
| 内置 ext（origin 推导为 builtin） | 否 | 源码在 PHP tarball 里 |
| 需要构建的工具 | 是 | `<项名>/<URL 最后一段>`，如 `autoconf/autoconf-2.72.tar.xz` |

清单按拓扑序生成，顺序只影响开始顺序，实际执行受并发限制。
每个源码包放在以项名（产品 / 依赖库 / 组件 / 工具名）命名的子目录里；不同项的压缩包
即使同名也互不覆盖。同一个项目录里再出现同名文件（不同 URL）时直接报错，不静默覆盖。

### 8.3 缓存布局

工具目录默认 `<项目根>/.phprt`（如 `/www/blog/.phprt`），可用 `phprt.toml` 的
`local_internal_dir` 改名；它相对项目根。

```text
.phprt/downloads/
├── php/php-8.5.12.tar.xz
├── openssl/openssl-3.5.9.tar.gz
├── openssl/openssl-3.5.9.tar.gz.part          # 下载中的单流临时文件
├── openssl/openssl-3.5.9.tar.gz.part.0        # 分片临时文件
├── openssl/openssl-3.5.9.tar.gz.part.json     # 分片元数据
└── swoole/swoole-6.2.5.tgz
```

- 子目录名是项名，压缩包文件名保持 URL 最后一段不变。
- 缓存跨 PHP 系列共享；删除工具目录（默认 `.phprt`）即清空。
- 下载完成后才把 `.part` 改名为最终文件；中途退出不会留下“看起来完整”的包。
- `.part.json` 记录最终 URL、ETag、Last-Modified、总长和分片数。

### 8.4 候选 URL 与镜像

`<项目根>/phprt.toml` 控制 GitHub 镜像（同一个文件也配置工具目录）；
本机差异写到同目录的 `phprt.local.toml`（不进 Git），它只覆盖写出的键，
加载顺序见本手册 §项目配置：

```toml
# GitHub 直连失败后是否改用镜像下载：enable / disable
enable_github_proxy_download = "enable"

# 镜像前缀，按顺序尝试，只对 https://github.com/ 生效。
proxy_urls = [
    "https://gh-proxy.com/",
    "https://ghfast.top/",
    "https://ghproxy.net/",
    "https://gh.llkk.cc/",
]
```

```text
原始 URL
→ https://github.com/ 开头的地址追加镜像：
  https://gh-proxy.com/
  https://ghfast.top/
  https://ghproxy.net/
  https://gh.llkk.cc/
```

- 严格按顺序尝试；每个候选最多 2 次（GitHub 直连只试一次），失败才换下一个。
- **连接被对方重置（RST）时额外重试 3 次**，不计入上面的 2 次；仍然失败才换下一个候选。
  每次重试打印一行：`[deps] libcurl 8.23.0 连接被重置，重试（1/3）`
- GitHub 直连单独给 30 秒预算，并且只试一次，超时就换镜像，避免慢连接把整个任务拖住；
  `PHPRT_GITHUB_DIRECT_TIMEOUT` 可以改这个秒数。
- 镜像规则只作用于 `https://github.com/`；php.net、pecl.php.net 不重写。
  openssl.org 的地址会 301 到 GitHub，所以 catalog 直接写 GitHub 地址，见
  [../design/ADD-RECIPE.md](../design/ADD-RECIPE.md)。
- `enable_github_proxy_download = "disable"` 时只请求原始地址，不追加镜像。
- 镜像顺序：`PHPRT_GITHUB_MIRRORS`（空格分隔）非空时用它，空字符串关闭；否则用
  `proxy_urls`；项目根的 `phprt.toml` 和 `phprt.local.toml` 都不存在时 `proxy_urls` 用
  内置 4 个镜像。
- `enable_github_proxy_download` 只接受 `enable` / `disable`，写错直接报错。
- Go 模块代理不走这里的下载器：配置文件的 `goproxy_enable` / `goproxy` 只在构建时
  注入子进程的 `GOPROXY`，见 [PHP.md](PHP.md)。
- 站点并发按桶计算：GitHub 主站、codeload、raw、objects 和所有镜像共用一个 `github` 桶，
  避免直连失败后所有任务同时压到同一个镜像。

### 8.5 并发与续传

| 维度 | 默认 | 参数 |
| --- | --- | --- |
| 同时下载的文件数 | 10 | `--download-jobs` |
| 同一站点同时下载的文件数 | 2 | `--download-host-jobs` |
| 单个文件的分片数 | 4 | `--connections` |

- 文件长度 ≥ 8 MiB 且服务端支持 Range 时才分片；单分片最小 1 MiB。
- 服务端不支持 Range（返回 200）时自动降级为单流。
- 小于 8 MiB 的文件不做分片。
- `catalog update` 和用户命令里的主线补丁检查走同一个队列：补丁包按 install 的并发参数
  下载（默认 10 个文件 / 每站点 2 个），只下载判定为新补丁的条目；维护者加
  `--fill-sha256` 时才额外下载待回填的旧包。查询上游也按同样的 10 / 2 限制并发
  （按站点分桶，GitHub 主站和镜像共用一个桶）。

- 单流：接着 `.part` 的长度发 `Range: bytes=<已有>-`；服务端返回 200 时从头重下。
- 分片：每个分片单独一个 `.part.<n>`，已完成的字节保留；重新运行时只补缺失区间。
- 续传前比对 `.part.json` 里的 URL、ETag、Last-Modified、总长、分片数；
  任意一项变化就丢弃旧临时文件，整包重下。
- Ctrl-C 保留临时文件，光标恢复，退出码 130；下次运行继续。

### 8.6 校验、代理与超时

| 情况 | 行为 |
| --- | --- |
| 目标文件已存在，sha256 匹配 | 跳过，不联网 |
| 目标文件已存在，sha256 不匹配 | 删除后重下 |
| 没有 sha256，能探测到远端大小 | 大小一致就跳过，否则重下 |
| 没有 sha256，探测不到大小 | 按已存在处理并提示 |
| 下载完成，sha256 匹配 | `.part` 改名为最终文件 |
| 下载完成，sha256 不匹配 | 删除并重试一次，仍失败则报错 |
| `--offline` 且缓存里没有 | 报错，不联网 |

目前 catalog 里部分条目没有 sha256，这些只能做大小校验。

- 代理：`https_proxy` / `HTTPS_PROXY` / `http_proxy` / `HTTP_PROXY`，遵守 `NO_PROXY`。
- `--proxy URL` 覆盖环境变量，本次所有请求都走它。
- 连接超时 8s，单次读取 60s，单个请求总超时 `--timeout`（默认 900s）。
- 连续 60 秒平均速度低于 1 KB/s 时放弃当前候选，换下一个。
- 重定向手动跟随（最多 6 次），保证 Range 头不会被跳转丢掉。

### 8.7 下载参数与失败

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `--downloads` | 关 | 只下载，不解压、不写 state |
| `--download-jobs N` | 10 | 文件级并发 |
| `--download-host-jobs N` | 2 | 同一站点并发 |
| `--connections N` | 4 | 单文件分片数 |
| `--timeout N` | 900 | 单个请求总超时（秒） |
| `--proxy URL` | 无 | 覆盖环境里的代理 |
| `--offline` | 关 | 只用缓存，不联网 |
| `--ui auto\|plain\|progress` | auto | 进度显示方式 |

失败时先按文件列出原因，末尾汇总：

```text
下载失败 2 个（文件保留，下次运行可继续）:
  [deps] openssl 3.5.9
    https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz
    原因: 连接超时
    镜像: https://gh-proxy.com/https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz
  [component] swoole 6.2.5
    https://pecl.php.net/get/swoole-6.2.5.tgz
    原因: SHA256 不匹配（期望 ...，实际 ...）
```

镜像提示只对 GitHub 地址出现，方便手工下载。

| 情况 | 退出码 | state |
| --- | --- | --- |
| 全部成功或跳过 | 0 | 写入 |
| `--downloads` 成功 | 0 | 不写 |
| 任意一个失败 | 1 | 不写 |
| Ctrl-C | 130 | 不写，保留 `.part` |
| `--offline` 缺包 | 1 | 不写 |

<a id="extract"></a>
## 9. 解压

`install` / `update` 在下载阶段之后解压源码到构建目录（默认 `.phprt/build`，跟随
`local_internal_dir`）：工具在 `tools/src/<名字>/<补丁>/`，产品和组件在
`build-<安装目标>@<系列>/<名字>/<补丁>/`；依赖在各自的编译节点里、持有 dep 锁时按
`build-session` 解压到 `deps/src/<包名>/<stem>-<short8>-<opt8>/src/`，`build-session` 位于
工作区根 `deps/src/<包名>/<stem>-<short8>-<opt8>/build-session`。解压后的源码根是后面的
`phpize` / `./configure` / `make` 的工作目录。

### 9.1 触发方式与顺序

```bash
phprt install 8.5                    # 下载 → 解压 → 编译 → 写 state
phprt install php@8.5 --component swoole       # 组件和依赖一起下载、解压
phprt install 8.5 --downloads        # 只下载，不解压
phprt update --offline               # 用缓存下载，再解压
```

- 解压清单和下载清单是同一份：`php`、`dep`、非内置 ext（origin 推导为 pecl） 的 `ext`。
- builtin 扩展的源码在 PHP tarball 里，不单独解压。
- 产品、组件和工具的源码在下载后统一解压；依赖源码在编译阶段各自的 dep 锁内按
  会话判断是否需要解压，opt 条目完整时直接复用，不创建/修改工作区。
- `--downloads` 在下载结束后就停止，不进入解压、不创建依赖工作区或会话。
- 解压失败时命令退出 1，不写 state；依赖工作区和已下载源码保留，`build-session`
  记录 `extract = failed` 和失败步骤，下次重试重新准备源码根。

按 `plan` 打印的拓扑序遍历，串行解压：

```text
依赖库 → 静态扩展 → PHP → 共享扩展
```

实际顺序由依赖边决定，不额外排序；解压本身不依赖前一个目录，但日志顺序和构建顺序一致。
产品、组件和工具先统一解压；依赖解压与编译按节点穿插，确保同一个依赖的解压、构建和
opt 提交都在同一把 dep 锁生命周期内。

### 9.2 目录布局

```text
<root>/
└── .phprt/
    ├── downloads/php/php-8.5.12.tar.xz     # 压缩包缓存，按源码段分目录
    ├── downloads/zlib-ng/2.3.3.tar.gz      # 共用源码段只存一份
    └── build/                              # 默认构建目录，跟随 local_internal_dir
        ├── tools/                          # 工具根，跨产品共享
        │   ├── src/autoconf/autoconf-2.72/ # 工具源码
        │   └── autoconf-2.72/              # 工具安装前缀
        ├── goruntime/                      # Go 缓存（gocache = "local"）
        │   ├── gocache/
        │   ├── gomodcache/
        │   └── gopath/
        ├── deps/src/                       # 依赖工作区根，按 build_id + opt 根隔离
        │   ├── libcurl/curl-8.23.0-<short8>-<opt8>/
        │   │   ├── build-session
        │   │   └── src/
        │   ├── nghttp2/nghttp2-1.64.0-<short8>-<opt8>/build-session + src/
        │   ├── zlib/1.3.2-<short8>-<opt8>/...     # 上游 zlib
        │   └── zlib-ng-compat/2.3.3-<short8>-<opt8>/...  # provider 用具体包名
        ├── .locks/                         # product / dep 资源锁
        │   ├── product-php@8.5.lock
        │   └── dep-openssl-3.5.10-<short8>.lock
        └── build-php@8.5/                  # 产品系列构建根：只放产品和组件
            ├── php/php-8.5.12/             # unpack
            └── swoole/swoole-6.2.5/
```

- 产品构建根 = `build-<安装目标>@<系列>`；产品和组件放在这个根下，不同系列
  （`build-php@8.5` / `build-php@8.6`）互不共用。
- 依赖工作区按 `build_id` + opt 根隔离：`<构建目录>/deps/src/<包名>/<stem>-<short8>-<opt8>/`，
  源码解压到其中的 `src/`，`build-session` 在工作区根。`<opt8>` 是 opt 目录路径的 8 位
  短标识；安装目录（opt 目录）变化会使用新工作区并重新解压编译，不共用旧源码目录。
  不同编译器、镜像、命令或依赖输入得到不同 `build_id`，不共享源码和对象文件；同一
  `build_id` 的失败重试保留工作区做增量恢复，opt 条目完整时根本不进入工作区。
- 源码目录名 = 包名 / 压缩包去后缀的 stem + 短 id；provider 用具体包名（`zlib-ng-compat`）。
- 工具跨产品共享，源码在 `<构建目录>/tools/src/<名字>/<stem>`，安装根在
  `<构建目录>/tools/`。
- 下载缓存按源码段（`downloads/zlib-ng/`）：共用同一个源码段的包只下一份，各自解压。
  同一个 archive 只在清单里出现一次。
- 解压目录由 `local_build_dir` 决定，默认是 `<local_internal_dir>/build`（即 `.phprt/build/`）；
  删除它只会触发重新解压，不影响下载缓存。不要删整个 `.phprt`，安装树和 state 也在里面。
- 预编译工具例外，解压目标就是安装前缀 `<构建目录>/tools/<名字>-<版本>-<签名前 8 位>`，不再占一份
  `tools/src` 目录。

### 9.3 格式、原子解压与安全

| 后缀 | 解码 |
| --- | --- |
| `.tar.gz` / `.tgz` | gzip + tar |
| `.tar.xz` / `.txz` | xz + tar |
| `.tar.bz2` | bzip2 + tar |
| `.zip` | zip |
| `.deb` | ar 里取 `data.tar.gz` / `data.tar.xz` / `data.tar.bz2`，再按 tar 解包 |

都是纯 Rust 解码，不依赖系统的 `tar` / `xz` / `unzip` / `dpkg-deb` / `ar`。未知后缀直接报错并列出支持列表。

1. 产品、组件和工具：目标目录已有内容 → 跳过，输出 `✓ 已解压`；目标目录存在但为空 → 删掉重解。
2. 依赖：看工作区根部的 `build-session` 和源码根是否完整，不以“源码目录非空”判断。
   会话缺失/损坏或 `extract` 未成功、源码根缺失时清掉旧源码根重解；`rebuild = "fresh"`
   的依赖需要构建时删除整个工作区重新准备；解压前后由解压器更新会话的 `extract` 状态。
3. 解压先写到同级临时目录 `.<stem>.tmp-<pid>`。
4. 压缩包顶层只有一个目录时，把它提上来作为目标目录。
5. PECL 包是 `package.xml` + 单个源码目录，只把源码目录提上来，`package.xml` 丢弃；
   其他多条目布局按原样使用。
6. 全部成功后再改名为目标目录；失败只删临时目录，不会留下半份源码。
7. 开工前清理同一目标遗留的 `.<stem>.tmp-*`。

这样中断或失败都不会让“目录存在但源码不完整”被误判为已完成。

- tar：逐条 `Entry::unpack_in`；包含 `..` 的条目直接失败，父目录越界也会被拒绝。
- deb：校验 ar 头魔数/成员大小，只解 `data.tar.*` 成员，不执行包内脚本、不解 control；
  内层 tar 走同样的安全解包。
- zip：只用 `enclosed_name()`，拒绝绝对路径和 `..`；zip 内的符号链接直接报错。
- 保留 tar 里的权限位（`configure` 等脚本仍可执行）。
- 压缩包本身不重复校验；下载阶段已经做过 sha256 / 大小校验。

### 9.4 失败与退出码

| 情况 | 行为 |
| --- | --- |
| 源码包不在缓存 | 报错并提示先运行 `--downloads`（正常流程不会出现） |
| 不认识的压缩格式 | 退出 1 |
| 压缩包损坏 / 越界路径 | 退出 1，目标目录不产生 |
| 目标已存在且不是目录 | 退出 1 |
| Ctrl-C | 130，临时目录由下次运行清理 |

解压失败不写 state；已经完成的目录保留，下次直接从失败的那个继续。

<a id="build"></a>
## 10. 编译与安装

`install` / `update` 在解压之后按构建顺序编译源码，产物安装到
`.phprt/<安装目标>-<产品版本>/`（工具目录默认 `<项目根>/.phprt`，名字可由 `phprt.toml`
的 `local_internal_dir` 或 `--internal-dir` 改，可绝对或相对），最后按产品 profile
和选中的段条目做运行时整理和验证；全局模式（`--global --prefix <目录>`）直接装到
prefix，不生成项目入口。

PHP 选中 `cli` sapi 时还会生成项目入口 `myphp-<系列>`（非默认 Bundle 可用 `[sapi] entry` 换名，如 `php-zts-embed` 生成 `myphp-zts-<系列>`）；只选 `fpm` / `cgi` 时不生成。
`--downloads` 在下载阶段结束，不进入本阶段。

### 10.1 顺序

```text
tool（宿主不满足时） → dep → fold 组件（只贡献产品 configure 参数） → product
  → standalone 组件 → runtime（收库、rpath）
  → post_install（目录、文件、CA、ini）
  → verify
  → entry
  → 完成标记 `.phprt/<安装目标>-<版本>/.phprt-installed`
```

- 拓扑序由求解器决定。逐个构建时按这个顺序执行；分层并发时只要依赖完成就可以并发，
  产品独占，见 §10.3.1。
- fold 组件不单独执行命令。选中的 fold 组件把 recipe 的 `configure` 和 profile
  的 fold 模板交给产品的 `./configure`；没选中、或选中了 standalone 的 bundled
  组件使用产品 recipe `bundled_disable` 里的关闭参数。同一个组件只出现一组参数。
- standalone 组件在产品之后构建：PHP 需要 `php-config`、`phpize` 和产品源码里的组件目录；
  nginx dynamic 模块是 fold，不单独构建。
- 工具在下载前按节点解析：宿主满足就用宿主，否则才排一个 `tool:` 节点。需要构建的
  工具节点统一排在最前面；它们只进 `PATH`，不参与链接和运行时收库。宿主工具不产生节点。

完成标记是整条流水线（含产品校验和写入口）成功后的最后一步，用临时文件加改名
原子写入，内容是补丁号、方案指纹、解析出的版本指纹与当时的方案命令（组件、mode、
feature、依赖转授、版本线、绑定），以及每个组件在这棵树里留下的产物路径和 ini 指纹；
`resolution=` 只用于比较。字段格式见本手册 §状态文件，语义见本手册 §锁定与旧补丁。
中途失败不会留下标记，所以“目录在、标记不在”说明上次没装完。

### 10.2 每个节点

| 类型 | 工作目录 | 命令 |
| --- | --- | --- |
| tool | `.phprt/build/tools/src/<名字>/<补丁>`（跨产品共享） | recipe 的 configure + make，装到 `.phprt/build/tools/<名字>-<补丁>` |
| dep | `.phprt/build/deps/src/<包名>/<stem>-<short8>-<opt8>/src`（按 `build_id` 隔离，session 在工作区根） | recipe 的 configure + make；装到 `<opt>/<包名>-<版本>-<8 位 build_id>`，条目完整时直接复用 |
| provider dep | `.phprt/build/deps/src/<包名>/<stem>-<short8>-<opt8>/src` | 同上；源码缓存在 `downloads/<包名>/` |
| product | `.phprt/build/build-<安装目标>@<系列>/<产品>/<补丁>` | `./configure <全部参数>` + make |
| bundled standalone 组件 | `.phprt/build/build-<安装目标>@<系列>/<名字>/<安装目标>-<产品版本>` | 从产品源码的 `source_path` 拷贝 → 组件 `prepare` → profile 的 steps |
| external standalone 组件 | `.phprt/build/build-<安装目标>@<系列>/<名字>/<补丁>` | profile 的 steps |
| fold 组件 | 不单独建节点 | 只贡献源码路径和 configure 参数；external 组件的 `prepare` 在产品 `./configure` 之前于组件源码目录执行 |

工具前缀跨产品、跨项目共用（`local_build_dir` 指向共享目录时也一样），按已发布产物对待：
构建、Build Environment Strip 和写 `.phprt-installed` 都在工具锁
（`<build-dir>/.locks/tool-<名字>-<版本>.lock`）内、且只在本次实际构建时做一次；拿到锁后先复核
完成标记，已建好就复用。复用的工具不做 Strip、不改任何文件，另一个安装正在运行同一个工具时不会冲突。

表格里的路径相对项目根；本地默认构建目录是 `.phprt/build`（跟随 `local_internal_dir`），
全局模式是 `~/phprtbuild`。产品和组件放在 `<构建目录>/build-<安装目标>@<系列>/` 下，
不同产品系列互不共用；依赖和工具跨产品共享，分别在 `<构建目录>/deps/src/` 和
`<构建目录>/tools/` 下（工具源码在 `tools/src/`，安装前缀在 `tools/`）。
Go 的三个缓存目录在 `<构建目录>/goruntime/`（`gocache = "local"` 时）。

- PHP standalone 组件的 steps 是 `phpize` → `configure --with-php-config=... {flags}` →
  `make` → `make install`。
- 编进产品的 fold 组件不写登记文件；PHP 的 shared 组件写 `{tree}/etc/conf.d/<ini>`。
- 从 shared 切到 static 时，构建阶段会删掉该组件的旧 ini，避免重复加载。

### 10.3 构建环境

每个节点执行命令时注入以下变量：

| 变量 | 内容 |
| --- | --- |
| `CPPFLAGS` | 当前节点依赖闭包的 `-I<dep>/include` |
| `LDFLAGS` | 当前节点依赖闭包的 `-L<dep>/lib`，之后追加构建期 rpath（`-Wl,--disable-new-dtags -Wl,-rpath,<dep>/lib:<dep>/lib64:...`，见下） |
| `PKG_CONFIG_PATH` | 依赖的 `lib/pkgconfig` 和 `share/pkgconfig` |
| `PATH` | `{tree}/bin`、本节点解析到的 built 工具 `bin`，再接原有 PATH；产品和组件另有产品输入的 `bin`（`bin = True` 时），依赖没有 |
| `CFLAGS` / `CXXFLAGS` | `-O2`，再接 recipe / env，最后追加选中的 toolchain 档位参数 |
| `MAKEFLAGS` | `-j<parallel>`，默认 CPU 数 - 1（最少 1），见 `phprt.toml`；分层并发时执行期换成共享 jobserver 参数（§10.3.1） |
| `CMAKE_BUILD_PARALLEL_LEVEL` | 同上的并发数，给 `cmake --build` 用 |

上表是**环境变量路径**。节点走**编译器 wrapper** 时（默认，见 §10.3.2），`CPPFLAGS` 的依赖 `-I`、
`LDFLAGS` 的依赖 `-L` 和构建期 rpath、`CFLAGS` / `CXXFLAGS` / `LDFLAGS` 里的 LTO 参数和 `-fuse-ld=`
在执行前从这些变量里拿走，改由 wrapper 加在每一次编译器调用上；CMake 也不再追加
`-DCMAKE_*_LINKER_FLAGS` 里的 rpath。`PKG_CONFIG_PATH` 两条路径一样。签名用原样的节点环境算，
所以同一节点走哪条路径 build_id 都相同。

依赖前缀指向 opt 条目的真实前缀（`<opt>/<包名>-<版本>-<8 位 build_id>`）：static 变体里
只有 `.a`，shared 变体里只有 `.so`，pkg-config 读同一目录的 `.pc`。条目的
`build.json` 用 `{prefix}` / `{dep:名字}` 占位，不写死路径。

构建期运行时库位置通过 rpath 传下去，不设置 `LD_LIBRARY_PATH`：`LDFLAGS` 的 `-L`
列表之后追加 `-Wl,--disable-new-dtags -Wl,-rpath,<dep>/lib:<dep>/lib64:...`。目录按依赖
前缀传入顺序（每个前缀先 `lib` 后 `lib64`）去重，不含产品 profile 的
`runtime.lib_dir`；组件节点再并入产品依赖闭包的前缀。dep 节点在最前面加上自己的
`<prefix>/lib:<prefix>/lib64`：同包的库互相依赖（如 `libgio` → `libglib`、`libssl` →
`libcrypto`），opt 里任何一个 `.so` 清空 `LD_LIBRARY_PATH` 单独 `ldd`，同包和跨包的依赖
都解析到 opt，不会落到系统同名库。`build.json` 里这一段规范成 `{prefix}/lib:{prefix}/lib64`，
build_id 不随前缀位置变化；`product-local` 复制进 `lib_dir` 的库仍改写成 `$ORIGIN`。CMake flow 的 dep / product
把同一组 rpath 追加进 `CMAKE_EXE_LINKER_FLAGS` / `CMAKE_SHARED_LINKER_FLAGS` /
`CMAKE_MODULE_LINKER_FLAGS`（保留 recipe 原值）；不读环境 `LDFLAGS` 的 nginx 在
`--with-ld-opt` 里给每个 `-L` 补同目录 rpath。工具节点不注入 rpath。

“再接原有 PATH”只发生在执行时；宿主的 `CFLAGS` / `CXXFLAGS` 也在执行时前置到工具
生成的值前面，保证 toolchain 档位参数最后生效。宿主 `PATH` / `CPPFLAGS` / `LDFLAGS` /
`CFLAGS` / `CXXFLAGS` 不参与签名，所以换 shell、上 CI、`.bashrc` 里多一条路径都不会让
整棵树重编；反过来，改了这些值也不会自动触发重编，要重编用 `install --reinstall` 或删
`.phprt/build`。

`MAKEFLAGS` / `CMAKE_BUILD_PARALLEL_LEVEL` 同样只用于执行，不进签名。并行度只有一个
来源：`--parallel N`，或者 `phprt.toml` 的 `parallel`（CLI 优先，都没写用 CPU 数 - 1）。
逐个构建时 phprt 把它写成 `MAKEFLAGS` 和 `CMAKE_BUILD_PARALLEL_LEVEL` 传给子进程；分层并发时
`MAKEFLAGS` 换成共享 jobserver 的参数，并去掉 `CMAKE_BUILD_PARALLEL_LEVEL`，make / ninja 从
jobserver 拿令牌（见 §10.3.1）。
所以 shell 里 `export MAKEFLAGS=4` 不生效。`make -j1` 这类 recipe 里写死的参数仍然优先。

### 10.3.1 分层并发

`--parallel` 大于 1 且节点数不是 1 时，节点按依赖并发构建，不再逐个执行：

- 依赖边：工具等自己 `tools` 里的工具节点（如 xcaddy 等 go）；dep 等自己 `tools` 里的工具节点和 needs 里的 dep；产品等所有工具和 dep
  （fold 组件和产品是同一节点）；standalone / shared 组件等所有工具、产品，以及自己的
  dep needs 和组件依赖。
- 产品独占：别的节点都结束才开始，产品在跑时不启动别的节点。
- 启动次序：几个节点同时就绪时，「本节点耗时 + 后面最长链」长的先启动。耗时取上次这个
  安装目标实际构建的记录（`.phprt/<目标>-<系列>/node-times.tsv`，全局模式在安装前缀的
  `.phprt-node-times.tsv`），没有记录的节点按 10 秒算；第一次构建等于按构建顺序启动。
- 总并发：所有节点的 make / ninja 共用一个 jobserver 令牌池，同时运行的编译任务不超过
  `--parallel`；每个 make 仍是完整的 `-j`，不平分。池的形式和各 Build Flow 怎么接见下面「jobserver」。
- 档位按 `--parallel` 自动定，`--nodes` 只覆盖节点数：

  | `--parallel` | 同时构建的节点 | 同时在 make 的非产品节点 | configure 让核 |
  | --- | --- | --- | --- |
  | 2～4 | 2 | 1 | 否 |
  | 5～11 | 4 | 2 | 否 |
  | 12 及以上 | 8 | 3 | 是 |

  「同时在 make」只限 make / build 命令，configure、install 等不受限；等待的节点按上面的
  链长排队。「configure 让核」：configure / phpize 运行期间从 jobserver 扣 1 个令牌，make /
  build 降到 nice 10，单线程的 configure 不被几十个编译进程挤慢；核少时让出的比例太大，不开。
- 一个节点失败后不再启动新节点，等正在跑的结束后报第一个错误。
- `--parallel 1` 或 `--nodes 1` 时按构建顺序逐个构建，进度标题是
  「编译并安装（按构建顺序，N 个）」；分层并发时是「编译并安装（分层并发，同时最多 N 个
  节点，共 M 个）」。

**jobserver**：令牌池有两种形式，make 和 ninja 认的不一样（实测见
`tests/ci/history/20270101-jobserver-probe/`）：

| 池 | `MAKEFLAGS` | make 4.4+ | make ≤ 4.3 | ninja 1.13+ |
| --- | --- | --- | --- | --- |
| fifo | `-j --jobserver-auth=fifo:<路径>` | 认 | 报错退出 | 认 |
| 管道 | `-j --jobserver-fds=R,W --jobserver-auth=R,W` | 认 | 认 | 不认，打警告后按自己的默认并行度跑 |

- 用哪种：`packages/buildflow.toml` 的 `[jobserver] fifo_min_make = "4.4"`，宿主 `make --version` 不低于它
  用 fifo，否则用管道；只传一种，两种一起写时 make 4.3 或 ninja 总有一个接不上。只在分层并发时读 make 版本。
- fifo 文件在 `<build-dir>/jobserver/<哈希>.fifo`，哈希由进程号、时间和目录算，只属于这一次运行，结束时删掉。
  用 `--image` 时由容器里的 phprt 自己建。
- 各 Build Flow 怎么接写在 `buildflow.toml` 的 `[flow.<名>.jobserver]`：

  | Build Flow | 编译由谁执行 | fifo 池 | 管道池 |
  | --- | --- | --- | --- |
  | autoconf | make | 接 | 接 |
  | cmake（Unix Makefiles） | make | 接 | 接 |
  | meson | ninja ≥ 1.13 | 接 | 份额 |
  | meson | ninja < 1.13 | 份额 | 份额 |
  | script | 以 `make` 开头的命令 | 接 | 接 |

- 份额：编译工具接不上当前池时，phprt 不给它传池参数，在它进编译闸门后先替它从池里拿 `份额 - 1` 个令牌，
  命令结束再还回，并给编译命令追加 `fallback_arg`（meson 是 `-j{share}`）。份额 = `parallel / 同时在 make 的
  节点数`（最少 1）；`--parallel 23` 时是 7。ninja 版本取节点解析到的那个，recipe 没写版本约束时查一次
  `ninja --version`。
- meson 的 `meson compile` 算编译步骤（和 `cmake --build` 一样），进「同时在 make」的限制。
- 管道池下 make 里再调 ninja（script 的 Makefile 调 ninja 这类）管不住：phprt 只看到外层的 make。


宿主构建时，`PHPRT_SCCACHE=1` 会把每个节点的 `CC` / `CXX` 在执行期换成
`sccache gcc` / `sccache g++`：已有值就包一层，dep / tool 节点本来没有就补上；
`g++` 不在 PATH 时不补 `CXX`，已经包过 sccache 的值不再套一层。这层包装不进签名，
也不参与编译器探测；`PHPRT_IN_CONTAINER=1` 的实例构建不生效。设了开关但 PATH 里找不到
`sccache` 会直接报错。

产品 profile 的 `env` 再追加产品专用变量（PHP 的 `CC` / `CXX`）。`{build_root}` 展开成
`--build-dir` 的绝对路径，`{input:NAME}` 展开成产品输入的值（如 FrankenPHP 的
`{input:php_path}`）；两者也支持 make 命令和 rpath 模板。`{tool:NAME}` 只在当前节点的
`tools` 含该工具、且工具解析到 built 版本时展开成 `.phprt/build/tools/<名字>-<版本>-<签名前 8 位>`；
宿主提供时跳过这个 env 项。`{go_cache}` 展开成 `<构建目录>/goruntime`，按 `gocache`
策略决定是否生成该 env 项。fold 组件的 `env` 合并进产品节点。

选中的 toolchain 档位把 `cflags` / `cxxflags` 追加进产品、依赖、组件节点的
`CFLAGS` / `CXXFLAGS`；不作用于 tool 节点。工具节点只带 `{tool}` 依赖的 `bin`，不带
产品树和 `PKG_CONFIG_PATH`。

构建阶段使用绝对路径；`plan` 的输出仍然用相对项目根的路径。`--root` 默认是 `.`，
解析出的工具前缀和 `{tool:NAME}` 在注入子进程环境前会换成绝对路径：子进程的工作目录
是解压目录，相对前缀在那里找不到。

state 里有 `build`（OCI 实例）时，上面这些命令在实例里执行：变量、顺序、签名和路径
规则都不变，源码和安装树用宿主绝对路径挂进实例。见 [OCI.md](OCI.md) §6。

### 10.3.2 编译器 wrapper

phprt 把依赖的 `-I` / `-L` / rpath、LTO 参数和 `-fuse-ld=` 交给编译器有两条路径，都是正式能力：

- **wrapper**：`CC` / `CXX`（CMake 另有 `-DCMAKE_{C,CXX}_COMPILER`）指向 phprt 自己，phprt 在每一次编译器
  调用上加参数，再执行真实编译器。构建脚本丢掉、覆盖 `CPPFLAGS` / `LDFLAGS` 都影响不到。
  顺序：依赖的 `-I` → 链接时依赖的 `-L` → 原命令行 → 链接时 `-Wl,--disable-new-dtags -Wl,-rpath,…`
  → LTO 参数 → 链接时链接参数；原命令行里的 `-I` / `-L` 不重排。用 sccache 时 sccache 在 wrapper 里面。
- **环境变量**：§10.3 的表。

每个节点单独推导：

| 来源 | 写法 | 作用 |
| --- | --- | --- |
| Platform Bundle | `[toolchain.ccwrap]` `enabled = true/false` | 依赖库的默认；不写是开 |
| Product / Series Bundle | `[product_build.ccwrap]` `enabled = true/false` | 产品和组件的默认；不写是开，不读 Platform 的值 |
| recipe | `ccwrap = "required"` / `"forbidden"` | 这个包只能 / 不能走 wrapper；推翻默认时输出 `注意: …` |

- 工具节点、预编译包始终走环境变量。
- meson 节点走 wrapper 时用带补丁的 meson（meson install 不改写 rpath），走环境变量时用原版 meson；
  同一次构建里按节点各用各的。meson dep 安装提交 opt 前会清理 RPATH / RUNPATH 里指向**不存在
  目录**的绝对路径项（`$ORIGIN` 等相对项和存在的路径保留，重复项不去重）；清理记录写进该 dep
  的构建日志。
- fold 进产品的组件和产品一起推导，一个 `required`、一个 `forbidden` 时报错。
- 没有命令行参数。`plan` 每个节点输出 `ccwrap     wrapper` / `env`（JSON 字段 `ccwrap`）。
- 完整规则见 [CONTRACT.md](../design/CONTRACT.md)「编译器 wrapper 策略」。

**调用日志和泄漏审计**：走 wrapper 的节点每次编译器调用都写进批次目录（§10.5.1）：

| 文件 | 内容 |
| --- | --- |
| `ccwrap.log` | 一次调用一行，制表符分隔：节点、编译器名、工作目录、原命令行、`=> ` 实际执行的命令 |
| `ccwrap-leak.log` | 原命令行里 `-I` / `-isystem` / `-L` 指向 opt、构建目录、安装树、下载目录以外的绝对路径时记一行：节点、参数、工作目录；编译器自己的默认 include / library 搜索目录和 Go 的 `$TMPDIR/go-build<数字>/` 临时目录不算泄漏 |

- 只记录，不影响构建。例：net-snmp 不加 `--without-nl` 时 configure 会探到宿主
  `/usr/include/libnl3`，泄漏日志里每次编译一行登记。
- 默认目录由 phprt 探测编译器的 `-print-search-dirs` 和 `-E -Wp,-v`（按实际使用的 C / C++
  编译器，规范化后精确匹配）；libtool 带出的 `-L/usr/lib`、gcc 默认库目录不记，
  `/usr/local`、`/home`、其他 `/usr/...` 目录仍记。Go cgo 的 `/tmp/go-build…` 也忽略。
- 走环境变量的节点不经过 wrapper，不记录。
- `phprt.toml` 的 `ccwrap_audit = false` 关闭两份日志。

### 10.4 跳过与重编

每个工作目录写 `.phprt-sig`，内容包含：

- 节点 id、版本、源码 `url` / `sha256`、挂载策略；
- 包名和槽名不同时，`package=<包名>` 进签名；
- 本节点实际使用的工具：宿主写 `tool=NAME provider=host`，built 写
  `tool=NAME provider=store:<版本> sig=<tool-sig>`；
- 构建环境：OCI 实例写 `build=oci:<digest>`，宿主不写这一行；
- configure 程序和全部参数；
- 组件 `prepare` / profile mode 的 steps / make 命令（按声明顺序）；
- 注入的环境变量（只算工具生成的部分；`MAKEFLAGS` / `CMAKE_BUILD_PARALLEL_LEVEL`
  不算，`PHPRT_SCCACHE` 的包装也不算）；
- 预期的产物路径；
- `copy_from` 源码目录的内容指纹（相对路径 + 内容 hash，软链记目标）；
- 依赖闭包里每个 dep 的名字、版本和它的构建签名。

工具的签名 `tool-sig` 是单独一份：节点 id、版本、url / sha256、实际编译器的
`cc + 版本 + triple`、configure / make 程序与参数、编译相关环境白名单，以及依赖工具的
签名。`PATH` / `PKG_CONFIG_PATH` / `MAKEFLAGS` /
`CMAKE_BUILD_PARALLEL_LEVEL` 和宿主执行时追加的值不进 `tool-sig`。工具签名变化只重编
实际使用它的节点；工具不是版本解析的一部分，不进 `resolution=` 和方案指纹。

依赖签名只按实际依赖闭包（`needs` / 已启用 feature 的 `needs`）计算，不把整个
Registry 的 recipe 塞进签名；未选中的 feature 不进签名。签名不含时间戳、临时目录和
随机数。

- **构建环境变化后首次会全部重编**：构建期 rpath 写进 `LDFLAGS`，`LDFLAGS` 进签名，
  所有非工具节点的签名和 dep `build_id` 都会变；升级后第一次 `install` 会重建全部 dep
  和产品，不保留旧缓存兼容。构建环境不再包含 `LD_LIBRARY_PATH`；宿主环境自己设置的
  值仍按原样继承，phprt 不写也不清除。

签名一致且产物齐全时跳过。非 dep 节点签名变化时不再执行 recipe 清理命令：删除该
节点的源码/构建工作目录并重新准备源码（有源码包的从下载缓存重新解压，bundled 组件
从产品源码重新拷贝，无源码包的建空目录），再重新 configure / make，成功后写新的
`.phprt-sig`。产品安装树保留；普通工具保留安装前缀，预编译工具和无源码包工具的
工作目录本身就是工具自己的安装前缀，会随工作目录一起重新准备。源码目录在
`.phprt/build/`，删除它即可强制重新开始。

依赖工作区按 `build_id` + opt 根隔离：`<构建目录>/deps/src/<包名>/<stem>-<short8>-<opt8>/`，
源码根是其中的 `src/`，工作区根放 `build-session`。不同 `build_id` 或不同 opt 目录的
工作区互不共享；opt 条目
完整时直接复用，不进入工作区、不下载、不修改会话和日志。

同一 `build_id` 的失败或中断重试保留工作区，不重新解压已成功解压的源码：只清理该
`build_id` 尚未提交的 opt 前缀残留，然后按会话恢复执行。显式
configure 步骤记录成功且生成结果仍在（autoconf 的 `Makefile`、CMake 的 `CMakeCache.txt`）
时跳过 configure；其余 build/install 命令重新执行，由 Make / CMake / Ninja 做增量判断。
不承诺一定不重新编译。会话缺失/损坏或源码根缺失时删除旧工作区重新准备；完整
`build_id` 不一致时报错不覆盖。`rebuild = "fresh"` 的依赖需要构建时仍会删除旧工作区重解压。

依赖不再以 `.phprt-sig` 作为跳过依据；跳过和恢复由 opt 完整性和 `build-session`
决定（产品、组件、工具仍用 `.phprt-sig`，签名变化时删除工作目录重新准备源码）。

并发锁按资源划分，锁文件都在 `<构建目录>/.locks/`：

- `product-<安装目标>@<系列>.lock`：保护该产品的构建树、安装树、备份、marker 和 state；
  不同产品可以并行，同一产品同一系列串行。
- `dep-<包名>-<版本>-<short8>.lock`：保护该依赖的工作区、`build-session`、解压、构建
  和 opt 条目提交；同一进程一次只持有一把 dep 锁。两个产品同时需要同一个依赖时，
  先拿到的进程构建并提交，后到的进程等待后重新检查并直接复用；前者失败或中断则按会话
  恢复。等待时只打印锁文件路径（`等待锁：<path>`），锁基于操作系统文件锁，进程退出、
  崩溃或被 kill 时内核自动释放，残留锁文件不影响下一次获取。

共享同一个 opt 条目的并发构建要求使用同一个 build-dir。工具仍是跨产品共享的单一
源码树，见 [../design/TOOLS.md](../design/TOOLS.md)。

### 10.5 日志与失败

- 每个节点一份日志：`<build-dir>/logs/<批次目录>/<kind>-<name>-<version>.log`；依赖日志额外带
  `-<short8>`（`dep-<name>-<version>[-variant]-<short8>.log`），同一 `build_id` 的
  重试追加写入并写分隔头（时间、依赖、`build_id`、状态），不覆盖失败日志。非默认安装
  目标的产品 / 组件日志在文件名中使用安装目标（如 `product-demo-minimal-1.0.0.log`），
  默认目标保持旧命名（如 `product-php-8.5.12.log`）。
- 命令失败时打印日志末尾 40 行，退出 1，不写 state。
- 已经完成的节点、依赖工作区、已解压的源码和已安装的树都会保留，重跑时按会话/签名恢复。

### 10.5.1 批次日志：一个任务一个目录

install / build / update / add / remove 每次运行都开一个批次，这次运行的日志全部写进
`<build-dir>/logs/<目录名>/`。`build-dir` 按 `phprt.toml` 的 `local_build_dir`
（全局模式 `global_build_dir`）和 `--build-dir` 确定，默认 `.phprt/build`；
环境变量 `PHPRT_LOG_ROOT` 可覆盖这个根目录。

| 文件 | 内容 |
| --- | --- |
| `console.log` | 本次 stdout / stderr 的 tee（子进程的输出也经过它）：plan 输出、下载进度、`日志: …` 提示、错误信息 |
| `<kind>-<名字>-<版本>[-<变体>][-<short8>].log` | 各节点的构建日志，文件名规则同上一节，只是换了目录 |
| `batch.json` | 任务名、命令行、pid、开始 / 结束时间、退出码；状态 `running` / `ok` / `failed`，进程被 kill 时停在 `running` |
| `steps.tsv` | 每条构建命令一行：`node`（节点）、`step`（configure / make / install 等）、`start_s`（相对本次编译开始的秒数）、`wall_s`、`user_s`、`sys_s`（整棵子进程树的 CPU 时间）、`max_rss_mb`（子进程树里最大的单进程常驻内存）、`exit`；`(user_s + sys_s) ÷ wall_s` 是这一步平均用了几个核 |
| `ccwrap.log` / `ccwrap-leak.log` | 编译器 wrapper 的调用日志和泄漏审计（§10.3.2）；只记走 wrapper 的节点，`ccwrap_audit = false` 时不写 |
| `system.tsv` | 编译期间每秒一行：`time_s`、`cpu_busy_pct`（整机 CPU 忙碌率）、`mem_used_mb`（MemTotal - MemAvailable）、`nodes_running`（在跑的节点数）；用 `--image` 构建时不写这个文件（构建在容器里跑，容器看到的 `/proc` 不是宿主的） |

- 目录名：传 `--log-batch <名字>` 时就是 `<名字>`，任务名也是它，一个任务多次运行
  （先 `add` 再 `install`）用同一个名字就写进同一个目录；不传时目录名是
  `<命令行哈希前 8 位>-<YYYYmmdd-HHMMSS>`，任务名是命令行本身。
- 传了 `--log-batch` 后任何子命令都开批次（包括 `plan`）；不传时只有上面五个命令开。
- tee 会把 stderr 换成管道，`--ui auto` 下进度条退化为逐行输出；调用方（agent、脚本）
  照常从自己的 stdout / stderr 拿到全部输出。
- 依赖日志仍然追加写并带分隔头；产品 / 组件 / 工具日志每次运行覆盖。
- `steps.tsv` / `system.tsv` 是制表符分隔的文本，第一行是表头；同一批次多次运行时追加。
  只有实际执行的命令才记，复用和「已构建」跳过的节点不出现。
- 用 `--image` 时容器里的 phprt 把构建日志写进宿主开的同一个目录，`console.log` 由宿主
  记录，见 [OCI.md](OCI.md)。

在浏览器里看（在线 tail）：

```bash
cargo build --release -p phprt-logview
./target/release/phprt-logview                         # 按当前目录的 phprt.toml 找 <build-dir>/logs
./target/release/phprt-logview --root /www/blog        # 项目在别的目录
./target/release/phprt-logview --listen 0.0.0.0:8099   # 从其它机器（如 Tailscale）访问
./target/release/phprt-logview --dir /tmp/logs         # 直接指定日志根目录
```

页面是一个地址：左侧是任务列表（新的在前，运行中有标记，显示任务名、命令行、起止时间和
退出码），点一个任务显示它的日志文件列表（`console.log` 排最前，正在增长的文件有标记），
再点一个文件在线 tail。浏览器一次只保留文件末尾约 100 KB：「跟随」开着时自动滚到末尾；
滚到顶再往前的 100 KB 向服务端读，超出窗口的部分丢掉；暂停跟随后滚到底会接着往后翻。

### 10.6 运行时整理

所有构建完成后，按 `dependency_layout` 和产品 profile 处理：

1. `product-local`（默认）：
   - `runtime.lib_dir` 非空时，把运行时依赖（`needs` / 已启用 feature 的 `needs`
     闭包，不含 `tools`）复制到 `{tree}/<runtime.lib_dir>`。
   - 共享依赖按 `BuildType.shared.artifacts` 取文件，沿软链解析到真实文件，并补齐
     同目录里指向这些真实文件的 SONAME 软链；没有声明产物时才回退扫 `lib` / `lib64`。
   - `runtime.self_managed` 列出的依赖槽不复制，由产品自己装进产品树目录。
   - `--runtime-lib` 的闭包固定用 shared 变体，也复制到这里，供产品进程按库名
     `dlopen`（如 PHP FFI 写 `"libvips.so.42"`），见 §4.10。
   - 用 `patchelf --force-rpath` 给复制进来的真实文件写 `$ORIGIN`，给入口产物自动写
     `$ORIGIN/<到 lib_dir 的相对路径>`（PHP `bin/*`、`lib/*.so`、扩展 `.so` 和 nginx
     `sbin/nginx` / `modules/*.so` 都是同一条规则）。profile 的 `runtime.rpath` 只写
     产品自己的额外路径（如 GreatSQL 的 `lib/private`、FrankenPHP 的 `{input:php_path}`）。
2. `shared-opt`：不复制，`lib_dir` 存在时删除；入口产物在链接期追加
   `-Wl,--disable-new-dtags -Wl,-rpath,<dep>/lib`（CMake 走 `CMAKE_*_LINKER_FLAGS`，
   其余走 `LDFLAGS`）。构建系统忽略链接参数时，安装期用 `patchelf --force-rpath` 补。
   `--runtime-lib` 的闭包不参与链接，安装期把它们的 `<dep>/lib` 追加到产品入口
   产物（PHP 的 `bin/*` 等）`DT_RPATH` 末尾，组件自己的 `.so` 不加。

   patchelf 是 phprt 安装阶段自己使用的工具，不由 package 声明，写在
   `packages/install-tools.toml`（字段同 `tool(...)`：`name` / `min` / `max` / `probe`）。
   它只挂在产品节点上，解析规则和其他工具相同：宿主满足时用宿主 PATH 里的 `patchelf`，
   否则用 `.phprt/build/tools/patchelf-<版本>/bin/patchelf`（从 `packages/tools/patchelf`
   自建，自建需要 g++，见下文"依赖和工具的编译器要求"）。
3. 安装后审计（默认开启）：读入口产物的真实 `DT_NEEDED`，和声明闭包双向对照；
   清空 `LD_LIBRARY_PATH` 跑 `ldd`，要求非系统依赖都解析到 `lib/phprt`（product-local）
   或 opt 前缀（shared-opt）。解析失败或落到系统目录时报错；声明闭包与 `DT_NEEDED`
   漂移时告警（组件可用 `runtime_ignore` 按版本线声明例外）。`--runtime-lib`
   闭包里的库本身也跑一遍 `ldd`，要求同样解析到预期目录。
4. 按 profile 的 `post_install` 执行动作：`ensure_dir` / `write_file` /
   `copy_ca_bundle` / `write_component_ini`。PHP 的 `php.ini`、`00-ssl.ini`、CA 和
   shared 组件 ini 都在这里生成；动作内容见 [../design/PRODUCT.md](../design/PRODUCT.md)。
   产品声明了段时，再按声明顺序执行选中条目的 `post_install`。
5. 运行校验：产品没有段时用 profile 的 `verify`；有段时逐个运行选中条目的
   `verify` / `verify_modules`。
6. 写入入口：产品没有段时按 profile 的 `entry` / `entry_template`；有段时取选中条目
   里声明了 `entry` 的那一个，多个同时声明则报错。Product Bundle 的 `[sapi] entry`
   可覆盖入口名，例如 `php-zts-embed` 写 `myphp-zts-<系列>`。PHP 的 `cli` 条目默认写
   `myphp-<系列>`，项目里只有一个 PHP 系列时再写 `myphp`；只选 `fpm` 时不生成项目
   入口。nginx 不生成入口。

`myphp-<系列>` 会设置 `PHPRC`、`PHP_INI_SCAN_DIR`、`SSL_CERT_FILE`、`PATH` 和
`extension_dir`，所以整棵树搬走后仍能用；入口里写死安装树目录，不需要 `.phprt/current`。

### 10.7 构建工具

工具清单来自 recipe，不写死在 Rust：

| 来源 | 内容 |
| --- | --- |
| 产品 profile 的 `tools` | 产品和组件的基线，可带版本区间，如 `tool("make", min = "4.0")` |
| dep / component / tool 的 `tools` | 该节点自己的构建期工具，如 cmake、nasm、autoconf |
| `dep()` 注入的依赖基线 | 每个依赖固定带 `make` / `ar` / `ranlib` / `sh`，与产品无关 |
| feature 的 `requires.commands` | 选中 feature 时检查的宿主机命令（只做选择阶段门禁） |
| feature 的 `requires.platform` | 选中或默认启用 feature 时检查原生平台；不可用时按来源 warning / error |
| feature 的 `requires.thread_safety` | 组件 feature 要求父产品线程模型匹配（如 `zts`）；不匹配时选择阶段报错 |
| `packages/tools/*/` | 可从源码构建的工具；`source.toml` 里每条线都是可选版本 |

解析按节点进行：同名要求取交集（`min` 取大、`max` 取小），宿主优先，其次复用
`.phprt/build/tools`，最后从 catalog 取满足区间的最高版本构建。同名工具允许多版本并存，
按 `(name, version)` 去重。依赖节点不继承产品 profile 的 `tools`：`dep()` 只注入
`make` / `ar` / `ranlib` / `sh` 基线，其余由 dep recipe 自己声明。所以同一个依赖在
不同产品下算出的 `build_id` 相同，能直接复用已经建好的 opt 条目。工具节点同样只用自己的
`tools`，否则无法跨产品共享。

gcc / g++ 不在这里：它们是 toolchain，只探测、不下载；`tools` 里写编译器名会在加载时
报错，见 [../design/TOOLS.md](../design/TOOLS.md) §4。

解析在下载源码之前执行；`--downloads` 只把本次解析到、需要构建的工具源码加进下载，
不检查、不构建。

宿主缺命令时，`install` / `add` / `remove` 在下载源码之前一次列出本次方案缺的全部命令，
并按发行版给出安装命令：

```text
error: 宿主缺少构建命令：gcc g++ cmake make m4
这些命令 catalog 里没有可用的源码 recipe，phprt 不会自己编译；由系统包提供。
Fedora Linux 43（dnf）上执行：
  sudo dnf install gcc gcc-c++ cmake make m4
```

只提示，不执行；包名映射和发行版识别规则见本手册 §宿主缺命令。用构建镜像时，这段
检查在实例里做，缺的工具按同一份映射直接装进实例，见 [OCI.md](OCI.md) §6.1。

gd 的图片依赖靠 pkg-config 定位：PHP 8.5 的 `ext/gd/config.m4` 用
`PKG_CHECK_MODULES` 查找 `libpng` / `libjpeg` / `libwebp` / `libavif` / `freetype2`，
`zlib` 由 `PHP_SETUP_ZLIB` 要求 `>= 1.2.11`。v3 的 `PKG_CONFIG_PATH` 会按当前节点
依赖闭包自动加上各 dep 的 `lib/pkgconfig` 和 `share/pkgconfig`。

<a id="host-commands"></a>
## 11. 宿主缺命令

宿主缺少构建命令时，phprt 把本次方案缺的命令收齐，按发行版拼成一条可以直接复制的
安装命令。只提示，不执行：不跑 `sudo`、不装包、不改 PATH。

### 11.1 边界

- **覆盖“命令不存在”和“命令在但检查不过”。** 后者指工具的 `feature_check` 失败
  （如 Debian/Fedora 的 `perl` 缺 `FindBin`）。失败处理由工具 recipe 的 `on_fail`
  决定：`need_packages` 和缺命令一样进安装提示，`error_msg` 只打印、不进命令。
  `need_packages` 可以带一句 `reason`，这句话会打在安装命令前面。
- **版本不满足、catalog 里没有可用版本、约束交集为空**仍按原错误报，不拼进安装命令：
  装包不一定能解决，拼进去反而会误导。
- **不推导库依赖。** 缺 `pkg-config` 是命令问题；缺 `libpng` 是依赖库问题，走 dep 解析。
- **只覆盖本次方案用到的命令。** `cmake` 只在选了用 cmake 的依赖时出现。
- **Linker 的可执行文件也走这张报告。** 解析成具名 Linker、且整条候选链都不可用时，
  把各候选的探测命令（`ld.bfd` / `mold` / `ld.lld`）并入缺命令；`system` 不探测、不出现。
  计划模式只提示，安装模式报错（容器里先装包再解析一次）。

### 11.2 包名映射

包名映射是数据，在 `packages/images.toml` 的 `[package_maps.apt]` /
`[package_maps.dnf]`：发行版改包名、拆包、EOL 都只改这里，不用重新编译 phprt。这张表
和构建镜像实例里的自动装包共用一份，见 [OCI.md](OCI.md) §6.1。

```toml
[package_maps.dnf]
gcc        = "gcc"
"g++"      = "gcc-c++"
make       = "make"
pkg-config = "pkgconf"
patchelf   = "patchelf"
perl       = "perl"
m4         = "m4"
cmake      = "cmake"
nasm       = "nasm"
autoconf   = "autoconf"
```

- **键是命令名，不是声明名。** `toolchain` 的 `gxx` 归一成实际 CXX 命令名（`$CXX`，
  缺省 `g++`）；`CC` / `CXX` 可以指向 clang，所以 clang 也有条目。
- **未映射 = 不安装。** 不拼进安装命令，单列一行让用户自己确认包名。
- `package_maps` 下只允许 `apt` / `dnf` 两张表；其它表名报错，不做通用抽象。
  某张表可以不写，缺的表按全部未映射处理。
- 文件不存在时映射为空，行为等同“全部未映射”，不报错。

### 11.3 包管理器识别

| 来源 | 匹配 | pm |
| --- | --- | --- |
| `/etc/os-release` 的 `ID` / `ID_LIKE` | `debian` `ubuntu` `linuxmint` `pop` `raspbian` | `apt` |
| 同上 | `fedora` `rhel` `centos` `rocky` `almalinux` `ol` | `dnf` |
| PATH | 有 `apt-get` | `apt` |
| PATH | 有 `dnf` | `dnf` |
| 都不匹配 | | 未知 |

先读 `/etc/os-release`，没有就读 `/usr/lib/os-release`；`ID` 和 `ID_LIKE` 都按空格拆开
逐个匹配，大小写不敏感，去掉引号再比较。os-release 得不出结论时才看 PATH；两处都不
匹配就是未知。未知时不猜：只列命令名，不给安装命令。文本里显示的名字用 `NAME` +
`VERSION_ID`（`Fedora Linux 43`）。

### 11.4 收集与判定

| 分类 | 判定 | 进安装命令 | 例子 |
| --- | --- | --- | --- |
| 缺命令，只能装包 | 命令不在 PATH，catalog 里没有这个工具的 recipe | 是 | `make`、`cmake`、`m4` |
| 缺命令，可以自建 | 命令不在 PATH，catalog 有满足区间的 recipe | 否，直接构建 | `autoconf`、`patchelf` |
| 命令在但检查不过，能装包 | 命令在、版本也满足，但 `feature_check` 失败，`on_fail = need_packages` | 是 | `perl` 缺 `FindBin` |
| 命令在但检查不过，装包无用 | 同上，`on_fail = error_msg` | 否，直接打印 | 自编 perl 缺模块 |
| 版本不满足 | 命令在，版本不在区间，catalog 也没有可用版本 | 否，单独列 | `make 3.8 < 4.0` |
| 数据问题 | catalog 最高版本不满足区间、约束交集为空 | 否，保持原错误 | `catalog 里 autoconf 最高 2.72，不满足 >= 9.0` |

收集时机：

```text
tools::resolve(..., lenient: true)   # 不在第一个失败处返回
toolchain::check(...)                # 缺命令返回 missing；档位不匹配仍是错误
汇总：Missing（进安装命令）+ Blocked（原错误）
install / add / remove               # 有 Missing 或 Blocked 就返回聚合错误
plan                                 # 不返回错误，把结果放进 Sim
```

- 收集范围 = 解析过程中每个节点实际的要求（非工具节点：`profile.tools` + 节点 `tools`；
  工具节点：它自己的 `tools`），加上 `toolchain` 的 `gcc` / `gxx`。同名去重。
- 顺序：`gcc` / `gxx` 的实际命令名在前（按 `toolchain` 声明顺序），其余按字典序。
- 聚合只在解析阶段做；构建中途缺命令仍是原来的失败，那时环境不该再变。

feature 的 `requires.commands` 在选择阶段单独检查命令，发生在解析之前，不进同一次聚合：

```text
error: dep:jpeg 的 feature simd 需要命令 nasm
Fedora Linux 43（dnf）上执行：
  sudo dnf install nasm
```

`--downloads` 只取源码，不检查环境，不输出提示。`plan` 的 toolchain 档位不匹配仍然报错，
不降级成提示。

### 11.5 输出

`install` / `add` / `remove` 收集完再失败，一次给全：

```text
error: 宿主缺少构建命令：gcc g++ cmake make m4
这些命令 catalog 里没有可用的源码 recipe，phprt 不会自己编译；由系统包提供。
Fedora Linux 43（dnf）上执行：
  sudo dnf install gcc gcc-c++ cmake make m4
```

工具 recipe 写了 `reason` 时，在“由系统包提供”那行后面多打一句：

```text
error: 宿主缺少构建命令：perl
这些命令 catalog 里没有可用的源码 recipe，phprt 不会自己编译；由系统包提供。
  perl：当前 perl 模块不全，需要安装完整的 perl 包
Fedora Linux 43（dnf）上执行：
  sudo dnf install perl
```

有未映射的名字时追加一行 `未映射：foo（请自行确认包名）`。同时有“版本不满足”时，
安装命令在前，不能靠装包解决的项在后：

```text
error: 宿主缺少构建命令：gcc g++ make
这些命令 catalog 里没有可用的源码 recipe，phprt 不会自己编译；由系统包提供。
Fedora Linux 43（dnf）上执行：
  sudo dnf install gcc gcc-c++ make
另有 1 项不能靠装包解决：
  cmake 3.10 不满足 >= 3.20，catalog 也没有可用版本
```

识别不出包管理器时不给命令：

```text
error: 宿主缺少构建命令：gcc g++ make
这些命令 catalog 里没有可用的源码 recipe，phprt 不会自己编译；由系统包提供。
未识别发行版，请用本机包管理器安装以上命令。
```

退出码仍是 1。

`plan` 不失败，在 `tools` 段之后、`build order` 之前加一段，只在非空时输出：

```text
host commands
  missing   gcc g++ cmake make m4
  install   sudo dnf install gcc gcc-c++ cmake make m4
```

有 `reason` 时在 `missing` 后面每个命令一行 `reason`；未知 pm 时 `install` 写
`未识别发行版，请用本机包管理器安装`；有未映射项时多一行
`unmapped  foo bar（请自行确认包名）`。`toolchain` 段缺命令时显示 `gcc (缺少)`。

`plan --json` 的 `host_commands` 在没有缺失项时为 `null`：

```json
"host_commands": {
  "pm": "dnf",
  "missing": ["gcc", "g++", "cmake", "make", "m4"],
  "reasons": {},
  "unmapped": [],
  "install": "sudo dnf install gcc gcc-c++ cmake make m4"
}
```

未知 pm 时 `"pm": ""`、`"install": ""`；`toolchain` 段加 `"missing": [...]`，为空数组
表示编译器齐全。

<a id="catalog"></a>
## 12. catalog 更新

### 12.1 用户命令的主线补丁检查

`install` / `update` / `add` / `remove` 在本次会下载或编译时，先询问是否检查上游主线
补丁；`y` 只更新本次闭包用到的组件主线，写回 `packages/**/source.toml` 后重新算方案。
`n`、`--offline`、`--lock` 或非交互环境用本地数据。当前 Bundle 用 `pin` 固定的依赖和
外部组件不进入本次补丁检查清单：不查询、不写回 `source.toml`，安装继续使用 pin 的补丁；
这只是使用时的锁定，`catalog update` 仍照常发现和更新这些上游版本，不因 pin 停更。

### 12.2 `catalog update`

维护者命令，查询上游最新补丁，把 url 和 sha256 写进 `packages/**/source.toml`（写前
备份）；查询规则是各 `source.toml` 的 `[upstream]`，或版本线 `upstream = "<名字>"`
引用的 `[upstreams.<名字>]`（多 upstream 示例见 `packages/dep/libpq/source.toml`）。
只改源码数据，不改 recipe、bundle、state。同一规则下的多条线共享一次查询（源按线访问
的除外），不同规则各自查询；sha256 一律下载文件后计算；不新增版本线。
完整方案见 [../design/CATALOG-UPDATE.md](../design/CATALOG-UPDATE.md)。

`install` / `update` / `add` / `remove` 不会调用这个命令，它们只有上面的主线补丁检查。
维护者命令扫全部组件、每条已有线，适合发版前或定时任务；两者共用上游查询规则和写回逻辑。
分工见 [../design/CATALOG-MODEL.md](../design/CATALOG-MODEL.md)。

```bash
phprt catalog update                              # 全部有脚本的组件
phprt catalog update openssl zlib                 # 只更新点名的组件
phprt catalog update --dry-run                    # 只打印计划，不下载不写文件
phprt catalog update --fill-sha256 xdebug         # 回填已有条目缺失的 sha256
```

- 默认只处理新补丁，不碰已有条目的 sha256；只有加 `--fill-sha256` 才下载旧包补齐。
- 只在线内升补丁；候选版本不属于 catalog 已有线时不写入。
- 查询阶段同样并发：同时 10 个组件、同一站点最多 2 个。开始时先把全部组件列成
  「等待」，查到哪个就切到「查询中 / 检查 <线>」，完成后按组件标题加逐条线结果输出
  （`6.2  6.2.6 → 6.2.7` / `6.0  无更新 6.0.2`），不汇总成「新增 n 条线」。
- 需要下载的补丁包先收成一批，再交给下载器的并发队列（10 个文件 / 每站点 2 个），
  分片数和超时沿用 install 的默认值（4 分片 / 900 秒），进度显示也和 install 一样。
- GitHub 组件默认用 `git info/refs` 列 tag，不占 API 额度；release 资产地址按模板拼。
  只有 openssl 还查 `api.github.com`，此时环境变量 `GITHUB_TOKEN` 存在就带 `Bearer`
  鉴权（5000 次/小时，匿名只有 60 次）；token 只发给 `api.github.com`。
- `github.com` 连接失败时按 `proxy_urls` 镜像列表重试（和下载同一份列表）；同一轮直连
  失败过一次后，后续 GitHub 请求直接走镜像。
- 403 错误的说明里带请求地址和上游返回的 `message`。GitHub 限流时还会写明恢复时间、
  提示 `GITHUB_TOKEN`，本轮后续 GitHub 组件直接跳过。
- 没有适用 upstream 规则（`[upstream]` 或线内引用的 `[upstreams.<名字>]`）的组件 /
  版本线：全量 sweep 记「跳过」，点名更新记「失败」。
- 单个组件失败不中断其它组件；结束后的报告每行一条线，结果文字和进度明细一致
  （`sqlite 3.54: 无更新 3.54.1`、`php 8.2: 8.2.29 → 8.2.36`），失败行下面再带原因。
- 「无候选」表示上游返回里没有属于这条线的版本，不是失败，但需要人看。
- 退出码：全部成功 0；备份、写入失败或缓存文件名冲突 1；有组件失败但其余成功 3。

<a id="validation"></a>
## 13. 校验与退出码

| 情况 | 错误示例 |
| --- | --- |
| 目标没写 `@` | `目标要写成 产品@系列，例如 php@8.5；实际是 8.5` |
| 一条命令多个产品 | `install 只接受一个产品，例如 phprt install php@8.5；多个产品请分多条命令` |
| 未知产品系列 | `catalog 里没有 php 8.9（可用：7.4, 8.0, ...）` |
| 未知组件 | `未知组件 component:nope` |
| 契约不支持的挂载方式 | `component:xdebug 契约不支持 mode:static（支持：shared）` |
| 组件没有这个依赖集成 | `component:curl 没有依赖集成 nope（可写：libcurl）；需要在 recipe 的 dep_configure 里声明` |
| 组件没有这个组件依赖集成 | `component:swoole 没有组件依赖集成 component:nope（可写：pdo）；需要在 recipe 的 component_configure 里声明` |
| 组件依赖目标不存在 / 不属于当前产品 | `component:parent 的 needs 指向不存在的组件 component:nope` / `component:parent 的 needs 指向 component:nope，但它属于产品 other，不是 php` |
| 组件依赖成环 | `组件依赖成环: component:a -> component:b -> component:a` |
| 显式组件转发目标未进入方案 | `component:parent 的 component:nope 需要依赖组件 component:nope 进入方案；请同时选中对应 feature 或去掉该转发` |
| 目标组件没有这个 feature | `组件 component:pdo 没有 feature nope` |
| 组件没有这个 feature | `component:openssl 没有 feature nope（可用：argon2）` |
| feature 写法不对 | `component:openssl 的 feature: 后面必须写方括号，例如 feature:[argon2]` |
| feature 的产品条件不满足 | `component:openssl 的 feature argon2 需要产品系列 8.4, 8.5, 8.6，当前 8.2` |
| feature 的依赖线条件不满足 | `component:openssl 的 feature argon2 需要 dep:openssl 3.5, 4.0，当前 3.0` |
| feature 需要的命令不在 PATH | `dep:jpeg 的 feature simd 需要命令 nasm` + `sudo dnf install nasm` |
| 宿主缺构建命令 | `宿主缺少构建命令：gcc g++ make` + 该发行版的 `sudo dnf install ...` 一行 |
| 宿主命令版本不满足 | `宿主 make 3.8 不满足 >= 4.0，catalog 也没有可用版本` |
| 内置组件写版本线 | `component:openssl 是内置组件，没有自己的版本线；依赖库 openssl 的版本请用 --dep openssl=<线>` |
| `--dep` 写了组件名 | `--dep swoole 不是依赖库` |
| `--dep` 写源码段名 | `「zlib-ng」是源码段名，不是包；填 zlib 请用 zlib-ng-compat` |
| `--dep` 直接写 provider | `「zlib-ng-compat」是 provider 包，不能直接选择；请用 --dep zlib=zlib-ng-compat@<线> 通过依赖槽选择` |
| 包不提供这个槽 | `openssl 的线 3.5 没有声明能填 zlib（PROVIDES）` |
| 槽没有可用提供者 | `「zlib」没有可用的提供者（catalog 和 PROVIDES 里都没有）` |
| 上游选项未处置 | `N 项没有通过 audit：...` |
| 依赖没有这个 feature | `dep:libcurl 契约没有 feature brotli` |
| 同一依赖的 feature 既开又关 | `component:gd 的 dep:jpeg 同时启用了 feature simd 和关闭了它；二选一` |
| 版本线不存在 | `「swoole」没有版本线 6.4（可用：4.8, 5.1, 6.0, 6.2, 6.3）` |
| 组件没有版本表 | `「nope」没有可选版本（catalog 里没有这个组件）` |
| 版本线不支持当前产品 | `swoole 4.8 不支持产品 8.5（可用：6.2）` |
| 显式 pin 冲突 | `openssl 3.5 与当前产品/组件选择冲突（可用：1.1.1）` |
| 禁用非默认组件 | `--disable-default-component swoole 不是 php@8.5 的默认组件（默认：curl, ffi, gettext, libxml, mbstring, mysqli, opcache, openssl, pcntl, pdo_mysql, pdo_sqlite, shmop, sockets, sodium, sqlite3, sysvmsg, sysvsem, sysvshm, zip, zlib）` |
| 禁用的名字有空片段 | `--disable-default-component openssl,,curl 里有空的片段` |
| 禁用的名字重复 | `--disable-default-component 重复指定了 openssl` |
| `all` 和具体组件名混用 | `--disable-default-component all 只能单独使用，不能和具体组件名混用` |
| 重复指定 `all` | `--disable-default-component 重复指定了 all` |
| 具名禁用和启用同名组件 | `--component 和 --disable-default-component 同时指定了 openssl` |
| 旧 Bundle DSL | `[component_presets]` / `[dep_features]` / `[dep_variants]` 已被 `[component_options]` / `[dep_options]` 取代；`[default_components]` 只写 `{}` |
| 状态文件是旧格式 | `state.json 是旧格式（version=2）...` |
| 移除不在方案里的组件 | `component:nope 不在构建方案里` |
| add 内置组件没写 mode | `gd 是内置组件，add 时必须显式选择编译方式：...` |
| add 已换方式 | `swoole 已经在方案里，挂载方式是 shared；要换成 static 先 phprt remove php@8.5 swoole` |
| add 目标 ini 已存在 | `方案里没有 swoole，但已装版本里已经有 etc/conf.d/27-swoole.ini ...` |
| add 产物缺失 | `swoole 在方案里（shared），磁盘不一致：缺少 ...` |
| remove 产物缺失 | `swoole 的产物不全，不能直接删：...` |
| remove ini 被改过 | `etc/conf.d/27-swoole.ini 被改过：+ ...；非交互环境用 --force 跳过检查` |
| remove 需要重编产品没确认 | `zip（static）需要和 php 一起重新 configure/make：...非交互环境用 --force 确认重编` |
| 离线且缓存里没有源码包 | `离线模式，缓存里没有这个文件` |
| 源码包下载失败 | `N 个源码包下载失败`（退出码 1，不写状态） |
| 解压时源码包不在缓存 | `源码包不在缓存: ...`（提示先 `--downloads`） |
| 不认识的压缩格式 | `不认识的压缩格式: x.tar.zst（支持 ...）` |
| 压缩包越界路径 | `压缩包里有越界路径: ../x` |
| 解压失败 | `解压 <文件> 失败: ...`（退出码 1，不写状态） |

| 情况 | 退出码 |
| --- | --- |
| 成功 / 无变化 | 0 |
| 已装方案与本次不同、检查不通过、用户取消 | 1 |
| 编译 / 下载 / 解压失败 | 1 |
| Ctrl-C | 130 |
| `catalog update` 有组件失败但其余成功 | 3 |

除 Ctrl-C（130）外，任何错误都退出码 1。
