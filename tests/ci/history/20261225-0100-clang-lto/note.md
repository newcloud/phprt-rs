# Clang LTO 验证（2026-12-24）

| 产品 | 环境 | 结果 |
| --- | --- | --- |
| nginx 1.31.11 | Debian 13 构建实例（state 沿用的 OCI 实例），clang 19.1.7 | 构建和运行通过，但**最终链接没有做 LTO**：nginx 的 configure 不读 `LDFLAGS`，`objs/nginx` 链接命令缺 `-flto=thin`，fat 对象按原生代码链接。修复见 `../20261225-0300-lld-lto-strip/` |
| PHP 8.5.14 CLI | Fedora 43 宿主，clang 21.1.8，`--lto` | 通过：49 个模块，mbstring UTF-16 / base64 / crc32 运行正常；未注入 `-ffixed-*` |
| GreatSQL 8.4.4-5 | Fedora 43 宿主，`lto = "self"`（上游 `-flto`，Clang 下 full LTO），`--parallel 8` | 通过：初始化数据目录、启动、`select version()` |

## PHP 的 ifunc 崩溃

首次 PHP 构建在最终链接 `sapi/cli/php` 时 `ld.bfd` 段错误，栈在
`LLVMgold.so → llvm::lto::LTO::run → computeDeadSymbolsAndUpdateIndirectCalls`。
二分到单个对象 `ext/mbstring/libmbfl/filters/mbfilter_utf16.o`，最小复现
`ifunc-lto-crash.c`（10 行）：同一编译单元里被取地址的 ifunc。

- thin / full LTO 都崩；bfd + LLVMgold 与 lld 都崩；Clang 19.1.7（Debian 13）与
  21.1.8（Fedora 43）都崩。属于 LLVM 本身的问题，不是链接器选择问题。
- 处理：PHP 7.4–8.6 profile 在 Clang 且 LTO 开启时设置
  `ax_cv_have_func_attribute_ifunc=no`，PHP 改用 MINIT 时按 CPU 选择函数指针，
  仍会在运行时选用 AVX2 实现。`test.sh` 会先跑复现，Clang 修好后会提示可去掉。
