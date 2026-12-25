2026-12-25 C2 余下四项完整矩阵（合并编译）：`xz` / `fastchart` /
`mysqlnd_ed25519` / `mysqlnd_parsec`。

范围：
- 组件源码、依赖声明与 Bundle 默认线已在提交 `c5c805d` 完成，本轮只补完整
  系列矩阵、feature 组合、`audit` 验证与记录；未改组件 recipe / Bundle。
- 为减少重复编译 PHP，按 PHP 系列和模式把兼容组件合并到同一次
  `phprt install`：
  - 7.4、8.0：`xz`
  - 8.1：`xz` + `fastchart`
  - 8.2～8.6：`xz` + `fastchart` + `mysqlnd_ed25519` + `mysqlnd_parsec`
  - 上述每系列 shared 与 `--static` 各一次（16 个合并安装）。
- 另跑 `fastchart=feature:[png,jpeg,webp]`：shared 8.1～8.6，`--static` 8.5 / 8.6
  （8 个安装）。

验证结果：
- 24/24 个安装用例通过（16 个默认合并矩阵 + 8 个 fastchart feature 组合），
  日志 `/tmp/opencode/c2-matrix-logs/`，矩阵输出 `/tmp/opencode/c2-matrix.out`
  与 `/tmp/opencode/c2-matrix-rerun.out`。
- 状态断言覆盖组件行 / 版本、安装 mode、`features`、`default_static` 与依赖变体：
  - 组件：`xz` 1.2 / 1.2.2；`fastchart` 1.9 / 1.9.0；两个 mysqlnd 插件
    1.0 / 1.0.2。
  - 依赖：`xz` 5.8.5、`freetype` 2.13.3、`libpng` 1.6.59、`zlib-ng-compat`
    2.3.3、`libsodium` 1.0.23、`openssl` 3.5.10；feature 组合另带入
    `libjpeg-turbo` 3.1.4.1（槽 `jpeg`）与 `webp` 1.6.0。
  - shared / `--static` 的依赖变体符合预期；`--static` 时 `xz` / `fastchart`
    为 static fold，两个 mysqlnd 插件仍按 shared `.so` + `20-*.ini` 加载。
- `xz`：7.4～8.6 shared / `--static` 均通过 `xzencode` / `xzdecode` 与
  `xzopen` / `xzwrite` / `xzpassthru` 流式往返烟测；`--ri xz` 显示版本 1.2.2、
  liblzma 5.8.5；shared 的 `xz.so` 解析到树内 `liblzma.so.5`，static 的
  `bin/php` 不动态链接 liblzma。
- `fastchart`：8.1～8.6 shared / `--static` 默认模式通过 SVG 烟测；`--ri` 显示
  FreeType 2.13.3，libpng / libjpeg / libwebp 均为 `(not compiled in)`。
  `feature:[png,jpeg,webp]` 的 8 个用例均通过 PNG / JPEG / WebP 签名烟测，
  `--ri` 显示 libpng 1.6.59 / libjpeg 3.1.4.1 (turbo) / libwebp 1.6.0；shared
  `fastchart.so` 解析到对应树内库，static `bin/php` 不动态链接这些图像库。
- `mysqlnd_ed25519` / `mysqlnd_parsec`：8.2～8.6 shared 及随 PHP `--static`
  组合均加载通过，`mysqli` / `mysqlnd` / 两个插件均在 `php -m`；插件 `.so` 的
  libsodium / openssl 解析到树内库；`--ri` 显示两个模块。
- `audit php@8.5` / `php@8.6`：四个目标组件的选项全部处置，`stale` 为空；
  `fastchart` 三个图像 feature 为 `available=true`、`default_on=false`。
- 脚本修正记录：首次完整运行中 6 个 shared fastchart feature 用例因测试断言
  错误失败（状态断言未考虑额外的 `libxcrypt` 静态依赖；`ldd` 断言误写
  `libpng.so`，实际 SONAME 为 `libpng16.so`）；构建本身均成功，修正断言后重跑
  6/6 通过。详见 `analysis.md`。

观察与边界：
- shared PHP 8.2～8.6（含 `mysqli` / `mysqlnd`）安装会输出非致命警告
  `bin/php 需要 libz.so.1（由 dep:zlib 提供），但该节点的声明闭包没有它`；
  `bin/php` 实际解析到树内 `libz.so.1`，本次未改 PHP recipe。
- `mysqlnd_ed25519` 的 `--ri` 显示 `Version => 1.0.1`（上游源码内版本号），
  包 / 组件状态版本为 1.0.2。
- 未跑上游 PHPT：`xz` 上游 `xzencode_error_php8.phpt` 在 PHP 8.2 因测试自身
  引用未定义常量 `FORCE_DEFLATE` 失败；`fastchart` 529 个测试耗时过大；
  mysqlnd 插件测试需要真实服务器。未做真实 MariaDB 认证联调、ZTS、
  `php-full-ext@8.6` 完整静态安装与集成回归。
