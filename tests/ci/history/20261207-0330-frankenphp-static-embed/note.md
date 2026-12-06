2026-12-07 03:30 FrankenPHP 支持 shared / static embed 自动判断

背景：`--php-path` 之前只认 `lib/libphp.so`，指向 `--sapi cli,embed-static` 的 PHP 树
时直接报 `PHP 没有 embed`。FrankenPHP 上游本身支持 static libphp.a，只是 phprt 这条
外部 PHP 树流程没实现。

改动：
- `src/domain/frankenphp.rs`：`lib/libphp.so` 或 `lib/libphp.a` 任意一个存在即可；
  两个都有时优先 shared。错误信息列出两种 embed。
- `recipes/products/frankenphp/1.14.star`：MAKE 按 `$PHP/lib/libphp.so` 是否存在
  选择链接方式。
  - shared：`php-config --ldflags --libs` + `-L$PHP/lib`。
  - static：显式 `libphp.a` + `php-config` 带出的静态依赖，外层套
    `-Wl,--start-group ... -Wl,--end-group`，避免静态库顺序问题。
- 文档：`docs/manual/PHP.md`、`docs/design/DOMAIN.md`、`docs/manual/USER.md`。

验证（PHP 树为 PHP 8.6.0 ZTS + `--sapi cli,embed-static` + `--static`）：
- `cargo run -- install frankenphp@1.14 --php-path=./.phprt/php-8.6.0` 退出码 0。
- 生成的 `frankenphp` 约 94 MB。
- `ldd` 不含 `libphp`；`libwatcher-c.so` / brotli 仍从 `lib/phprt` 动态加载。
- `frankenphp php-cli -v` 输出 `PHP 8.6.0 (cli) ... (ZTS)`。
- `frankenphp php-cli -r '...'` 输出 `8.6.0 ZTS`。

日志：`/tmp/opencode/fphp-static.log`

没测：
- 同一路径下从 shared 切 static（或反向）的增量行为；按文档需要 `--reinstall`。
- 只装 shared embed 的 ZTS PHP 树（当前机器上的 shared 备份是 NTS，未重建）。
