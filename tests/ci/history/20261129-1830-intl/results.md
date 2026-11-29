# intl 测试结果明细

日期：2026-11-29
对象：`intl` 组件 + `icu` 依赖，PHP 7.4 ~ 8.6
脚本：`../test.sh`；汇总：`../note.md`；待测：`../static-todo.md`

## 环境

- phprt：`/home/z/.cargo/target/release/phprt`
- 编译器：gcc / g++ 15.3.1，x86_64
- 测试框架：PHP 源码自带的 `run-tests.php`，跑 `ext/intl/tests`
- 下载缓存：`/home/z/testphp/downloads`
- 每步日志：`logs/phpt-<系列>.log.gz`（run-tests 原始输出）

## 结果总表

| PHP | 版本 | 线程 | SAPI | 树的位置 | ICU | 方式 | 通过 | 失败 | 跳过 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 7.4 | 7.4.33 | ZTS | cli | `/home/z/phprt-mv-ci/.phprt` | 73.2 | 复用已有树 | 408 | 10 | 96 |
| 8.0 | 8.0.30 | NTS | cli | `/home/z/phprt-mv-ci/.phprt` | 73.2 | 复用已有树 | 376 | 9 | 95 |
| 8.1 | 8.1.34 | ZTS | cli | `/home/z/phprt-mv-ci/.phprt` | 77.1 | 复用已有树 | 393 | 0 | 108 |
| 8.2 | 8.2.36 | NTS | cli | `phprtv3/.phprt` | 77.1 | 最小树 install | 404 | 0 | 112 |
| 8.3 | 8.3.37 | NTS | cli | `phprtv3/.phprt` | 77.1 | 最小树 install | 424 | 0 | 112 |
| 8.4 | 8.4.28 | NTS | cli | `phprtv3/.phprt` | 77.1 | 最小树 install | 460 | 0 | 112 |
| 8.5 | 8.5.13 | NTS | cli | `phprtv3/.phprt` | 77.1 | 复用已有树 | 461 | 0 | 48 |
| 8.6 | 8.6.0 | NTS | cli | `phprtv3/.phprt` | 79.1 | 复用已有树 | 506 | 0 | 49 |

- 8.2 / 8.3 / 8.4 的最小树：`install php@<系列> 'intl=mode:shared' --dep icu=77.1`，
  只含 PHP + ICU + intl，不含默认组件；
- 每行都跑了 `add intl=mode:shared` → `ext/intl/tests` → `remove`，remove 后
  `intl.so` 和 state 里的 intl 都已清掉；
- 运行时检查（`INTL_ICU_VERSION`、`Collator`、`Normalizer`）全部通过。

## 7.4 的 10 个失败

全部是 CLDR 42 之后日期/时间格式的期望值变化，不是构建或运行时错误：

```text
calendar_clear_variation1
dateformat_format_parse_version2
dateformat_format_variant3
dateformat_calendars_variant3
msgfmt_format_datetime
dateformat_formatObject_calendar_variant5
dateformat_formatObject_datetime_variant5
msgfmt_format_simple_types_numeric_strings
resourcebundle_null_mandatory_args_variant2
dateformat_set_timezone_id3
```

差异类型：

- AM/PM 前从普通空格变成窄不换行空格（U+202F）；
- 日期 pattern 从 `"at"` 变成 `", "`；
- 7.4 自带测试是 2019 年写的，没有跟进 CLDR 42。

## 8.0 的 9 个失败

同样原因：

```text
dateformat_format_variant3
dateformat_calendars_variant3
dateformat_formatObject_calendar_variant5
dateformat_set_timezone_id3
msgfmt_format_datetime
dateformat_formatObject_datetime_variant5
dateformat_format_parse_version2
calendar_clear_variation1
msgfmt_format_simple_types_numeric_strings
```

## 8.3 / 8.4 的 gh17469

首次跑时 8.3 / 8.4 各有 1 条失败：

```text
GH-17469: UConverter::transcode() ...  ->  Class "UConverter" not found
```

原因不是 intl 的问题：这条 `.phpt` 没有 `--EXTENSIONS-- intl`，而测试命令用了
run-tests 的 `-n`（被测 php 不读 php.ini），所以 `20-intl.ini` 没加载。
改成只对 7.4 用 `-n` 后，8.3 / 8.4 都是 0 失败。

## plan 阶段（编译前）

8 个系列各跑 4 个 plan，全部通过：

1. 默认：不选 intl，没有 `dep:icu` / `intl.so`；
2. `intl=mode:shared`：有 `dep:icu <线>`、`extension=intl.so`；8.6 还有
   `--disable-intl`；
3. `intl=mode:static`：有 `--enable-intl`，没有 `intl.so`；
4. 非法 ICU 线（8.5 + 79.1、8.6 + 73.2 等）必须报错。

## 未覆盖

见 `../static-todo.md`：

- `intl=mode:static` 的 add/remove（8.6 已在早前单独验收里跑过）；
- `sapi=fpm` / `sapi=embed`；
- 同一 ICU 线内的精确旧补丁。

## 复现

```bash
cd /home/z/testphp/phprtv3
tests/ci/history/20261129-1830-intl/test.sh
```

脚本按 `target/ci-intl-matrix/<系列>.<步骤>` 标记续跑；已完成的 plan / add /
tests / remove 会跳过。原始 run-tests 输出在 `logs/`。
