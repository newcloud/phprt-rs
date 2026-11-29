# intl 多版本矩阵（PHP 7.4 ~ 8.6）

脚本：`test.sh`（plan 全系列 + 已有树的 shared add/tests/remove，可续跑）
记录：本文件（汇总）、`results.md`（逐系列数字）、`logs/`（run-tests 原始输出）；待测项：`static-todo.md`

## 目标

1. `intl` 在 7.4 ~ 8.6 的 `PRODUCT_DEP_LINES` 里都有可用 ICU 线，plan 能过；
2. 已有 PHP 树的系列真的能 `add intl=mode:shared`，并跑扩展源码里的
   `ext/intl/tests`；
3. 不 install、不新建安装根，只复用 `phprtv3/.phprt` 下已有的树；
4. static、ZTS、fpm/embed 这些更贵的维度记到 `static-todo.md`。

## ICU 线

| PHP | ICU | 依据 |
| --- | --- | --- |
| 7.4 / 8.0 | 73.2 | intl 强制 `-std=c++11`；ICU 74 起头文件要 C++17 |
| 8.1 ~ 8.5 | 77.1 | intl 在 ICU >= 74 时切到 `-std=gnu++17`（8.1.22 起） |
| 8.6 | 78.3 / 79.1 | 79.1 默认，78.3 用来验证 `--dep` 选线 |

更老的 63.1 / 67.1 不作为支持线。

## 覆盖

| 系列 | plan | shared add | `ext/intl/tests` | remove | 说明 |
| --- | --- | --- | --- | --- | --- |
| 7.4 | ✓ | ✓（ICU 73.2） | 408 passed / 10 failed / 96 skipped | ✓ | 复用已有树（ZTS） |
| 8.0 | ✓ | ✓（ICU 73.2） | 376 passed / 9 failed / 95 skipped | ✓ | 复用已有树（ZTS） |
| 8.1 | ✓ | ✓（ICU 77.1） | 393 passed / 108 skipped / 0 failed | ✓ | 复用已有树（ZTS） |
| 8.2 | ✓ | ✓（ICU 77.1） | 404 passed / 0 failed / 112 skipped | ✓ | install 最小树（只含 intl） |
| 8.3 | ✓ | ✓（ICU 77.1） | 424 passed / 0 failed / 112 skipped | ✓ | install 最小树（只含 intl） |
| 8.4 | ✓ | ✓（ICU 77.1） | 460 passed / 0 failed / 112 skipped | ✓ | install 最小树（只含 intl） |
| 8.5 | ✓ | ✓（ICU 77.1） | 461 passed / 48 skipped / 0 failed | ✓ | 真跑（`.phprt`） |
| 8.6 | ✓ | ✓（ICU 79.1） | 506 passed / 49 skipped / 0 failed | ✓ | 真跑（`.phprt`） |

7.4 / 8.0 / 8.1 的树不在 `phprtv3/.phprt`，复用的是早先编好的
`/home/z/phprt-mv-ci/.phprt/php-<版本>`；没有重新 install PHP，只补了
intl 组件。这三棵树的 phprt 构建签名是旧的，第一次 `add` 会迁移一次
（重编默认依赖和 PHP），迁移后同系列再 add 只编 intl。

8.6 的 static、以及 shared 的 78.3 替代线，在上一轮单独验收里已经跑过
（ICU 78.3 static/shared、remove、运行时检查）。

7.4 的 10 个失败、8.0 的 9 个失败全部是 CLDR 数据格式变化，不是构建或运行时错误：

- ICU 72 起 AM/PM 前改成窄不换行空格（U+202F），测试期望的是普通空格：
  `dateformat_format_*`、`dateformat_set_timezone_id3`、`dateformat_calendars_variant3`；
- 日期 pattern 从 `"at"` 变为 `", "`（`calendar_clear_variation1`、
  `resourcebundle_null_mandatory_args_variant2` 的 `"a zzzz"`）；
- 7.4 自带的测试是 2019 年写的，没有跟 CLDR 42 之后的格式；
  8.1 起测试已经更新，所以 8.1 / 8.5 / 8.6 是 0 failed。

## 断言

