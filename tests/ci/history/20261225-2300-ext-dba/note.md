# dba 接入验证（2026-12-25）

- 脚本：`test.sh`；完整日志 `/tmp/opencode/dba-matrix.log`（未入库）；结果摘要 `results.log`。
- 烟测：`tests/php-ext/dba.php <handler...>`。
- 结果：36/36 PASS，每个用例安装阶段 0 条 `警告:`。

| 用例 | 数量 | 结果 |
| --- | --- | --- |
| 7.4～8.6 × 产品 shared / `--static` × lmdb 0.9 / 1.0，六 handler 全开 | 32 | PASS |
| 7.4 / 8.5 / 8.6 `dba=mode:shared`（`dba.so`），lmdb 1.0 | 3 | PASS |
| 8.5 只用 bundle 默认 feature（cdb / inifile / flatfile） | 1 | PASS |

每个用例检查：安装成功；`--ri dba` 列出预期 handler；烟测全部 PASS；
`bin/php` 与 `dba.so` 的 `libdb` / `liblmdb` / `libqdbm` 不解析到安装树以外。
日志里核对过：每个用例实际构建的 lmdb 版本与 `--dep` 一致（0.9.36 / 1.0.2）；
16 个 static 用例不动态链接这三个库。

另做：`audit php@7.4 / 8.5 / 8.6` 的 `component:dba` 选项全部处置
（整体 audit 退出 1，原因是本 root 里其余组件源码未解压，与 dba 无关）。

未测：上游 `ext/dba/tests` PHPT、ZTS、`php-full-ext` bundle（dba 未加入）。
