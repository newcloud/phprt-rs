2026-12-24 C3 第三项：接入 PECL xlswriter 3.0.0。

源码分析与实现：
- 来源 `https://pecl.php.net/get/xlswriter-3.0.0.tgz`，sha256
  `a17986ad5ac09529513fc59b2871ca2b53eaec1c2c55cf00be60a292e85ade73`；缓存在
  `/home/z/testphp/downloads/php-xlswriter/xlswriter-3.0.0.tgz`。
- 3.0.0 随包 libxlsx writer/reader、expat 和 minizip，不依赖外部 libxlsxwriter /
  libxlsxio / expat；reader 无条件编译，旧的 `--enable-reader` 和
  `--with-libxlsxwriter` 已移除；`config.m4` 只有 `--with-xlswriter` 与
  `--with-openssl[=DIR]`（后者仅替换 worksheet MD5），`--enable-debug` 归 ignored。
- `packages/components/php/xlswriter/`：
  `modes = ["static", "shared"]`、`needs = ["zlib"]`、configure
  `--with-xlswriter`、ini `20-xlswriter.ini`；compat 3.0 = PHP 7.4～8.6。
  `package.toml` 声明 `zlib = ["1.3"]` 与可选 `openssl = ["1.1.1", "3.0", "3.5", "4.0"]`。
- `prepare` 给 `config.m4` 注入
  ``PHP_ADD_LIBRARY_WITH_PATH(z, `pkg-config --variable=libdir zlib 2>/dev/null`, XLSWRITER_SHARED_LIBADD)``，
  在 configure 时按 `PKG_CONFIG_PATH` 解析 shared/static 各自树内 zlib 前缀。首个实现
  在 `prepare` 写死 `{dep:zlib}` 路径，组件源码跨变体复用后 PHP <= 8.2 static 会链接
  系统 `/lib64/libz.so.1`；改成 pkg-config 现算后修复。
- PHP 8.6：`php_idate()` 改为 `bool php_idate(char, time_t, bool, int *result)`；
  `prepare` 给 `kernel/common.c` 插入 `xlswriter_idate()` 包装（8.6 用新签名，旧系列
  宏回退），带 `phprt: php 8.6 php_idate` 幂等标记。
- 可选 `openssl` feature（默认关闭）needs `openssl`，configure 传
  `--with-openssl={dep:openssl}`。
- Bundle：`xlswriter = "3.0"` 写入 7.4～8.6 `php@` / `php-full-ext@` 顶层线和
  `php-zts-embed@8.6`；full-ext `[default_components]` 加入 `xlswriter`（8.6 默认扩展
  数 74，外部扩展 25）；`scripts/check-bundles.py` 通过。

验证结果：
- 最小矩阵 `test.sh`：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 各 shared + `--static`，
  16/16 通过（日志 `/tmp/opencode/xlswriter-matrix-logs2/`，矩阵输出
  `/tmp/opencode/xlswriter-logs/matrix-run2.out`）。
  - 烟测（`smoke.php`）：两个 sheet、字符串、整数/浮点、`computeFormula(true)` 的
    `=SUM(B2:B3)` 缓存结果 170.5，`openFile/openSheet/getSheetData` 读回逐格比对；
    `--ri xlswriter` 显示 3.0.0 与 `bundled libxlsx reader => enabled`。
  - shared：`etc/conf.d/20-xlswriter.ini` 存在，`xlswriter.so` 的 `libz.so.1` 解析到
    树内 `lib/phprt`，无宿主 zlib。
  - static：无 ini，`php -n -m` 有 xlswriter，`ldd bin/php` 无 libz（7.4/8.0/8.1/8.2
    在修复 pkg-config 定位后同样只依赖基础 libm/libgcc_s/libc）。
  - 8.5 / 8.6 `audit`：`component:xlswriter` 的 `--with-xlswriter`=configure、
    `--with-openssl`=feature、`--enable-debug`=ignored，`stale` 为空。
- 可选 feature 与共存 `test-openssl.sh`（PHP 8.5，日志
  `/tmp/opencode/xlswriter-openssl-logs/`）：
  - `xlswriter=feature:[openssl]` shared：`xlswriter.so` 链接树内 `libcrypto.so.3` 和
    `libz.so.1`，烟测通过；
  - `xlswriter=feature:[openssl]` `--static`：烟测通过，`bin/php` 不动态链接
    libz/libcrypto；
  - `--static --component xlswriter --component openssl`：PHP openssl 扩展与随包 md5
    静态共存编译、加载通过，未出现 MD5_Init/MD5_Update/MD5_Final 重名，烟测通过。

未测 / 边界：
- 未跑 `php-full-ext@8.6` 完整静态安装和 ZTS 变体（按方案只做 bundle 检查与最小矩阵）；
- 可选 openssl feature 只测了 PHP 8.5，未逐系列跑；
- 没有运行 `cargo test`，未恢复已删除的集成测试；C2 完整矩阵继续暂停。
