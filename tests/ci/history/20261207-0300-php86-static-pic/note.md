2026-12-07 03:00 修复 `install php@8.6 --static` 的静态库链接错误

现象：`cargo run -- install php@8.6 --static` 在链接 `libphp.la`（embed SAPI 的
`libphp.so`）时失败：

```text
relocation R_X86_64_32 against `.rodata.str1.1' can not be used when making a shared object
```

原因：`--static` 下依赖只产 `.a`，但没有按 PIC 编译；PHP 的 embed SAPI 仍产出
`libphp.so`，把非 PIC 的静态库链进共享库就会报错。`libxml2` 之后还发现
`libsodium` 的 configure 会在 `-fPIC` 后追加 `-fPIE`，同样不能链进共享库。

修复：
- `src/build.rs`：`static` / `static+shared` 的 dep 在 `CFLAGS` / `CXXFLAGS`
  追加 `-fPIC`；shared-only 不加。
- `recipes/dep/libsodium.star`：configure 加 `--disable-pie`。
- 文档同步：`docs/manual/USER.md`、`docs/design/CONTRACT.md`。

验证：
- `cargo run -- install php@8.6 --static` 退出码 0。
- 9 个依赖前缀里只有 `.a`：openssl、libcurl、libffi、libxml2、oniguruma、
  sqlite、libsodium、zlib-ng-compat、libzip。
- `ldd bin/php` 不再出现上述依赖；`libphp.so` 的 NEEDED 只有 libm / libgcc_s / libc。
- `php -v`、`php -m` 正常；curl / libxml / openssl / sodium / sqlite3 / zlib / zip
  都加载成功；OpenSSL、curl、SQLite 版本可查。
- `state.json` 里 9 个 dep 的 `build_type` 都是 `static`，`default_static = true`。

日志：
- `/tmp/opencode/php86-static-pic.log`：首次失败（libxml2）
- `/tmp/opencode/php86-static-pic2.log`：修 libsodium 后的成功构建

没测：
- `--static` + gd / libimagequant（本次只跑默认组件）。
- nginx、FrankenPHP。
- 非 x86_64 平台。
