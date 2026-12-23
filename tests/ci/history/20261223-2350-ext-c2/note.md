2026-12-23 C2 余下四项接入：`xz` / `fastchart` / `mysqlnd_ed25519` / `mysqlnd_parsec`。

源码分析：
- `xz` 1.2.2（`codemasher/php-ext-xz` tag 1.2.2，GitHub archive，sha256
  `a43dbb635862b8e58102a3661e24694186d5b501bc5c58dc303bcf359e08dc44`）：config.m4
  使用 `--with-xz`，通过 `pkg-config liblzma` 找库（否则回退系统库）；不把 dep `xz`
  改名 `libxz`，按作用域生成组件内部键/源码段 `php-xz`，`needs = ["xz"]`。
- `fastchart` 1.9.0（`iliaal/fastchart` tag 1.9.0，sha256
  `498b17dce6699fec92c268c9c6280924c16019bad44781e3fd9e9516fe15fe64`）：PHP >= 8.1，
  configure 选项 `--enable-fastchart` / `--enable-fastchart-dev` /
  `--with-fastchart-static-codecs` / `--with-pdfio`；FreeType 必需（`pkg-config
  freetype2`），PNG/JPEG/WebP 原为 pkg-config 自动探测。recipe 的 `prepare` 在
  config.m4 加 `PHP_ARG_WITH(fastchart-libpng/libjpeg/libwebp)` 与 `--without-*` 开关，
  把三项做成默认关闭、可显式开启的组件 feature；同时兼容 static fold 下
  `PHP_VERSION_ID` 已有值的情况。compat 8.1～8.6。
- `mysqlnd_ed25519` 1.0.2 / `mysqlnd_parsec` 1.0.2（`mariadb-corporation/mysqlnd_*`
  tag 1.0.2，sha256 分别为 `fe53cd300dc04fa1e16e271ac4a809674d4f7e19d708fd28d71cfc63504ec275`
  与 `afd24aa65a34139b8cd7b041b188c400bf1b47442be094ebfce6a3c75b0517a1`）：composer
  要求 PHP >= 8.2，PIE/static-php-cli 标注 build-static false；config.m4 使用
  `$ext_shared`、`PHP_REQUIRE_CXX`、`PHP_ADD_EXTENSION_DEP`，组件只声明
  `modes = ["shared"]`。`needs` 复用树内 libsodium / openssl，并通过
  `component("mysqli")` 自动带入内置 mysqli，使 PHP 配置启用 `mysqlnd`（不登记
  mysqlnd 组件）。PHP 8.2～8.5 mysqlnd auth callback 含 `session_options` 参数，
  PHP 8.6 移除该参数；`prepare` 按 `PHP_VERSION_ID >= 80600` 条件包裹，兼容
  8.2～8.6。configure 分别为 `--with-mysqlnd_ed25519` / `--enable-mysqlnd_parsec`。
  audit 的选项名归一化同步把下划线转连字符，避免上游 `--with-mysqlnd-ed25519`
  与实际 `--with-mysqlnd_ed25519` 被误报 missing。

Bundle / 依赖：
- 7.4～8.6 的 `php@` 与 `php-full-ext@` bundle 顶层加入 `xz = "1.2"`；8.1～8.6 加入
  `fastchart = "1.9"`；8.2～8.6 加入 `mysqlnd_ed25519 = "1.0"` /
  `mysqlnd_parsec = "1.0"`；full-ext 的 `[default_components]` 同步加入；
  `php-zts-embed@8.6` 顶层同步四项。
- 8.2～8.6 的 root `php@` bundle 与 `php-zts-embed@8.6` 的 `[deps]` 补
  `libsodium = "1.0"`。

手工构建 / 功能记录（非集成测试；用户已删除测试目录并要求停止测试）：
- PHP 8.5（debug 旧二进制 + 当前 packages/bundles）：
  - `xz` shared（`/tmp/opencode/c2-build-xz.log`）：`extension_loaded('xz')`、
    `xzencode/xzdecode` 往返通过，`xz.so` 的 `liblzma.so.5` 解析到树内 `lib/phprt`。
  - `xz + fastchart --static`（`/tmp/opencode/c2-build-static.log`）：两项 static fold
    编译安装，`-m` 包含 `fastchart` / `xz`，`xzdecode(xzencode())` 通过。
  - `fastchart` shared 默认（`/tmp/opencode/c2-build-fast.log`）：扩展加载、SVG 渲染
    （`renderSvg()` 返回非空 SVG）；`--ri` 显示 FreeType 2.13.3，PNG/JPEG/WebP 均
    `(not compiled in)`（默认关闭）。
  - `fastchart=feature:[png,jpeg,webp]`（`/tmp/opencode/c2-build-fastf.log`）：编译
    通过，`--ri` 显示 libpng 1.6.59 / libjpeg 3.1.4.1 turbo / libwebp 1.6.0。
  - `mysqlnd_ed25519` shared（`/tmp/opencode/c2-build-ed.log`）与
    `mysqlnd_parsec` shared（`/tmp/opencode/c2-build-par.log`）：自动带入 mysqli，
    `mysqlnd`、插件模块均加载，`--ri` 正常，`.so` 的 libsodium 解析到树内。
- PHP 8.6（`/tmp/opencode/c2-build-86.log`）：两个 mysqlnd 插件同时 shared 编译安装
  和加载通过（PHP 8.6 auth callback 参数补丁生效），`mysqli` / `mysqlnd` / 两插件均在
  `-m` 中。
- CLI plan 检查：四组件在对应兼容系列及 `php-full-ext@8.6` 均可解析出
  `component:*` + 所需 `dep:*`。

未完成 / 待补：
- 7.4～8.4（xz）、8.1～8.4 / 8.6（fastchart）、8.2～8.4（mysqlnd 插件）的完整系列和
  shared / static 矩阵；ZTS 组合；
- 两个 mysqlnd 插件尚未连真实 MariaDB 服务执行认证通信；`audit` 在加入
  `option_name` 下划线归一化后待重新编译验证；
- 用户要求关闭并删除测试进程/集成测试，以上均为手工最小构建记录，不是全量回归。
