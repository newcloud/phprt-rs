# 批次目录里的步骤统计和整机采样（2026-12-31）

`test.sh`：宿主和 OCI（debian:13，复用实例 `merge-oci-dev`）各完整重建一次 `php@8.5 --component gd`，
`--log-batch gd-<host|oci>`，检查 `<build-dir>/logs/gd-*/` 里的 `steps.tsv` / `system.tsv`。

| 环境 | 耗时 | 编译 / 复用 | steps.tsv | system.tsv |
| --- | --- | --- | --- | --- |
| 宿主 | 200 s | 23 / 0 | 101 条命令、23 个节点、退出码全 0 | 194 行；CPU 最高 100%，已用内存最高 15.8 GB，在跑节点最多 8 |
| OCI | 187 s | 24 / 0 | 104 条命令、24 个节点、退出码全 0 | 不写（容器里不采） |

- 耗时最长的命令：sqlite build 43 s（CPU 135 s，3.1 核）、libunistring configure 34 s（CPU 22 s）、
  libunistring build 37 s。
- php make 29.9 s、CPU 398 s（13.3 核），最大单进程 RSS 680 MB，和原型 poolall 记到的
  `Zend/zend_execute.o` 680 MB 一致。
