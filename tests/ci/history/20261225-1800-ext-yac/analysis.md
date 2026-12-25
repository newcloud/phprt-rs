# PECL yac 3.0.3 接入分析

参考 static-php-cli `94b63a7` 的 `config/pkg/ext/ext-yac.yml`（旧方案中的
`fastlz` dep / `igbinary` feature 描述已按 3.0.3 实际源码修正）；
源码缓存位于 `/home/z/testphp/downloads/php-yac/yac-3.0.3.tgz`。

## 来源与版本

| 项 | 值 |
| --- | --- |
| 扩展 | `yac` 3.0.3（PECL `yac`） |
| 扩展地址 | `https://pecl.php.net/get/yac-3.0.3.tgz` |
| 扩展 sha256 | `6a821950d00b65b9473fd3dfd79d2fc88d21a537f92dcbd4f375867e475bc7a4` |
| PHP 要求 | `package.xml` 最低 PHP 7.0.0；按项目系列覆盖 PHP 7.4～8.6 |
| 依赖 | 无外部依赖；3.0 起随包 `compressor/lz4/lz4.c`，不再使用 FastLZ |

归档根为 `yac-3.0.3/`；`source.toml` 的 upstream 取
`https://pecl.php.net/rest/r/yac/allreleases.xml` 的 stable 版本。

## 上游源码与构建分析

- `config.m4` 只有 `--enable-yac`、`--enable-debug`、`--with-system-lz4`：
  - `--enable-yac` 为扩展开关；
  - `--enable-debug` 打开 Yac 调试插桩，发布构建不启用；
  - 默认编译随包 `compressor/lz4/lz4.c`；`--with-system-lz4` 才会改用系统 LZ4，
    本项目不接入，记 `ignored`。
- 3.0.3 已移除 FastLZ 与 JSON / MsgPack / igbinary serializer，因此不新增
  `fastlz` dep，也不暴露 `igbinary` feature；`--enable-debug` / `--with-system-lz4`
  合计为 recipe 的全部 ignored 选项，`audit` 后 `features` 与 `stale` 均为空。
- 默认 `yac.enable_cli=0`；CLI 下未带 `-d yac.enable_cli=1` 时 `new Yac()` 抛
  `Exception: Yac is not enabled`，烟测与 PHPT 显式打开该开关。
- static fold 问题与补丁：
  - 静态折叠进 PHP 时不定义 `HAVE_CONFIG_H`，也没有 phpize 生成的 `config.h`；
    `yac` 的 7 个底层源码文件在 `#ifdef HAVE_CONFIG_H` 分支后没有其他配置头兜底，
    导致 storage 看不到 PHP 顶层 `main/php_config.h` 中的
    `HAVE_SHM_MMAP_ANON` / `HAVE_SSE_CRC32`，编译报
    `#error(no builtin shared memory supported)` 与 `yac_shared_memory_handler`
    未声明。
  - recipe `prepare` 对 `yac.c`、`serializer/yac_serializer.c`、
    `storage/yac_storage.c`、`storage/yac_storage.h`、`storage/yac_atomic.h`、
    `storage/allocator/yac_allocator.h`、`storage/crc/yac_crc32.c` 的
    `#ifdef HAVE_CONFIG_H` 分支后补 `#else #include "php_config.h" #endif`；
    以 `grep -q 'phprt: php_config.h' storage/yac_storage.c` 保证幂等，shared
    分支不变。即使工作区残留 shared phpize 生成的 `config.h`，静态构建也统一读取
    PHP 顶层 `php_config.h`。
- 组件 recipe：
  - `packages/components/php/yac/yac.star`：`modes = ["static", "shared"]`、
    `modules = ["yac"]`、`tools = [tool("autoconf", min = "2.68")]`、
    `configure = ["--enable-yac"]`、ini `20-yac.ini`；
  - 无 `needs` / `deps`，因此各 Bundle 不增加 `[deps]`；
  - compat `3.0` 覆盖 PHP 7.4、8.0～8.6。

## 功能验证

- 最小安装矩阵 `test.sh`：PHP 7.4～8.6 各 shared + `--static`，16/16 通过
  （日志 `/tmp/opencode/yac-matrix-logs/`，矩阵输出 `/tmp/opencode/yac-matrix.out`）。
- 烟测 `smoke.php`：以 `-d yac.enable_cli=1 -d yac.compress_threshold=1024`
  运行；检查 `yac` 已加载、`YAC_VERSION === "3.0.3"` 与常量
  `YAC_MAX_KEY_LEN` / `YAC_MAX_VALUE_RAW_LEN` / `YAC_MAX_RAW_COMPRESSED_LEN`；
  覆盖 `set` / `get` / `add` / `delete` / 多键操作 / 前缀 / `has` / `info` /
  `dump`、数组 / `stdClass` / 命名类 / 二进制 / 标量往返、超过压缩阈值的大文本
  往返、替换、`flush`、超长前缀抛异常；无 warning / notice，输出
  `yac smoke ok`。
- 上游 PHPT：70 个文件，每个系列每种模式均为 61 PASS / 9 SKIP / 0 FAIL。
  9 个 SKIP 原因：`017` / `028` / `042` 需要 `pcntl`；`018` / `019` / `020` /
  `061` 需要未启用的 JSON / MsgPack / igbinary serializer；`012` 需要未启用的
  functional API；`068` 仅 debug 构建运行。
- `--ri yac`：`yac support => enabled`、`Version => 3.0.3`、
  `Shared Memory => mmap`；默认 CLI gating 输出 `Yac is not enabled`。
- shared：`etc/conf.d/20-yac.ini` 存在，`yac.so` 的 `ldd` 只依赖 `libc`
  （无 `liblz4.so`），`php -m` 包含 `yac`。
- static：无 `20-yac.ini`，`php -n -m` 包含 `yac`，`bin/php` 的 `ldd` 不含
  `liblz4` 且无 not found，`php -n --ri yac` 与烟测正常。
- `audit php@8.5` / `php@8.6`：`component:yac` 的 `--enable-yac` 为 configure，
  `--enable-debug` / `--with-system-lz4` 为 ignored，`stale` 与 `features` 为空。
- 额外组合：PHP 8.5.14 NTS + clang 21.1.8 + LTO（`--thread-safety nts
  --toolchain clang --lto`），shared 与 `--static` 分别安装并运行同一 smoke，
  均通过；输出 `PHP 8.5.14 (cli) ... (NTS)`，`.comment` 含 clang 21.1.8，
  static `php -n` 正常加载并运行。

## 落点

- 新增 `packages/components/php/yac/{package.toml,source.toml,yac.star}`；
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加
  `yac = "3.0"`，full-ext `[default_components]` 加入 `yac = {}`；
  `php-full-ext@8.6` 默认 79 个扩展、30 个外部扩展；外部组件共 44 个；
- 测试记录 `tests/ci/history/20261225-1800-ext-yac/`；
  clang LTO 验证树 `/tmp/opencode/yac-clang-lto-85/` 与
  `/tmp/opencode/yac-clang-lto-85-static/`。
- 未测 / 边界：未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；不运行
  `cargo test`，未恢复已删除的集成测试；C2 余下四项完整矩阵继续暂停。
