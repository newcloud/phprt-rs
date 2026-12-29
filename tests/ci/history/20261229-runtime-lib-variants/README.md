# runtime-lib --lib-variant / --deps-variant 实测（2026-12-29）

命令：`phprt install --type=runtime-lib openssl@3.5 --feature apps,zlib [组合] --no-refresh`，
fedora43 宿主，gcc 15.3.1。日志：`log`（默认）、`loglibvariantstatic`、`logdepsvariantstatic`、
`loglibvariantstaticdepsvariantstatic`。

| 组合 | openssl lib | zlib 条目 | `libcrypto.so.3` NEEDED | `bin/openssl` NEEDED | 检查 |
|---|---|---|---|---|---|
| 默认 | `.so` | `libz.so` | libz.so.1, libc | libssl, libcrypto, libz, libc | 通过 |
| `--lib-variant static` | `.a` | `libz.so` | - | libz.so.1, libc | 通过 |
| `--deps-variant static` | `.so` | `libz.a` | libc（zlib-ng 已链进） | libssl, libcrypto, libc | 通过 |
| 两者都 static | `.a` | `libz.a` | - | libc | 通过 |

zlib 是否链进：产物里都能找到 zlib-ng 版本串 `1.3.1.zlib-ng`；`--deps-variant static` 的
`libcrypto.so.3` 没有 deflate/inflate 未定义符号（默认组合有 6 个），NEEDED 也没有 libz。

## 和产品一起装：`deps-variant:static` + 产品 `--static`

`log-product-static`：`install php@8.5 --static --runtime-lib 'libvips@8.19=deps-variant:static'
--dep libffi=variant:shared --dep pcre2=variant:shared --dep zlib=variant:shared`，成功（22 个编译）。

- 不加三个 `--dep` 时报「共用的依赖必须两边都是 shared」，列出 libffi / pcre2 / zlib。
- `lib/phprt` 只有 libffi、libpcre2-8、libz、libvips；glib / expat 链进 `libvips.so`（导出 4084 个
  `g_*` 符号），`libvips.so` NEEDED 只有 pcre2 / ffi / z / m / gcc_s / c，RPATH `$ORIGIN`。
- `bin/php` NEEDED libz / libpcre2-8 / libffi（和 libvips 共用同一份）。
- FFI：`vips_init` 返回 0，`vips_version_string()` 为 `8.19.0`；PCRE 10.49 JIT enabled。
- `scheme` 导出 `--runtime-lib libvips@8.19=deps-variant:static`；state `deps_variant: "static"`。
