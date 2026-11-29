# intl 扩展：PHP 8.6 + ICU 的一次性验收

脚本：`test.sh`（一棵安装树，最小化到 2 次 PHP 重编；可整体重跑）

## 目标

验证新加的 `intl` 组件和 `icu` 依赖在 PHP 8.6 上真的能用，而不是只看 `plan`：

- 未选中时不存在，产品 configure 是 `--disable-intl`；
- static（编进 `bin/php`）与 shared（`intl.so` + `20-intl.ini`）都能装卸；
- `remove` 后模块、ini、state 都清掉；
- `--dep icu=78.3` 真的换依赖线，`INTL_ICU_VERSION` 跟着变；
- 运行时用 `IntlDateFormatter`、`Collator`、`Normalizer` 各做一次真实调用。

## 用例

| 步骤 | 方式 | ICU | 说明 |
| --- | --- | --- | --- |
| install `php@8.6 'intl=mode:shared' --dep icu=79.1` | phpize | 79.1 | 产品一开始就是 `--disable-intl` |
| remove intl | 不重编 | 79.1 | 覆盖“未选中时不存在”，产品仍是 `--disable-intl` |
| add `intl=mode:shared --dep icu=78.3` | phpize + 重编 ICU | 78.3 | 换依赖线只重编 ICU 和 intl.so |
| remove intl | 不重编 | 78.3 | 准备切 static |
| add `intl=mode:static --dep icu=78.3` | 重编 PHP | 78.3 | static 的最后一次 PHP 构建 |

默认安装（不选 intl）不单独构建，由 plan 断言和 remove 后的现场覆盖。
static + 79.1 的交叉组合没跑，依赖线用 shared 的 79.1 / 78.3 两次验证。

## 断言

1. 先 plan 五个组合：默认 / intl static + 79.1 / intl shared + 79.1 /
   intl static + 78.3 / intl shared + 78.3。默认不含 `dep:icu`、产品 configure
   是 `--disable-intl`；static 是 `--enable-intl` 且没有 `--disable-intl`；
   shared 有 `--disable-intl`、`extension=intl.so`；`--dep` 的线出现在
   `dep:icu` 行。plan 不编译、不写 state，几秒内暴露配置问题。
2. remove 后（= 未选中）：`php -m` / `php -n -m` 都没有 intl；`php -i` 的
   configure 是 `--disable-intl`；`state.components.intl` 不存在。
3. static：没有 `intl.so` / `20-intl.ini`；`php -m` 和 `php -n -m` 都有 intl；
   configure 是 `--enable-intl`；`state.components.intl` 是 `8.6.0` / `static`；
   `state.deps.icu.line` 是选中的线；`ldd bin/php` 链到 `libicuuc` / `libicui18n`
   且无缺失；`lib/phprt` 里有 `libicudata.so`。
4. shared：`intl.so` 和 `20-intl.ini` 都在；`php -m` 有、`php -n -m` 没有；
   `ldd intl.so` 链到 `libicuuc` 且无缺失。
5. 运行时：`INTL_ICU_VERSION` 等于选中的线；`IntlDateFormatter`（zh_CN）能格式化；
   `Collator` 能排中文；`Normalizer::normalize` 能归一化 `e` + 组合重音。
6. 78.3 的 shared / static：`state.bindings.icu` 和 `state.deps.icu.line`
   都是 `78.3`，`INTL_ICU_VERSION` 也是 `78.3`。

## 结果

2026-11-29 20:18 → 20:21（约 3 分钟，24 核，公共解压目录已预热），46 条断言全过：

```text
PASS: intl 在 php@8.6 上的 shared(79.1/78.3) / remove / static(78.3)
```

日志：`/tmp/opencode/logs/intl-ci9.log`；安装树：`target/ci-intl`。

