# 改 Package recipes 的完整示例

每个示例都按「改哪些文件 → 跑什么命令 → 看什么结果」写，命令里的 `packages/`、`bundles/`
是当前项目生效资源根下的那一份。先按 [README.md](README.md) 第 1 节确认资源根，再复制命令。

示例默认项目根就是当前目录，产品入口是 `./myphp-8.5`（`install` 后由 phprt 生成）。
换产品、换系列时把命令里的名字一起换掉。

## 例 1：给 PHP 8.5 加一个 standalone PECL 扩展

以 `swoole` 为例。它是 external 组件，有独立版本线，bundle 已声明 PHP 8.5 的默认线 `6.2`。
`swoole` 包内按版本线放了 `swoole-4.8.star` / `swoole-5.1.star` / `swoole-6.0.star` /
`swoole-6.2.star` / `swoole-6.3.star`，由 `package.toml` 的 `[compat.<线>].recipe`
指定；组件名、Bundle 键和 `--component swoole` 用法不变。

**改哪些文件**

通常不用改文件；如果扩展还没有 recipe，先按
[`../design/ADD-RECIPE.md`](../design/ADD-RECIPE.md) 在
`packages/components/php/<名字>/` 写好 `package.toml` 的 `[compat.<线>]`、`source.toml`
的版本线与 `[upstream]`、以及 `<名字>.star` 的 `target(ctx)`。

**跑什么命令**

```bash
phprt show php@8.5
phprt plan php@8.5
phprt add php@8.5 swoole
phprt plan php@8.5
phprt show php@8.5 --installed
./myphp-8.5 -m | grep -w swoole
```

`add` 会写进当前项目的 `state.components` 并立即增量构建。只想验证一次、不写状态时用：

```bash
phprt install php@8.5 --component swoole
```

**看什么结果**

- `add` 之后的 `plan` 里出现 `swoole 6.2.x`，依赖 `libcurl`、`openssl` 在闭包内；
- `add` 退出 0，最后写入 `state.json`；
- `show --installed` 显示 swoole 为 installed；
- `php -m` 输出包含 `swoole`。

如果扩展需要额外的依赖库或另一个 PHP 组件，要在 recipe 的 `needs` / feature `needs`
里声明：dep 槽写裸名字，组件依赖写 `component("名字")`（如 DOM / XSL 依赖 `libxml`，
XSL 还依赖 `dom`，`pdo_*` 依赖 `pdo`）；phprt 会把这些组件依赖自动带入方案并排在父组件前，
不写回 state 的显式组件列表。可选 / 条件集成做成 feature，不要把 `ev → sockets`、
`exif → mbstring`、`soap → session`、`xmlreader → dom` 条件等写成硬依赖；`mysqlnd`
不登记为独立组件。

## 例 2：把 bundled 扩展改成 shared

以 `gd` 为例。`gd` 是 PHP 源码里的 bundled 组件，`modes` 支持 `static` 和 `shared`；不写
`mode` 时 `add` 会拒绝，要求显式选择。

**改哪些文件**

不一定要改文件。只改当前项目时用命令行；要让某个系列默认就按 shared 构建，改 bundle：

```toml
# bundles/product/php/php@8.5.toml：组件被选中时的默认 Options 按作用域写
[component_options.gd."8.5"]
mode = "shared"
features = ["jpeg", "webp", "freetype"]

# 默认安装集合只写组件名，条目是空表
[default_components]
gd = {}
```

**跑什么命令**

```bash
phprt add php@8.5 'gd=mode:shared'
phprt show php@8.5
./myphp-8.5 -m | grep -w gd
ls .phprt/php-8.5/lib/php/extensions/*/gd.so
```

**看什么结果**

- `add` 不再报“内置组件必须显式选择编译方式”；
- `show` 显示 gd 的 mode 是 shared；
- `php -m` 有 `gd`；
- 安装树里存在 `gd.so`，并且 `etc/conf.d/` 下有对应的 ini。

`gd` 的默认 feature 来自 bundle 的 `[component_options.gd."8.5"]`（jpeg / webp / freetype）。要
临时加别的后端，用 `phprt add php@8.5 'gd=mode:shared,feature:[jpeg,webp,freetype,avif]'`；
不要改组件 recipe 里的固定 `configure`。

## 例 3：换某个依赖的默认版本线

