2026-12-25 C3 第八项：接入 PECL yac 3.0.3。

源码分析与实现：
- 来源 `https://pecl.php.net/get/yac-3.0.3.tgz`，sha256
  `6a821950d00b65b9473fd3dfd79d2fc88d21a537f92dcbd4f375867e475bc7a4`；
  upstream `https://pecl.php.net/rest/r/yac/allreleases.xml` 取 stable；
  缓存 `/home/z/testphp/downloads/php-yac/yac-3.0.3.tgz`。
- 3.0.3 使用随包 `compressor/lz4/lz4.c`，已移除 FastLZ 与
  JSON / MsgPack / igbinary serializer；因此无外部依赖，不新增 `fastlz` dep
  或 `igbinary` feature。`config.m4` 仅 `--enable-yac`、`--enable-debug`、
  `--with-system-lz4`；recipe 固定 `--enable-yac`，后两项记 ignored。
- `packages/components/php/yac/`：
  - `package.toml` 无 deps，compat `3.0` 覆盖 PHP 7.4、8.0～8.6；
  - `yac.star`：`modes = ["static", "shared"]`、`modules = ["yac"]`、
    `tools = [tool("autoconf", min = "2.68")]`、`configure = ["--enable-yac"]`、
    ini `20-yac.ini`；
  - `prepare` 为静态折叠补配置头兜底：在 `yac.c`、`serializer/yac_serializer.c`、
    `storage/yac_storage.c`、`storage/yac_storage.h`、`storage/yac_atomic.h`、
    `storage/allocator/yac_allocator.h`、`storage/crc/yac_crc32.c` 的
    `#ifdef HAVE_CONFIG_H` 分支后补 `#else #include "php_config.h" #endif`，
    并用 `grep -q 'phprt: php_config.h' storage/yac_storage.c` 保证幂等。
    原因是静态折叠不定义 `HAVE_CONFIG_H`，底层文件看不到 PHP 顶层
    `php_config.h` 中的 `HAVE_SHM_MMAP_ANON` / `HAVE_SSE_CRC32`，会报
    `#error(no builtin shared memory supported)`；shared phpize 分支不变，
    即使工作区残留 shared `config.h` 也不影响静态构建。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加
  `yac = "3.0"`，full-ext `[default_components]` 加入 `yac = {}`；无新增
  `[deps]`。`php-full-ext@8.6` 为 79 个默认扩展、30 个外部扩展，外部组件总数
  44 个。

验证结果：
- 最小矩阵 `test.sh`：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 各 shared +
  `--static`，16/16 PASS（日志 `/tmp/opencode/yac-matrix-logs/`，输出
  `/tmp/opencode/yac-matrix.out`）。
  - 烟测 `smoke.php` 覆盖版本/常量、`set`/`get`/`add`/`delete`/多键/前缀/
    `has`/`info`/`dump`、数组/`stdClass`/命名类/二进制/标量往返、压缩阈值
    大文本往返、替换、`flush`、超长前缀抛异常，无 warning / notice，
    `-d yac.enable_cli=1 -d yac.compress_threshold=1024` 输出 `yac smoke ok`。
  - 默认 CLI 下 `new Yac()` 抛 `Yac is not enabled`，确认 `yac.enable_cli=0`
    的 gating。
  - 上游 PHPT 每系列每模式 70 个中 61 PASS / 9 SKIP / 0 FAIL；skip 为
    `pcntl` 缺失（017/028/042）、serializer 未启用（018/019/020/061）、
    functional API 未启用（012）、仅 debug 构建（068）。
  - shared：`etc/conf.d/20-yac.ini` 存在，`yac.so` 仅依赖 `libc`（无外部
    `liblz4.so`），`php -m` 含 `yac`；`--ri yac` 显示 `Version => 3.0.3`、
    `Shared Memory => mmap`。
  - static：无 `20-yac.ini`，`php -n -m` 含 `yac`，`bin/php` 不链接 `liblz4`，
    `php -n --ri yac` 与 smoke 正常。
  - 8.5 / 8.6 `audit`：`component:yac` 的 `--enable-yac` 为 configure，
    `--enable-debug` / `--with-system-lz4` 为 ignored，`stale` / `features`
    为空。
- 额外组合：PHP 8.5.14 NTS + clang 21.1.8 + LTO（`--thread-safety nts
  --toolchain clang --lto --sapi cli`）shared 与 `--static` 最小安装并运行
  smoke，均通过；`PHP 8.5.14 ... (NTS)`，`.comment` 含 clang 21.1.8。
- 未测 / 边界：未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体；没有运行
  `cargo test`，未恢复已删除的集成测试；C2 余下四项完整矩阵继续暂停。
