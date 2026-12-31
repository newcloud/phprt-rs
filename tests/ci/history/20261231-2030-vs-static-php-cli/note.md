# phprt 与 static-php-cli 对比（2026-12-31）

`test.sh`：同一组扩展（`my-static-php/craft.yml` 的 38 个，只编 cli，PHP 8.5），
两边的下载缓存都已就绪，只计解压 + 编译。24 核；phprt 用主线分层并发（`0ab8ac0`，
`--parallel` 默认 23），spc 是 StaticPHP 3.0.2（`SPC_CONCURRENCY` 默认 24，库逐个编）。

| 方式 | 耗时 | 产物 | 模块 |
| --- | --- | --- | --- |
| spc `craft` | 290.9 s | 静态 PIE（musl），40.2 MB | 50，含 gd、redis |
| phprt shared | 205.8 s | 动态 php 28.1 MB + 依赖 .so，26 个节点 | 50 |
| phprt `--static` | 262.5 s | 只链系统 libc / libm / libgcc_s，42.8 MB，24 个节点 | 50 |

- 三者 `php -m` 完全相同。
- spc 输出 20 个 artifact 里跳过 19 个已下载的，剩下的 zig 下载 / 校验阶段用了 25 s（计在 290.9 s 里）。
- spc 各库耗时：ncurses 40 s、libsodium 32 s、libiconv 21 s、sqlite 19 s、openssl 17 s、curl 17 s，php 63 s。
- 不完全对等：spc 是 musl 全静态，phprt `--static` 仍动态链 glibc；库版本不同（spc openssl 4.1.1 / zlib 1.4，phprt openssl 3.5.10 / zlib-ng 2.3.3）；spc 有 zig 校验时间。
