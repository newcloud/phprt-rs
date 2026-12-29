一次性记录，不作实施依据；现行行为见 `docs/manual/PHP.md` §4.4 和
`docs/design/CONTRACT.md` 的 `runtime_libs`。

# runtime_libs 测试版：vips（libvips 8.19.0）供 PHP FFI 加载

2026-12-28 按 `test.sh` 的步骤分别手工跑过（三个临时根 `/tmp/opencode/vips-pl`、
`vips-so`、`vips-st`），结果：

- product-local：`add php@8.5 vips` 后 `lib/phprt` 有 libvips / glib 五个库 / expat /
  pcre2 / libffi；`FFI::cdef(..., "libvips.so.42")` 输出 `8.19.0`，`LD_DEBUG=libs`
  显示从 `lib/phprt` 加载。`remove php@8.5 vips --force` 后这些库和 state 里的
  `vips` / `libvips` / `expat` / `glib` 条目都没了，ffi 仍加载。
- shared-opt：`install php@8.5 --component vips`，`bin/php` 的 DT_RPATH 末尾有
  expat / glib / libffi / libvips / pcre2 的 opt `lib`；FFI 输出 `8.19.0`，从 opt 加载。
- `--static`：`bin/php` 只 NEEDED libc / libm / libgcc_s，`lib/phprt` 仍有 libvips
  闭包，FFI 输出 `8.19.0`。
- `plan php@8.5 --component 'vips=mode:shared'` 报“运行时库组件……不能写 mode:”。

## 依赖隔离（opt 里每个 ELF 单独 ldd）

`check-opt-isolation.py <项目根> .phprt/php-8.5.14`：读产品树的 `.phprt-deps.json`，
遍历本实例用到的 opt dep 前缀里所有非软链 ELF，清空 `LD_LIBRARY_PATH` 跑 `ldd`；
凡是某个 dep 提供的 SONAME，必须解析到那个 dep 的前缀。

- 修之前（vips-so）：19 个前缀、36 个动态 ELF、违规 20 条（glib 同包库落 /lib64、
  libssl → /lib64/libcrypto.so.3 等）。
- dep 构建期 rpath 最前面加自己的 `<prefix>/lib:lib64` 后：剩 2 条，都是 sqlite →
  /lib64/libz.so.1（sqlite recipe 没声明 zlib，上游无条件探测链接 -lz）；sqlite 补
  `needs = ["zlib"]` 后 vips-so、vips-pl 都是违规 0 条。
