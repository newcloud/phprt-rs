2026-12-22 23:20 PHP 8.6 Strip 策略与 --static 对比测试。

本轮同时验证：
- `src/strip.rs`：拒绝相对路径、`/` 和含 `..` 的前缀；解析 GNU strip 版本号用于识别。
- `src/bundle.rs`：空的 `[product_build.strip]` / `[product_build.strip.gnu]` 报错。
- `src/build.rs` / `src/strip.rs` / `tests/strip_policy.rs`：Dep `build.json`、Tool
  `.phprt-installed` 和 Product marker 在 Strip 失败时不落完成记录；新增对应单测/集成测试。

执行方式：
- 并行运行 `cargo test --workspace`（全部通过）和 `cargo build --workspace --release`
  + 本目录 `test.sh`。
- `test.sh` 在独立根 `/tmp/opencode/phprt-strip-php86` 顺序执行 4 次 `--reset`
  安装 php@8.6；strip 开关同时传 `--strip --strip-build-environment` 与
  `--no-strip --no-strip-build-environment`，复用
  `/home/z/testphp/downloads` 与 `/home/z/testphp/build`。
- 日志：`/tmp/opencode/strip-php86-matrix/`；完整日志 `/tmp/opencode/strip-php86-run.log`。

结果（全部 rc=0）：

| case | static | strip | 耗时(s) | tree | bin/php | libphp.so | dep opt | debug_info |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| dyn-nostrip | false | false | 213 | 171,195,339 | 29,494,336 | 28,329,352 | 55,482,159 | false |
| dyn-strip | false | true | 217 | 160,904,952 | 28,083,328 | 26,919,064 | 50,493,903 | false |
| static-nostrip | true | false | 240 | 183,599,959 | 43,682,920 | 43,290,616 | 61,002,779 | true |
| static-strip | true | true | 263 | 171,791,289 | 40,737,104 | 40,345,496 | 57,487,811 | false |

全部组合：
- state 为 schema 13，两个范围 `enabled` 与本次参数一致，`tool=gnu`，默认参数正确；
- 15 个 dep 条目的 `build.json` strip 标记全部与本次策略一致；
- 入口 `myphp-8.6 -v`、`-m`、`-n -m` 与扩展函数烟测通过，模块数均 45；
- 静态构建的 `ldd` 不含 libssl/libcrypto/libcurl/libxml2/libsqlite3/libsodium/libz/libzip；
- 开启 Strip 后动态/静态安装树和 `bin/php` 均明显变小，静态 `bin/php` 的
  `.debug_info` 消失。

没测：
- `remove` 折叠组件在交互确认选择“取消”时保留旧 marker 的 TTY 场景（当前代码顺序为确认后再删除 marker，未做伪终端自动化）。

后续修正：依赖工作区路径加入 opt 目录短标识 `<opt8>`；不同安装目录（opt 根）不复用工作区，会重新解压编译。测试脚本的 build 目录也已隔离，避免污染共享构建缓存。
