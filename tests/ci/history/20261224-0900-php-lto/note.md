# 2026-12-24 09:00 PHP GCC LTO 接入验证

- 目标：验证 PHP 8.6 直接 `lto = "on"` 与 PHP 7.4–8.5 动态 `LDFLAGS` 固定寄存器参数
  （方案 B）在 GCC/GCC 15.3.1、Fedora 43、x86_64 上的最小 CLI 构建；8.4/8.5 也验证
  了方案 C（Makefile `-fno-lto` 排除）作为对照。
- 测试根：`/tmp/opencode/php-lto-test`；`local_build_dir=/home/z/testphp/build`，
  `opt_dir=/home/z/testphp/phprtv3/.phprt/opt`，`download_dir=/home/z/testphp/downloads`。
- 8.6 结果：最小 CLI `install php@8.6 --lto --sapi cli --disable-default-component all --offline`
  成功；configure 有 `checking whether to enable global register variables support... yes`，
  链接命令自动含 `-ffixed-r14 -ffixed-r15`；`bin/php -v`、json_encode、opcache 正常；
  `readelf -S bin/php` 无 `.gnu.lto` 残留。
- 8.4/8.5/7.4 结果：相同最小 CLI 构建在方案 B 下均成功；链接命令含 `-ffixed-r14 -ffixed-r15`，
  `bin/php -v` 正常，无 `.gnu.lto` 残留；7.4 额外缺少 opcache 全局寄存器文件不影响。
- 方案 C 对照：8.4 仅需给 `Zend/zend_execute.c` 追加 `-fno-lto`（8.4 源码没有
  `ext/opcache/jit/zend_jit_vm_helpers.c`），构建可运行，但 VM 执行器不参与 LTO，
  未采用。
- 8.6 shared 扩展：`install php@8.6 --lto ... --component 'redis=mode:shared' --reinstall`
  成功（注：本地缓存目录曾把 redis 放在 downloads/redis，测试临时建了
  downloads/php-redis 软链）；`php -m` 有 redis，`php --ri redis` 正常，redis.so 无
  `.gnu.lto` 残留。
- 未测：8.0–8.3 全系列构建、非 x86_64 架构、Clang LTO、PHP 默认 Bundle 开启 LTO、
  默认组件完整矩阵。
- 可能问题：方案 B 当前只针对 GCC 配方；未来接入 Clang LTO 时需按编译器族区分，
  避免把 GCC `-ffixed-*` 传给 Clang。
