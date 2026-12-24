# 2026-12-24 10:15 PHP 8.6 LTO 性能对比

- 对比对象：同一套默认 31 组件 static CLI 构建，均使用相同 static 依赖
  （Build Environment LTO 两边都开），仅 PHP 产品本体 LTO 开关不同：
  - LTO：`/tmp/opencode/php-lto-static/.phprt/php-8.6.1/bin/php`
    （Product LTO=on，`-flto=auto -ffat-lto-objects -ffixed-r14 -ffixed-r15`）
  - 非 LTO：`/tmp/opencode/php-nolto-static/.phprt/php-8.6.1/bin/php`
    （Product LTO=off，同样 static）
- 方法：`taskset -c 1` 固定 P-core；先预热 CPU 约 5-10 秒；LTO / 非 LTO 交替运行取中位数。
  二进制大小：LTO 40,733,744 字节；非 LTO 40,737,072 字节（差约 -0.008%）。
- 官方 `Zend/bench.php`（15 次交替）：LTO 中位 0.172s，非 LTO 0.170s，LTO 慢约 1.2%。
- 官方 `Zend/micro_bench.php`（5 次交替）：LTO 中位 0.751s，非 LTO 0.743s，LTO 慢约 1.1%。
- 自定义 `targeted.php`（各 4 次交替中位数）：
  - `json_encode`：约 -0.2%（持平）
  - `json_decode`：约 -1.6%（略快）
  - `mb_strtolower`：约 -3.2%（略快）
  - `mb_strtoupper`：约 +6.6%（变慢，稳定复现）
  - `mb_substr`：约 +0.2%（持平）
  - `preg_match_all`（pcre.jit=1）：约 +1.4%
  - `preg_replace`（pcre.jit=1）：约 +5.7%（变慢，稳定复现）
  - `preg_match_all` / `preg_replace`（pcre.jit=0）：约 +0.3% / 0.0%（持平）
  - `gzcompress` / `gzuncompress`（`libbench.php`）：约 -1.3% / -0.9%（噪声内）
- 未测：ZTS、8.4/8.5 性能、不同 CPU 架构、PGO / ThinLTO。
- 结论：当前 GCC full/flto=auto LTO 对 PHP 8.6 没有整体加速收益；官方 VM 基准约慢 1%，
  个别库路径有 ±3~7% 的分化，不能作为默认开启 LTO 的依据。
