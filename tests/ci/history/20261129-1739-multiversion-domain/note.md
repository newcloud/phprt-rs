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

第一次跑（8.6 开始）：install / add ssh2 / remove / add / add gd 全过，
`gd_info()` 的 JPEG、WebP 都是 yes；最后一条 install 也正确报了「方案与本次一致」。
失败在脚本自己的断言：`case` 模式写成 `*",$EXT,"*",gd,"*`，要求 `ssh2` 和 `gd` 在
组件列表里相邻，实际列表里还有默认组件。已改成两条独立判断。

全矩阵（8.6 → 8.5 → 8.1 → 8.0 → 7.4）正在新根上重跑，结果待补。
