# 2026-12-24 11:20 PHP 8.5 --static --lto + uuid 最小验证与 LDFLAGS 修复

- 目标：验证 PHP 8.5 `--static --lto` 与静态折叠组件（`uuid`）。
- 命令（在 `/home/z/testphp/phprtv3` 根复用 `.phprt/opt`）：
  `phprt install php@8.5 --disable-default-component all --component uuid --static --lto --sapi cli --no-refresh --offline`
  （因已有方案不同使用 `--reinstall` 备份旧树）。
- 发现的问题：PHP 7.4～8.5 的 `php_lto_profile` 用
  `extend_profile(PROFILE, env = {"LDFLAGS": fixed})` 注入 `-ffixed-*`，而
  `build.rs` 应用 profile env 时直接覆盖 `build_env` 生成的 `LDFLAGS`（含依赖前缀的
  `-L`）。结果是：
  - static fold 组件 `config.m4` 的 `PHP_CHECK_FUNC_LIB` 找不到树内库（`uuid_type` /
    `uuid_variant` / `uuid_time` 未定义，扩展缺少这些函数）；
  - 带传递静态库的依赖（如 libzip → bzip2/xz/zstd）可能回退链接宿主 `.so`。
- 修复：`src/build.rs` 应用 profile env 时对 `LDFLAGS` 改用 `append_env`，保留
  `build_env` 的依赖 `-L` 搜索路径，再追加 profile 的链接标志。
- 复测结果：
  - 构建成功，`state.lto.product.enabled=true`、`state.default_static=true`；
  - `ldd .phprt/php-8.5.14/bin/php` 只有 linux-vdso / libm / libgcc_s / libc；
  - `readelf -S` 无 `.gnu.lto`；
  - `php -n -m` 含 `uuid`；`uuid_create` / `uuid_is_valid` / `uuid_compare` /
    `uuid_type` / `uuid_variant` / `uuid_parse` / `uuid_unparse` / `uuid_time` 全部可用，
    `/tmp/opencode/uuid-smoke.php` 通过。
- 日志：`/tmp/opencode/php85-lto-uuid-min-install.log`、
  `/tmp/opencode/uuid-smoke.php`；此前的完整默认组件 LTO 构建
  `/tmp/opencode/php85-lto-uuid-install.log` 也暴露了同一现象，供对照。
- 未测：PHP 7.4～8.4 的 `--static --lto` 与官方 PHPT 测试、非 x86_64。
