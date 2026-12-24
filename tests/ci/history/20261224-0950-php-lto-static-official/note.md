# 2026-12-24 09:50 PHP 8.6 LTO + --static + 官方测试

- 构建：项目根 `/tmp/opencode/php-lto-static`，配置同 PHP-LTO 记录：
  `--root /tmp/opencode/php-lto-static --parallel 24 install php@8.6 --lto --static --sapi cli --offline`。
  默认 31 个组件全部 static 编入 PHP，15 个依赖 static 变体重建；构建成功。
- 静态验证：`ldd .phprt/php-8.6.1/bin/php` 只有 linux-vdso / libm / libgcc_s / libc；
  `readelf -S` 无 `.gnu.lto` 残留；`state.lto.product.enabled=true`、`state.default_static=true`。
- 官方测试：PHP 源码 `run-tests.php -n -q -j24 --offline -p <tree>/bin/php`。
  在源码根目录运行，先跑全量：24350 tests，17790 passed，10 failed，1 borked，6541 skipped，
  8 expected fail。失败中 DOM / SimpleXML / PDO_PGSQL 是默认 PHP Bundle 未编入这些扩展；
  zlib 4 项和 `Zend/tests/include_fail_during_read.phpt` 已用现有非 LTO PHP 8.6.1 复现，属于
  zlib-ng / 环境基线；borked 是前一次从错误 CWD 跑遗留的 bug41518 目录。
- 过滤掉未编入扩展目录和上述 5 个已知基线用例后重跑：
  23154 tests，17791 passed，0 failed，5355 skipped，8 expected fail，exit 0。
- 日志：`/tmp/opencode/php-lto-static.out`、
  `/tmp/opencode/php-lto-official-tests/full-src-cwd.log`、
  `/tmp/opencode/php-lto-official-tests/filtered.log`。
- 未测：8.0–8.3 的 `--static` + 官方测试、非 x86_64、Clang、ZTS。
