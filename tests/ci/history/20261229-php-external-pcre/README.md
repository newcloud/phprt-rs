# PHP 改用外部 pcre2（2026-12-29）

php@8.5.14，fedora43，gcc 15.3.1。

| 日志 | 命令 | 结果 |
|---|---|---|
| `log-shared` | `install php@8.5` | 成功；`bin/php` NEEDED `libpcre2-8.so.0` → `lib/phprt`；PCRE 10.49，JIT enabled，`pcre.jit=On` |
| `log-static` | `install php@8.5 --static` | 失败：libzip static 的 ossfuzz 程序链接报 `undefined reference to deflateInit_` |
| `log-static2` | 同上（libzip 加 `-DBUILD_OSSFUZZ=OFF` 后） | 成功；NEEDED 只有 libm / libgcc_s / libc；PCRE 10.49 JIT enabled；49 个模块 |

`log-static` 失败原因：libzip 默认 `BUILD_OSSFUZZ=ON`（CMakeLists.txt 第 33 行）；fuzzer 链接行
`libz.a … libcrypto.a`，openssl 开了 zlib feature 后 `libcrypto.a(c_zlib.o)` 引用 `compress`，
排在 `libz.a` 之后找不到（去掉 LTO 手工重链复现）。PHP 本体链接没有这个问题。

## enchant static（`log-enchant-static`）

在 `--static` 实例上 `add php@8.5 enchant`（enchant 临时改成 `modes = ["static", "shared"]`）：
PHP 本体链接失败（`enchant-static-link.txt`）：

    libenchant_2_la-pwl.o (symbol from plugin): in function `lock_file':
    multiple definition of `lock_file'; ext/opcache/zend_shared_alloc.o:(.data+0x0): first defined here

libenchant 2.8.21 `lib/pwl.c` 导出全局函数 `lock_file` / `unlock_file`（第 185～186、304、314 行），
PHP 8.5.14 `ext/opcache/zend_shared_alloc.c` 第 67 行有全局变量 `int lock_file`。pcre2 不再冲突。
enchant 已改回只支持 shared，注释写明新原因。