1. 每个系列先跑 4 个 plan：默认、`intl=mode:shared`、`intl=mode:static`、
   非法 ICU 线。shared plan 必须有 `dep:icu <线>` 和 `extension=intl.so`；
   static 必须有 `--enable-intl` 且没有 `intl.so`。
2. 8.6 的 shared plan 含 `--disable-intl`；7.4 ~ 8.5 故意没有（见下）。
3. 未声明的 ICU 线（如 8.5 + 79.1、8.6 + 73.2）必须报错。
4. shared 安装后：`intl.so` + `20-intl.ini` 存在，运行时 `INTL_ICU_VERSION`
   等于所选线，`Collator` / `Normalizer` 能调用。
5. `ext/intl/tests` 的 failed 必须是 0。
6. `remove` 后 `intl.so` 和 state 里的 intl 都清掉。

## 结果

2026-11-29：

```text
7.4  Tests passed: 408, failed: 10, skipped: 96      ICU 73.2
8.0  Tests passed: 376, failed:  9, skipped: 95      ICU 73.2
8.1  Tests passed: 393, failed:  0, skipped: 108     ICU 77.1
8.2  Tests passed: 404, failed:  0, skipped: 112     ICU 77.1
8.3  Tests passed: 424, failed:  0, skipped: 112     ICU 77.1
8.4  Tests passed: 460, failed:  0, skipped: 112     ICU 77.1
8.5  Tests passed: 461, failed:  0, skipped: 48      ICU 77.1
8.6  Tests passed: 506, failed:  0, skipped: 49      ICU 79.1
```

- 8.2 / 8.3 / 8.4 用 `install php@<系列> 'intl=mode:shared' --dep icu=77.1`
  在 `phprtv3/.phprt` 建了最小树（PHP + ICU + intl，不含默认组件）；
- 8.5 / 8.6 是 NTS，也在 `phprtv3/.phprt`；7.4 / 8.0 / 8.1 是 ZTS，复用
  `/home/z/phprt-mv-ci/.phprt` 里早先编好的树，不再 install；
- 7.4 / 8.0 的失败全部是 CLDR 42 之后的格式变化（见下），构建、加载、运行时都正常；
- 8.3 / 8.4 的 `gh17469.phpt` 没有 `--EXTENSIONS--`，测试时不能用 run-tests 的
  `-n`，否则 `UConverter` 找不到；改用树里的 `20-intl.ini` 后 0 失败。

## 踩到的坑

1. **不能覆盖 `extension_dir`**：8.6 树里还有 `ffi.so`、`ssh2.so` 等 shared，
   把 run-tests 的 `extension_dir` 指到 intl 的 build/modules 会让它们全部
   “Unable to load dynamic library”，每个用例都被警告打成失败。用安装树自己的
   php.ini / conf.d 即可。
2. **`--EXTENSIONS-- intl` 和 `-d extension=intl.so` 会重复加载**，每个用例多一条
   “Module intl is already loaded”。只给 `-d extension_dir` 或干脆都不给。
3. **7.4 ~ 8.5 不加 `--disable-intl`**：PHP 默认不编 intl，加了只会改产品签名，
   让已有树第一次 add 时重编 PHP。8.6 的树是在加之前建的，保留现状。
4. **老树第一次 add 会迁移一次构建签名**：8.5 / 8.6 的树是更早的 phprt 建的，
   第一次 add 时重编了默认依赖和 PHP；之后再 add 只编 intl（实测 16 个节点跳过）。
   这是一次性的，不是 add/remove 本身的开销。
5. 解压目录走 `phprt.toml` 的 `local_build_dir`（`/home/z/testphp/build`），
   换测试根不再重新解压；ICU 77.1 / 79.1 各编一次后可复用。
6. **run-tests 的 `-n` 只给 7.4**：它让被测 php 不读 php.ini。8.3 / 8.4 的
   `gh17469.phpt` 没有 `--EXTENSIONS--`，加 `-n` 后找不到 `UConverter`，
   单条用例失败；其他系列靠树里的 `20-intl.ini` 加载即可。

## 续跑

脚本每一步写 `target/ci-intl-matrix/<系列>.<步骤>`：

```text
8.5.plan  8.5.add  8.5.tests  8.5.remove
```

中途失败直接重跑，已完成的步骤跳过；`8.5.plan` 存在时不会再 plan。
