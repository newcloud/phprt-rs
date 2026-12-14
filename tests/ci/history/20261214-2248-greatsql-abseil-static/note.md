2026-12-14 22:48 GreatSQL 8.4 bundle 的 abseil static 真实验证

验证 `recipes/bundles/greatsql/8.4.toml` 的 `[dep_variants] abseil = "static"`、
`recipes/dep/abseil.star` 的 static artifacts 通配，以及 CLI 覆盖，全部直接
构建真实 `greatsql@8.4.4-5`，不使用替代产品：

```bash
OFFLINE=1 cargo run --quiet -- install greatsql@8.4 --reinstall \
  --dep 'libprotobuf=source:managed' --dep 'tirpc=source:managed' \
  --no-refresh --offline --parallel 8
```

关键问题：第一轮完整构建在 `xprotocol_plugin` 链接阶段失败。static abseil 被
链进 `libprotobuf*.so` 后没有 `DT_NEEDED libabsl_*`，MySQL 按 ldd 收集 protobuf
传递依赖时拿不到 absl；但 protobuf 头文件里的 inline 代码（如 `CallOnce`）仍让
`xprotocol_plugin` 直接引用 `SpinLockWait` / `AbslInternalSpinLockWake`。修法放在
libprotobuf recipe 的 shared 变体：加 `-Dprotobuf_HAVE_LD_VERSION_SCRIPT=OFF`，
让静态链入的 absl 符号从 `libprotobuf*.so` 导出，消费方照常链 `-lprotobuf`。
没有在 GreatSQL 产品 recipe 里添加 abseil 组件参数。

结果（真实 GreatSQL 安装）：
- 默认 bundle static：`abseil` static 前缀 85 个 `.a`、0 个 `.so`，
  `build.json` artifacts 为 `{prefix}/lib/libabsl_*.a`；`libprotobuf*.so` 的
  NEEDED 没有 libabsl，导出 `SpinLockWait` 等 absl 符号；`mysqld --version` =
  GreatSQL Server 8.4.4-5；`ldd mysqld` 的 libprotobuf-lite 解析到 `lib/phprt`，
  无 libabsl；`lib/phprt` 无 `libabsl_*.so`；所有插件 ldd 无 not found。
- `--dep 'abseil=variant:shared'`：实际重建并成功；`libprotobuf*.so` NEEDED 含
  `libabsl_*.so.2308.0.0`；`lib/phprt` 有 85 个 absl 真实 `.so.*`；`ldd mysqld`
  65 条 absl 解析到 `lib/phprt`；插件无 not found。
- 切回 `--dep 'abseil=variant:static'`：重建成功，恢复无 libabsl `.so`、mysqld
  无 absl ldd。

没测：
- 默认 bundled/source:system 的 GreatSQL 实际构建（未改它们的路径，只跑 plan）；
- 其它 GreatSQL feature（rocksdb/router）。