以 PHP 8.5 的 `openssl` 依赖从 `3.5` 换到 `4.0` 为例。`packages/dep/openssl/source.toml`
已有 `4.0` 线，PHP 8.5 产品包 `package.toml` 的 `[components.openssl.deps]` 也允许 `4.0`。

**改哪些文件**

只改 bundle 的 `[deps]`：

```toml
# bundles/product/php/php@8.5.toml
[deps]
openssl = "4.0"
```

不要改 `packages/product/php-8.5/ext/openssl.star` 或产品 `package.toml` 去写默认值；
它们只声明允许哪些线。

**跑什么命令**

```bash
phprt plan php@8.5
phprt install php@8.5
./myphp-8.5 -r 'echo OPENSSL_VERSION_TEXT, PHP_EOL;'
```

**看什么结果**

- `plan` 显示 `openssl` 选中 `4.0` 线，具体补丁取该线数组里版本最大的一条；
- `install` 重新解析方案并构建依赖和受影响的组件；
- PHP 输出的是 4.0.x 的 OpenSSL 版本。

如果 `plan` 报约束冲突，说明消费方 `package.toml` 不允许这条线。先按
[`../design/ADD-RECIPE.md`](../design/ADD-RECIPE.md) 补 `[compat]` / `[components.*.deps]` /
`[deps]` 约束，不要删掉约束来“让它过”。

## 例 4：新增一条组件版本线

以 `xdebug` 新增 `3.4` 线为例。假设要在 PHP 8.4 上保留现有 `3.5`，另外声明一条可选的
`3.4`。Xdebug 3.4.7 的 `config.m4` 只接受 PHP `< 8.5.0`，所以这条线不能写进 8.5。

**改哪些文件**

1. 在 `packages/components/php/xdebug/source.toml` 加版本线和补丁数组（`[upstream]` 已存在）：

```toml
[versions."3.4"]
artifacts = [
  { version = "3.4.7", url = "https://pecl.php.net/get/xdebug-3.4.7.tgz", sha256 = "7592923501e3fdb9741ad35b90e08fc6b3c5dd31eadc4c83b7b3c9dda0627b24" },
]
```

2. 在 `packages/components/php/xdebug/package.toml` 的 `[compat]` 声明这条线支持的产品系列：

```toml
# packages/components/php/xdebug/package.toml
[compat."3.4"]
series = ["8.0", "8.1", "8.2", "8.3", "8.4"]
```

（原有 `3.1` / `3.5` 的 `[compat.<线>]` 保留。）如果 `3.4` 需要和现有线不同的构建
逻辑，先在同目录新增 `xdebug-3.4.star`（可参考 `packages/components/php/swoole/`），
再在这条 `[compat."3.4"]` 里加 `recipe = "xdebug-3.4.star"`；顶层 `recipe` 作为其余
线的默认值不变。

3. 要让它成为默认，再改 `bundles/product/php/php@8.4.toml` 顶层的 `xdebug = "3.4"`；
   只是增加可选线时不要改默认。

**跑什么命令**

```bash
phprt plan php@8.4 --component xdebug=version:3.4
phprt install php@8.4 --component xdebug=version:3.4
phprt show php@8.4
./myphp-8.4 -m | grep -w xdebug
```

**看什么结果**

- `plan` 接受 `3.4` 线并显示 `3.4.7`；
- `install` 下载地址和 sha256 校验通过，扩展编译成功；
- `php -m` 有 `xdebug`。

`--component ...=version:` 在 `install` / `update` 成功后会把组件和显式线写进 state，
后续不带参数时仍沿用；要改所有新项目的默认线就改 bundle，只预览不改方案用 `plan`。
若安装失败，先看构建日志
末尾；不要为了让命令通过就删掉原有 `3.5` 线，也不要留下没有通过构建的 `3.4` 线。新增线
前先查上游的 PHP 版本约束，避免把只支持旧系列的线写进新系列。

## 例 5：给 nginx 加一个模块

以 `lua-nginx-module` 为例。它是 external 组件，默认编成 dynamic，依赖 `luajit`、
`lua-resty-core`、`lua-resty-lrucache`。

**改哪些文件**

加已有模块通常不用改文件。新第三方模块需要：

