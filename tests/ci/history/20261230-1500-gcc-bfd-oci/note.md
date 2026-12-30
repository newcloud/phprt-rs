# --toolchain gcc 默认用 bfd（OCI，Fedora 43）

Linker 改为按工具链生成组合：`[compilers.gcc] linker = "bfd"`、
`[compilers.clang] linker = "lld"`，`--linker` 强制指定；Platform Bundle 不再配置
Linker（`[toolchain] linker` / `linker_fallback` 加载时报错）。

clang + lld 已由 `20261230-1230-clang-lld-oci` 验证。本脚本验证 gcc 这一侧：
新根、新实例，不写 `--linker` 编 php-full-ext@8.5 `--static --toolchain gcc --lto`，
检查 plan 的 linker 为 `bfd`（source=toolchain）、产品链接带 `-fuse-ld=bfd`、
PHP 为 ZTS、ldap / zip / xlswriter 可用。同时覆盖 librdkafka 的
`--undefined-version`、`which`、libedit 头文件路径三处修改在 gcc 下不回归。

结果：PASS（2026-12-30）。新根全量编译 52 个、复用 0 个；`PHP 8.5.14 (cli) (ZTS)`，
111 个模块；plan 的 linker `value=bfd source=toolchain`，Product LTO `family=gcc`
（`liblto_plugin.so`）；产品日志 3 处 `-fuse-ld=bfd`。librdkafka（带
`-Wl,--undefined-version`）、libedit（补 `-I{dep:ncurses}/include`）在 gcc + bfd 下通过。
