# intl 待测清单

本轮的 CI 覆盖“已有 PHP 树的 shared add/remove + 扩展自带 `ext/intl/tests`”。
下面这些留到后续，等一次开发多个扩展时合并成一次 PHP 构建再跑。

## static

- [ ] `intl=mode:static` 在 7.4 / 8.0 / 8.1（ICU 73.2 / 77.1）上的 add / remove；
- [ ] `intl=mode:static` 在 8.5（ICU 77.1）上的 add / remove；
- [ ] `intl=mode:static` 在 8.2 / 8.3 / 8.4（ICU 77.1）上的 add / remove；
- 8.6 的 static（ICU 78.3）已在 2026-11-29 的单独验收里跑过，不在待测内。

## 没有树的系列（只过了 plan）

- [ ] 8.2 + ICU 77.1：shared 编译 + `ext/intl/tests`；
- [ ] 8.3 + ICU 77.1：同上；
- [ ] 8.4 + ICU 77.1：同上。

树出现后直接用 `tests/ci/history/20261129-1830-intl/test.sh` 续跑，脚本会跳过
已完成的 plan 和 shared 步骤。

## 其他维度

- [ ] ZTS：7.4 / 8.0 / 8.1 的已有树是 ZTS，8.5 / 8.6 是 NTS；
- [ ] `sapi=fpm` / `sapi=embed`：shared 的 `intl.so` 和 static 的 `bin/php` 只测了 cli；
- [ ] ICU 78.3 作为 8.6 替代线的静态 / 动态交叉组合（78.3 的 shared 已在单独验收里跑过）；
- [ ] 同一 ICU 线内的精确旧补丁（`--dep icu=<完整版本>`）。
