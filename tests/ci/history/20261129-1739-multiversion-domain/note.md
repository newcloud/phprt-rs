# 多版本 PHP：domain 改动的 install/add/remove/add/install

测试脚本：`test.sh`（可整体重跑，`SERIES="8.6 8.1"` 可只跑部分）

## 目标

验证本次「产品域 `domain` 段、段名即命令行参数」改动在多个 PHP 系列上的行为，
而不只是单元测试和单个 8.6 实测：

- `--sapi`：`cli` / `cli,fpm` / `cli,fpm,embed`，含 fpm 的 `user` / `group` 配置
- `--thread-safety`：`nts` / `zts`（7.4 是 `--enable-maintainer-zts`）
- `--dep`：显式绑定依赖线（8.1 用 `openssl=3.0`，与 bundle 默认的 3.5 不同）
- `version:` 指定扩展版本线、`feature:` 打开扩展自己的编译开关
- `install → add → remove → add → install` 的完整状态流转

## 矩阵

| 系列 | sapi | thread | --dep | 扩展（version:） | feature |
| --- | --- | --- | --- | --- | --- |
| 8.6 | cli,fpm,embed | nts | openssl=3.5 | ssh2=1.6 | gd=[jpeg,webp] |
| 8.5 | cli,fpm=user/group:www-data | nts | libcurl=8.23 | swoole=6.2 | gd=[jpeg,webp] |
| 8.1 | cli | zts | openssl=3.0 | xdebug=3.5 | gd=[jpeg,webp] |
| 8.0 | cli,fpm | nts | libcurl=7.88 | swoole=5.1 | gd=[jpeg,webp] |
| 7.4 | cli | zts | libcurl=7.88 | xdebug=3.1 | gd=[jpeg,webp] |

选这些扩展是因为：`ssh2` / `swoole` / `xdebug` 是有版本线的外部扩展，
`gd` 有 jpeg / webp 两个 feature 且会顺带引入 jpeg / webp 依赖库；
`redis` 在 8.6 还没有兼容线，8.6 改用 `ssh2` 1.6。

## 每个系列断言什么

1. install
   - 入口 `myphp-<系列>` 可执行，`PHP <系列>.` 版本前缀正确
   - `PHP_ZTS` 与 `--thread-safety` 一致；`EXT_DIR` 带 `-zts-` / `-non-zts-`
   - `php -i` 的 configure 里有 `--enable-zts`（7.4 是 `--enable-maintainer-zts`）
     或两者都没有；选中 fpm 有 `--enable-fpm`，8.5 还有 fpm user/group；
     8.6 有 `--enable-embed`，`lib/libphp.so` 的 RPATH 是 `$ORIGIN/phprt`、ldd 无缺失
   - `state.json`：`sections.sapi` 的条目集合、`thread_safety`、`deps.<库>.line`、
     `bindings.<库>`（`--dep` 的显式绑定）、8.5 的 fpm 配置
2. add 扩展：`.so` 在扩展目录、`php -n` 看不到（确认是动态库）、扩展函数/类可用、
   `state.components.<扩展>` 的 version / mode；swoole 读 `SWOOLE_VERSION`、
   xdebug / ssh2 读 `phpversion()`
3. remove：`.so` 删除、`extension_loaded` 为假、state 里没有该组件
4. 再 add：同样的断言再来一遍（走重建路径）
5. add gd=feature:[jpeg,webp]：`gd_info()` 的 JPEG / WebP Support 都是 yes，
   state 里 gd 的 features 是 `["jpeg","webp"]`
6. 再 install：输出「方案与本次一致」，state 仍保留扩展和 gd，入口仍可用

另外跑 5 个负例（`plan`，不构建）：embed 缺 cli、未知 sapi、php 没有 modules 段、
未知线程模型、未知 sapi 配置项。

## 结果

2026-11-29 17:47 → 18:07，24 核，5 个系列全过（151 条 ok，0 警告）：

```text
PASS: php 8.6 8.5 8.1 8.0 7.4 的 install/add/remove/add/install 全流程
```

日志：`/tmp/opencode/logs/mv-ci2.log`；安装树留在 `/home/z/phprt-mv-ci`（3.2G）。

各系列的实测值：

| 系列 | 版本 | 线程 | 扩展目录 | 扩展（state 版本） | gd |
| --- | --- | --- | --- | --- | --- |
| 8.6 | PHP 8.6.0 | NTS | no-debug-non-zts-20261112 | ssh2 1.6.1 | JPEG/WebP yes |
| 8.5 | PHP 8.5.13 | NTS | no-debug-non-zts-20250925 | swoole 6.2.6 | JPEG/WebP yes |
| 8.1 | PHP 8.1.34 | ZTS | no-debug-zts-20210902 | xdebug 3.5.3 | JPEG/WebP yes |
| 8.0 | PHP 8.0.30 | NTS | no-debug-non-zts-20200930 | swoole 5.1.8 | JPEG/WebP yes |
| 7.4 | PHP 7.4.33 | ZTS | no-debug-zts-20190902 | xdebug 3.1.6 | JPEG/WebP yes |

具体到本次改动的关键点：

- 8.6：`--sapi cli,fpm,embed` → configure 里有 `--enable-cli` / `--enable-fpm` /
  `--enable-embed`，`lib/libphp.so` 的 RPATH 是 `$ORIGIN/phprt`、ldd 无缺失；
  `state.sections.sapi = cli,embed,fpm`
- 8.5：`--sapi 'cli,fpm=user:www-data,group:www-data'` → configure 里两个 fpm 参数都在，
  `state.sections.sapi.fpm.user = www-data`，`php-fpm -v` 可执行
- 8.1 / 7.4：`--thread-safety zts` → `PHP_ZTS=1`，扩展目录带 `-zts-`；
  8.x 是 `--enable-zts`，7.4 是 `--enable-maintainer-zts`
- 8.1：`--dep openssl=3.0`（bundle 默认 3.5）→ `state.deps.openssl.line = 3.0`、
  `state.bindings.openssl = 3.0`，构建用的是 openssl-3.0.22
- 所有系列：`remove` 后 `.so`、`extension_loaded`、`state.components.<扩展>` 都清掉；
  再 `add` 后版本仍是 recipe 记录的值；`add gd=feature:[jpeg,webp]` 后
  `gd_info()` 两项都是 yes、state 里 features 是 `["jpeg", "webp"]`
- 结尾再 `install` 全部报「方案与本次一致」，state 仍保留扩展和 gd，入口可用

负例（`plan`，不构建）5 条全过：embed 缺 cli、未知 sapi、php 没有 modules 段、
未知线程模型、未知 sapi 配置项。

## 没测什么

- 8.2 / 8.3 / 8.4：按既定测试顺序只在怀疑系列边界时补测，这次未跑。
- zts 与 fpm / embed 的组合、7.4 的 cgi：只测了表里的组合。
- 扩展 `mode:static` 的 add / remove（会触发 PHP 重编）；这次统一用 shared，
  静态路径靠 `tests/local-ci.sh` 和 Rust 单测覆盖。
- `--modules` 的 nginx 端到端：本次改动只在 Rust 单测和之前的手工实测里验证。
- 组件侧 `domain.thread_safety`：还没实现。

## 复用

- 整体重跑：直接执行 `test.sh`（新临时根，成功后自动删）。
- 只跑部分：`SERIES="8.6 8.1" tests/.../test.sh`。
- 在已有根上续跑（调脚本时）：`REUSE=1 ROOT=/home/z/phprt-mv-ci tests/.../test.sh`；
  注意同一系列会重走整条链路，`add` 已选中的组件会报错，需要先清掉该系列。
