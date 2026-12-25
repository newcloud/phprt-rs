# C2 余下四项合并编译矩阵分析

本目录记录 2026-12-25 对 C2 余下四项（`xz` / `fastchart` /
`mysqlnd_ed25519` / `mysqlnd_parsec`）的完整矩阵验证。组件代码、依赖和 Bundle
默认线已在 `c5c805d` 完成；本次按用户要求将兼容组件合并到同一次安装中编译，
减少重复编译 PHP 的时间。

## 矩阵设计

同一 PHP 系列、同一模式下，合并安装该系列声明兼容的全部组件：

| PHP 系列 | 默认合并组件 | shared | `--static` |
| --- | --- | --- | --- |
| 7.4 | `xz` | 1 | 1 |
| 8.0 | `xz` | 1 | 1 |
| 8.1 | `xz` + `fastchart` | 1 | 1 |
| 8.2～8.6 | `xz` + `fastchart` + `mysqlnd_ed25519` + `mysqlnd_parsec` | 5 | 5 |

- 默认矩阵共 16 个安装用例。
- `fastchart` 的 PNG / JPEG / WebP 默认关闭，另行显式开启：
  `--component 'fastchart=feature:[png,jpeg,webp]'`，覆盖 shared 8.1～8.6
  与 `--static` 8.5 / 8.6，共 8 个安装用例。
- 合计 24 个安装用例，串行执行；每个用例前清理隔离 root 的 `.phprt`，复用
  `/home/z/testphp/build`、`/home/z/testphp/downloads` 与
  `/home/z/testphp/phprtv3/.phprt/opt`。
- 脚本参数：`--root /tmp/opencode/c2-matrix-root install php@<系列>
  --disable-default-component all --component ... --sapi cli --thread-safety nts
  --no-lto --no-refresh --offline --parallel 12`，`--static` 用例追加 `--static`。
- PHP 版本：7.4.33、8.0.30、8.1.34、8.2.37、8.3.38、8.4.29、8.5.14、8.6.1。

## 验证项

1. 安装成功并生成 `bin/php`。
2. 读取 `state.json` 断言：
   - 组件集合、line、version、`installed`、`features`、mode；
   - `--static` 时 `default_static = true`；
   - 依赖槽的 package / line / 变体：shared 依赖为 shared；`--static` 下
     `xz` / `freetype` / `libpng` / `zlib` 为 static，`libsodium` / `openssl`
     保持 shared；两个 mysqlnd 插件 mode 为空（shared `.so`）。
3. shared 产物：存在 `etc/conf.d/20-*.ini` 与 `.so`，`ldd` 无 `not found`，
   且依赖解析到树内 `lib/phprt/`；`php -m` 包含对应扩展。
4. static 产物：`xz` / `fastchart` 无独立 ini 与 `.so`，`php -n -m` 包含两者，
   `bin/php` 不动态链接 `liblzma` / `libfreetype` / `libpng` / `libjpeg` /
   `libwebp`；两个 mysqlnd 插件仍通过 `etc/conf.d/20-*.ini` 加载 `.so`。
5. 扩展烟测与 `--ri`：
   - `smoke-xz.php`：自身检查 `xz` 加载；`xzencode` / `xzdecode` 在级别 0、6
     往返；`xzopen` / `xzwrite` / `xzclose` / `xzpassthru` 流式往返。
   - `smoke-fastchart.php`：构造折线图并 `renderSvg()`；默认模式确认
     `renderPng()` / `renderJpeg()` / `renderWebp()` 抛 `\Error`；feature 模式
     校验 PNG（`89504e47`）、JPEG（`ffd8`）、WebP（`RIFF....WEBP`）签名。
   - `smoke-mysqlnd.php`：确认 `mysqli` / `mysqlnd` / `mysqlnd_ed25519` /
     `mysqlnd_parsec` 均已加载且 `mysqli_get_client_info()` 可用。
   - `--ri` 检查 xz / fastchart 版本与库版本、mysqlnd 插件模块标题；
     默认 fastchart 的三个编码库必须为 `(not compiled in)`，feature 模式必须
     显示具体版本；smoke 输出不得含 warning / notice。
6. `audit php@8.5` / `php@8.6`：忽略命令因无关组件返回的 exit 1，解析 JSON 中
   四个目标组件，断言选项全部处置、`note` / `stale` 为空，fastchart 三个图像
   feature 为 `available=true`、`default_on=false`。

## 结果

### 首次完整运行

输出：`/tmp/opencode/c2-matrix.out`，开始 `2026-12-25T18:12:52+08:00`，
结束 `2026-12-25T18:38:26+08:00`，日志
`/tmp/opencode/c2-matrix-logs/`。

- 16 个默认合并用例全部 PASS：
  `combined-{7.4,8.0,8.1,8.2,8.3,8.4,8.5,8.6}-{shared,static}`。
- `fastchart` feature 组合：`8.5-static`、`8.6-static` PASS；`8.1-shared`～
  `8.6-shared` 6 个 FAIL。失败来自测试脚本断言而非安装 / 功能：
  - `8.1-shared`：状态断言遍历全部 `deps` 并断言变体为 `[shared]`，PHP 8.1
    配置闭包额外带静态 `libxcrypt`，断言失败；
  - `8.2-shared`～`8.6-shared`：`ldd` 断言要求 `phprt/libpng.so`，实际
    SONAME 为 `phprt/libpng16.so`，断言失败。
  - 对应安装日志均完成 `fastchart` 构建，且 `--ri` / smoke 在手工预检
    （`/tmp/opencode/c2-feature-preflight/`，PHP 8.2 shared）通过。
