# --toolchain clang 默认用 lld（OCI，Fedora 43）

`--toolchain clang` 表示一整套 LLVM 工具链：`packages/toolchain.toml` 的
`[compilers.clang]` 加了 `linker = "lld"`，Linker 选择顺序改为
`--linker` > 编译器族自带的 `linker` > bundle `[toolchain]` > `system`。
工具链自带的 Linker 是硬要求，缺 `ld.lld` 时报缺命令，不回退 GNU ld。

背景：clang + GNU ld（LLVMgold）做 ThinLTO 编 php-full-ext@8.5（ZTS + 静态）时，
`ld.bfd` 报 `_tsrm_ls_cache: TLS definition ... mismatches non-TLS reference`。
原因是 LLVM 后端给只在 `llvm.assume` / `unreachable` 条件里读过的 hidden TLS 变量
留下 `NOTYPE` 未定义符号（`RETURN_THROWS()` 里的 `ZEND_ASSERT(EG(exception))`）；
同一批对象用 lld 链接通过。所以撤掉了另一个 agent 在 `php-8.5/_profile.star` 里关闭
`ZEND_ASSUME` 的补丁。

本脚本：OCI 实例自动装 clang / llvm / lld，不写 `--linker` 编 php-full-ext@8.5
`--static --toolchain clang --lto`，检查 plan 的 linker 为 `lld`（source=toolchain）、
产品链接带 `-fuse-ld=lld`、PHP 为 ZTS、ldap / zip / xlswriter 可用。

结果：PASS（2026-12-30）。`PHP 8.5.14 (cli) (ZTS)`，111 个模块；plan 的 linker
`value=lld source=toolchain`，Product LTO `plugin=lld`；产品日志 3 处 `-fuse-ld=lld`；
`zend_portability.h` 保持上游 `__builtin_assume`。编译 17 个、复用 35 个。

OCI 里暴露出三个此前靠宿主环境掩盖的 dep 问题，已修：
- librdkafka：lld 默认拒绝版本脚本里的未定义符号 `rd_ut_coverage_check`
  （只在 ENABLE_CODECOV 时编译）；加 `--LDFLAGS=-Wl,--undefined-version`。
- librdkafka：镜像没有 `which`，mklove 的 `$(which install)` 为空，`make install` 失败；
  `tools = ["which"]`，`images.toml` 加映射。
- libedit：`CPPFLAGS` 只给了 `include/ncurses`，`ncurses.h` 里的
  `<ncurses/ncurses_dll.h>` 一直落到宿主 `ncurses-devel`；补 `-I{dep:ncurses}/include`。
