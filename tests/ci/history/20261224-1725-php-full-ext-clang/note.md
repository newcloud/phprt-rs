# Clang 构建 PHP 8.5 full-ext 静态扩展（2026-12-24）

命令：

```bash
cargo run -- install php-full-ext@8.5 --static --reset --sapi cli \
  --toolchain clang --no-lto --no-lto-build-environment
```

原失败：`ext/opentelemetry/otel_observer.lo` 和 `opentelemetry.lo` 的 make 失败。
PHP 8.5 的 configure 在 Clang 下仍把 `-Wlogical-op`、`-Wduplicated-cond`、
`-Wimplicit-fallthrough=1` 当成可用选项写进 CFLAGS；opentelemetry 的 config.m4
又给自身 CFLAGS 加 `-Werror`，导致 Clang 把未知告警选项报成错误，并且其
`-Wstrict-prototypes` 比 GCC 严格，连无原型旧式函数定义也会报错。

修复：

- `packages/product/php-{7.4,8.0,8.1,8.2,8.3,8.4,8.5,8.6}/_profile.star`：
  `CLANG_WARNING_PREPARE` 在 `$CC` 含 `clang` 时把 Zend.m4 / configure 中三个
  GCC 专用告警选项的赋值改为空操作；在 buildconf 之前执行，同时覆盖预生成
  configure 与重生成 configure。
- `packages/components/php/opentelemetry/opentelemetry.star`：
  组件 prepare 在 Clang 下去掉 config.m4 的 `-Werror`。

验证结果：完整安装成功；`php -v` 为 PHP 8.5.14 (cli) ZTS；`php -m` 可看到
fastchart、mongodb、opentelemetry、parallel、swoole、uuid；state 记录
`compiler.family=clang`。