- `packages/components/nginx/<名字>/`：`package.toml` 声明身份 / `[compat]`，`source.toml`
  声明版本线与源码，`<名字>.star` 声明 `modes`、`needs`、`constraints`、`target(ctx)`；
- `bundles/product/nginx/nginx@<系列>.toml` 的 `[component_options]`（需要默认安装时再加
  `[default_components]`）；外部模块作用域用组件版本线，bundled 组件用产品系列。

**跑什么命令**

```bash
phprt add nginx@1.29 lua-nginx-module
phprt install nginx@1.29
phprt show nginx@1.29
ls .phprt/nginx-1.29.*/modules/
NGINX=$(ls -d .phprt/nginx-1.29.* | head -1)
"$NGINX/sbin/nginx" -V
```

**看什么结果**

- `show` 显示 lua-nginx-module 已加入方案；
- `modules/` 下出现 `ndk_http_module.so`、`ngx_http_lua_module.so` 等动态模块；
- `nginx -V` 的 `--add-dynamic-module` 里能看到对应源码路径。

nginx 不生成 `myphp` 那样的入口；用安装树里的 `sbin/nginx` 验证。

## 例 6：改下载源或代理配置

**改哪些文件**

- 只给本次命令走代理：不改文件，用 `--proxy`；
- 给当前项目改 GitHub 下载镜像：改 `phprt.local.toml`；
- 某个源码的发布地址变了：只改 `packages/**/source.toml` 里对应补丁的 `url`。

```toml
# phprt.local.toml（本机配置，不进 Git）
enable_github_proxy_download = "enable"
proxy_urls = ["https://gh-proxy.com/"]
```

```toml
# packages/dep/openssl/source.toml：只改这一条补丁的 url，sha256 保持不变
[versions."3.5"]
artifacts = [
  { version = "3.5.9", url = "<发布方给出的最终地址>", sha256 = "603f5602e2eef00d77fbd429d34dcd5822bb301757a1bc9cdb24c670f1eb859a" },
]
```

上面只示意要改的字段，`<发布方给出的最终地址>` 换成真实地址。地址必须按
[`../design/ADD-RECIPE.md`](../design/ADD-RECIPE.md) 的跳转规则填：跨站点跳转写最终地址，
同一发布方的临时签名跳转写稳定发布地址。不要凭猜测改 sha256。

**跑什么命令**

```bash
phprt install php@8.5 --downloads --proxy http://127.0.0.1:8080
phprt install php@8.5 --downloads
phprt plan php@8.5
```

**看什么结果**

- 第一条命令只下载源码，不写 state；下载缓存里出现对应源码包；
- 第二条命令在直连可用时也能命中同一缓存；
- `plan` 不因改 `url` 改变选线，只影响下载位置；
- 如果缓存里已有同文件名、同 sha256 的包，phprt 不会因为 `url` 变了就重新下载。

代理只影响下载，不会把代理写进构建签名，也不会改变已装组件的版本。

## 例 7：加一个默认组件并配置默认 Options

以 `redis` 为例。`redis` 是 external 组件，bundle 已有默认线 `6.3`；这里把它加进 PHP 8.5
的首次安装默认集，并默认打开 `lzf` feature。

**改哪些文件**

只改 `bundles/product/php/php@8.5.toml`：

```toml
# redis 是外部组件，作用域是组件版本线
[component_options.redis."6.3"]
features = ["lzf"]

# [default_components] 只写默认安装集合，条目是 {}，必须放在文件最后
[default_components]
# ...原有的默认项...
redis = {}
```

`[component_options]` 只决定组件被选中时用什么 Options，不会让组件默认安装；默认安装靠
`[default_components]`。旧 `[component_presets]` / `[dep_features]` / `[dep_variants]` 已移除，
分别迁移到 `[component_options]` / `[dep_options]`。

**跑什么命令**

```bash
phprt plan php@8.5
phprt install php@8.5
phprt show php@8.5
./myphp-8.5 -m | grep -w redis
```

已有 state 的项目不会自动补新的默认项，要改用：

```bash
phprt add php@8.5 redis
```

**看什么结果**

- 全新项目（没有 state）的 `plan` 里出现 `redis`；
- `install` 成功，`show` 显示 redis installed；
- `php -m` 有 `redis`；
- 已有项目 `plan` 不会凭空多出 redis，这是默认集只在首次安装时 seed 的预期行为。