- `audit-8.5`、`audit-8.6` PASS（JSON：
  `/tmp/opencode/c2-matrix-logs/audit-{8.5,8.6}.json`，stderr
  `audit-{8.5,8.6}.err` 仅列出无关的 redis / 未解压组件，目标组件无报错）。

### 修正断言后重跑

只修正 `test.sh` 中针对 shared feature 的两处断言：
- 依赖断言改为检查必需槽位 `freetype` / `libpng` / `jpeg` / `webp` / `zlib`
  均为 `[mode]` 且 package 集合正确；
- `libpng` 树内库断言改为 `phprt/libpng16.so`，并显式检查 freetype / libpng /
  libjpeg / libwebp 四个树内库。

重跑命令对应输出：`/tmp/opencode/c2-matrix-rerun.out`，开始
`2026-12-25T18:39:08+08:00`，结束 `2026-12-25T18:44:45+08:00`：
`fastchart-features-{8.1,8.2,8.3,8.4,8.5,8.6}-shared` 6/6 PASS。
结合首次运行的 16 个默认用例、2 个 static feature 用例和 2 个 audit，最终
24/24 安装用例 + 2/2 audit 通过。

### 关键证据

- 状态断言：默认模式 `features=[]`；feature 模式 `features=["jpeg","png","webp"]`。
  组件版本 `xz` 1.2.2、`fastchart` 1.9.0、`mysqlnd_ed25519` / `mysqlnd_parsec`
  1.0.2。`--static` 组合下 mysqlnd 插件 mode 为空、仍生成
  `20-mysqlnd_ed25519.ini` / `20-mysqlnd_parsec.ini` 与 `.so`。
- 树内库解析示例（PHP 8.6）：
  - shared `xz.so` → 树内 `liblzma.so.5`；
  - 默认 shared `fastchart.so` → 树内 `libfreetype.so.6`（PNG/JPEG/WebP 未编入）；
  - feature shared `fastchart.so` → 树内 `libfreetype.so.6` / `libpng16.so.16` /
    `libjpeg.so.62` / `libwebp.so.7`；
  - `mysqlnd_ed25519.so` → 树内 `libsodium.so.26`；
    `mysqlnd_parsec.so` → 树内 `libsodium.so.26` + `libssl.so.3` / `libcrypto.so.3`；
  - static `bin/php` 无 liblzma / freetype / png / jpeg / webp 动态依赖。
- `--ri fastchart`：默认模式 FreeType 2.13.3、libpng / libjpeg / libwebp 均
  `(not compiled in)`；feature 模式显示 libpng 1.6.59、libjpeg 3.1.4.1 (turbo)、
  libwebp 1.6.0。
- `audit` 目标组件：
  - `xz`：`--with-xz` = configure；
  - `fastchart`：`--enable-fastchart` = configure；
    `--with-fastchart-libpng|libjpeg|libwebp` = feature，
    `--enable-fastchart-dev` / `--with-fastchart-static-codecs` / `--with-pdfio`
    = ignored；
  - `mysqlnd_ed25519`：`--with-mysqlnd-ed25519` = configure（审计归一化名称）；
  - `mysqlnd_parsec`：`--enable-mysqlnd-parsec` = configure；
  - 四项 `stale=[]`，`note` 为空；`audit` 退出码 1 由无关组件产生，未作为失败。

## 观察项与未测边界

- shared PHP 8.2～8.6 安装日志均出现非致命警告：
  `警告: bin/php 需要 libz.so.1（由 dep:zlib 提供），但该节点的声明闭包没有它；检查 recipe 的 needs`。
  这是包含 `mysqli` / `mysqlnd` 的 shared PHP 构建路径；`ldd` 显示 `bin/php`
  实际解析到树内 `libz.so.1`，static 组合无此警告。本次不改 PHP recipe。
- `mysqlnd_ed25519` 的 `--ri` 输出 `Version => 1.0.1`，而包 / 状态版本为
  1.0.2（上游源码内版本号未同步更新）；`mysqlnd_parsec` 报告 1.0.2。
- 测试脚本的 smoke 日志名只按用例名 + 模式命名，同一合并用例中后一次 smoke
  会覆盖前一次同名日志；脚本在每个 smoke 后立即检查输出与标记，所以不影响
  断言结果。
- 未跑上游 PHPT：`xz` 上游 `xzencode_error_php8.phpt` 在 PHP 8.2 实测
  8 PASS / 1 SKIP / 1 FAIL，失败为测试自身 `Undefined constant "FORCE_DEFLATE"`；
  `fastchart` 529 个测试耗时过大；mysqlnd 插件测试需要真实 MariaDB 服务器。
- 未测：真实 MariaDB 认证联调（ed25519 / parsec 插件实际握手）、ZTS 组合、
  `php-full-ext@8.6` 完整静态安装；未运行 `cargo test`，未恢复已删除的集成测试。

## 日志路径

- 首次矩阵输出：`/tmp/opencode/c2-matrix.out`
- 修正后 feature shared 重跑输出：`/tmp/opencode/c2-matrix-rerun.out`
- 构建日志、`ldd`、`--ri`、smoke、audit JSON / stderr：
  `/tmp/opencode/c2-matrix-logs/`
- 合并安装预检：`/tmp/opencode/c2-trial/`、`/tmp/opencode/c2-trial-static/`；
  feature 预检：`/tmp/opencode/c2-feature-preflight/`
- 以上 `/tmp` 日志为本次运行产物，易失；结论与关键输出已记录在本文件。
