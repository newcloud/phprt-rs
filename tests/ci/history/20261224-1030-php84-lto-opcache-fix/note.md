# 2026-12-24 10:30 PHP 8.4 LTO + shared opcache 修复验证

- 现象：`cargo run -- install php@8.4 --static --lto` 在 shared opcache 链接阶段失败：
  `jit/zend_jit_vm_helpers.c: global register variable follows a function definition`。
- 原因：PHP 7.4–8.5 自带的 libtool 1.5 在共享库链接时丢弃 `-flto` / `-ffixed-*`；
  product libtool 的命令行里虽有这些参数，最终 `gcc -shared` 没有传给编译器。
- 修复：`php_lto_prepare(ctx)` 在 LTO 开启时把 `-flto*|-ffixed-*|-fno-lto` 加入
  PHP 源码 `build/ltmain.sh` 的透传列表，安装后的 `lib/php/build/ltmain.sh` 被
  phpize 复用，旧版 libtool 的共享链接也会带固定寄存器参数。
- 验证：
  - `/tmp/opencode/php84-lto-static`：默认 31 组件 `--lto --static` 构建成功；opcache.so
    链接命令含 `-flto=auto -ffixed-r14 -ffixed-r15`；`php -v` 显示 Zend OPcache，
    `opcache.enable_cli=1` 时 `opcache_get_status(false)["opcache_enabled"]` 为 true；
    `readelf -S opcache.so` 无 `.gnu.lto` 残留。
  - `phprtv3` 项目根：`cargo run -- install php@8.4 --static --lto --offline` 同样成功。
  - `cargo test --bin phprt php_lto_profiles_match_compiler_global_register_rules` 通过。