| 步骤 | 关键结果 |
| --- | --- |
| plan ×5 | 默认不含 `dep:icu`；static 是 `--enable-intl`，shared 是 `--disable-intl`；`--dep` 的线出现在 `dep:icu` 行 |
| shared + 79.1 | `intl.so` + `20-intl.ini`；`php -m` 有、`php -n -m` 没有；`INTL_ICU_VERSION=79.1` |
| remove | `php -m` / `php -n -m` 都没有 intl；configure 回到 `--disable-intl`；state 里没有 intl |
| shared + 78.3 | 只重编 ICU 和 `intl.so`（产品跳过）；`bindings.icu` / `deps.icu.line` = `78.3`；`INTL_ICU_VERSION=78.3` |
| static + 78.3 | 编进 `bin/php`，`php -n -m` 也能看到；configure `--enable-intl`；`ldd bin/php` 链到 `libicuuc` / `libicui18n` 且无缺失；`lib/phprt` 有 `libicudata.so` |

PHP 8.6.0 NTS，默认 sapi `cli,embed,fpm`；`state.components.intl` 是
`8.6.0` / `static`。

耗时对比：之前两棵根、7 次 PHP 构建，约 20 分钟；现在一棵根、2 次 PHP 构建
（install shared + 最后切 static）和 2 次 ICU 构建，约 3 分钟。plan 阶段只花几秒。

## 踩到的坑

1. 非交互环境 `add intl=mode:static` 要 `--force`：静态扩展会和产品一起重编，
   脚本一开始漏了这个参数。
2. 静态 intl 让 `php-fpm` 直接链到 ICU，但 `sbin/php-fpm` 原来没有安装树内的
   rpath；它的 RUNPATH 只有 ICU 的绝对目录，而 `libicudata.so` 是 `libicuuc` 的
   传递依赖，RUNPATH 不参与传递解析，`php-fpm -v` 报
   `libicudata.so.79: cannot open shared object file`。
   修复：PHP profile 的 rpath 表加 `"sbin/*": "$ORIGIN/../lib/phprt"`，
   `docs/BUILD.md`、`docs/PRODUCT.md` 同步。
3. ICU 的源码包顶层目录 `icu/` 被解压器提上来，构建目录是 `source/`，
   不是 `icu/source`。
4. `remove intl` 会清掉 `icu` 的绑定；再 `add intl=mode:static` 时如果不带
   `--dep icu=78.3`，会回到 bundle 默认的 79.1。脚本一开始漏了这一点，
   断言 `INTL_ICU_VERSION` 时才发现。
5. 脚本一开始没有先 plan：recipe 的解析错误（ICU 的 `sh -c` 命令）要等下载、
   解压之后才报。现在所有组合先跑 plan，几秒内就能定位配置问题。
6. 解压目录换到公共目录后，phprt 不会在解压时顺带创建安装根；脚本要在
   每次调用前 `mkdir -p "$ACTIVE_ROOT"`，否则 build 阶段报「读不到项目根」。


## 没测什么

- 8.5 / 8.1 / 8.0 / 7.4：recipe 还没给这些系列选 ICU 线。
- ICU 77.1 线：tag / 资产名不是点号形式，没进 catalog 和 upstream 脚本。
- 同一线多个补丁的精确 `--dep icu=<版本>`：两条线目前都只有一个补丁。
- `--component intl` 不写 mode 的构建：`plan` 已验证会走 profile 的 static，
  构建路径和 `add intl=mode:static` 相同，没单独跑。
- `sapi` / `thread-safety` 的组合：intl 只测了默认的 `cli,fpm,embed` + nts。
- `intl=mode:static` + ICU 79.1 的交叉组合：static 只配 78.3 跑了一次，
  79.1 由 shared 覆盖；两者都会走同一条 ICU 链接路径。

## 复用

- 默认安装根是仓库里的 `target/ci-intl`（`/target` 已被 `.gitignore` 忽略），
  `ROOT=<目录>` 可以换位置；成功后自动删，`KEEP=1` 保留现场。
- 只有一棵树：`<ROOT>/icu`。
- 源码解压 / 编译目录用仓库 `phprt.toml` 的 `local_build_dir`（当前是
  `/home/z/testphp/build`），换测试根时不用重新解压。
- 调脚本时用 `REUSE=1` 在已有根上续跑；同一系列会重走整条链路，
  已 add 的组件需要先 remove。
