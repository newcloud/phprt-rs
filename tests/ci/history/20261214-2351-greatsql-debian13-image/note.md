2026-12-14 23:51 发行包 + Debian 13 build image 构建 GreatSQL 8.4

用本地 `scripts/package.sh` 打的 `0.4.0` 发行包解压到
`/home/z/testphp/phprt-local-release-debian13/phprt-0.4.0-x86_64-unknown-linux-gnu/`，
复制 `phprtv3/phprt.local.toml`，执行：

```bash
./phprt install greatsql@8.4 --reinstall \
  --image docker.m.daocloud.io/library/debian:13 \
  --instance-name greatsql-debian13 \
  --dep 'libprotobuf=source:managed' --dep 'tirpc=source:managed' \
  --no-refresh --parallel 8
```

过程中遇到两个问题：

1. 第一次构建在 ICU 73.2 失败：
   `uconv.o: relocation R_X86_64_32S against '.data' can not be used when making a PIE object`。
   原因是 `phprt.local.toml` 的 `local_build_dir=/home/z/testphp/build` 复用了之前
   Fedora 构建留下的 ICU 源码树和旧 `uconv.o`；`icu.star` 的 `clean = []`，重新
   configure 不会清掉源码树里的 `.o`。删除
   `/home/z/testphp/build/deps/src/icu/icu4c-73_2-src` 重新解压后通过。未改 ICU
   recipe；注意共享 build 目录跨镜像/编译器复用时需要清源码对象。
2. 第二次构建 GreatSQL CMake 配置失败：
   `Could NOT find PkgConfig (missing: PKG_CONFIG_EXECUTABLE)`。GreatSQL 的
   `cmake/rpc.cmake` 无条件要求 pkg-config，但 `products/greatsql/_profile.star`
   的 `tools` 没声明；Fedora 镜像自带 `pkgconf`，Debian 13 没有，build image 不会
   自动装。已在 profile 增加 `tool("pkg-config", min = "0.29")`，`tests/dep_source.rs`
   增加断言，并在 `docs/manual/GREATSQL.md` 同步说明。把改后的 recipe 复制到测试
   发行包后重跑，容器自动执行 `apt-get update && apt-get install -y pkg-config`。

最终结果（Debian 13 实例，镜像 digest `bfc36aecdece`）：

- 15 个节点构建成功；state 的 `build.mode = oci`，`image_ref =
  docker.m.daocloud.io/library/debian:13`，`instance = greatsql-debian13`。
- 静态 abseil 前缀 85 个 `.a`、0 个 `.so`；`libprotobuf*.so` NEEDED 无
  `libabsl_*`，`libprotobuf.so` 导出 1201 个 absl 符号、未定义 absl 符号 0 个；
  安装树 `lib/phprt` 无 `libabsl_*.so`。
- `ldd mysqld` 的 `libprotobuf-lite` 解析到产品树 `lib/phprt`；所有插件无
  `not found`。
- 复用 `20261208-0155-greatsql-product/test.sh` 通过：初始化数据目录、启动、
  InnoDB 建库建表读写、正常关闭均成功（`OK`）。

没测：Debian 13 下切 `abseil=variant:shared` 的真实重建、其它 GreatSQL feature。
