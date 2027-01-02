# 2027-01-02 12:30 pgsql 宿主 LLVM JIT feature

新增默认关闭的 `pgsql` 产品 feature `llvm`：使用宿主 `llvm-config` / `clang` /
LLVM 开发库和运行时库，不新增 LLVM dep，不复制 `libLLVM` 到产品树。

## 文件

- `packages/product/pgsql/pgsql.star`：`llvm` feature
  - `configure`：`--with-llvm` 和 `--with-includes=<直接依赖头文件目录>`
  - `tools = [tool("llvm-config", min = "14")]`
  - `requires = {"commands": ["clang"]}`
  - `verify`：`lib/llvmjit.so` 与 `lib/llvmjit_types.bc` 存在
- `packages/product/pgsql/share/llvm-jit-test.sh`：运行时 LLVM JIT 烟测脚本
- `docs/plan/PGSQL-PRODUCT.md`：方案、宿主依赖、自包含边界、18/19 默认差异
- `docs/manual/PGSQL.md`：LLVM JIT 安装、限制、验证和 share 脚本章节

`--with-includes` 的原因：PostgreSQL 生成的 `CPPFLAGS` 只有 ICU / libxml2 / LZ4 /
Zstd 等路径，其余依赖头文件平时由 phprt ccwrap 注入；LLVM 的 `.bc` 规则直接调用
`CLANG` 不经过 ccwrap，显式传入后默认 gcc 工具链和 `--toolchain clang` 都能生成
bitcode。

## 验证

### 1. pgsql@18 + llvm（gcc 工具链）

```bash
phprt install pgsql@18 --feature llvm --toolchain gcc --reinstall
TREE=.phprt/pgsql-18.7 PORT=55447 RUN=/tmp/opencode/pgsql-llvm-jit-18 \
  bash packages/product/pgsql/share/llvm-jit-test.sh
```

结果：

- 构建成功，产物 `lib/llvmjit.so`、`lib/llvmjit_types.bc`
- `ldd lib/llvmjit.so`：`libLLVM.so.21.1 => /lib64/libLLVM.so.21.1`
- `SHOW jit_provider` = `llvmjit`、`pg_jit_available()` = `t`
- `SET jit_above_cost = 0` 后 `EXPLAIN (ANALYZE, COSTS ON)` 出现 `JIT:` 段，
  `Functions: 5`，`Options: Inlining true, Optimization true, Expressions true, Deforming true`
- share 脚本输出 `LLVM_JIT_OK`

### 2. pgsql@19 + llvm（gcc 工具链）

```bash
phprt install pgsql@19 --feature llvm --toolchain gcc --reinstall
TREE=.phprt/pgsql-19.0 PORT=55448 RUN=/tmp/opencode/pgsql-llvm-jit-19 \
  bash packages/product/pgsql/share/llvm-jit-test.sh
```

结果：

- 构建成功，产物同上，`libLLVM.so.21.1` 解析到 `/lib64/libLLVM.so.21.1`
- 上游默认值实测：`jit = off`、`jit_above_cost = 0`；不显式 `SET jit = on` 时
  `pg_jit_available()` 为 `f`
- `SET jit = on` 后 `pg_jit_available()` = `t`，`EXPLAIN (ANALYZE, COSTS ON)` 出现
  `JIT:` 段（`Functions: 5`）
- share 脚本输出 `LLVM_JIT_OK`

### 3. pgsql@18 + llvm + `--toolchain clang`

```bash
phprt install pgsql@18 --feature llvm --toolchain clang --reinstall
TREE=.phprt/pgsql-18.7 PORT=55447 RUN=/tmp/opencode/pgsql-llvm-jit-18-clang \
  bash packages/product/pgsql/share/llvm-jit-test.sh
```

结果：构建成功，share 脚本输出 `LLVM_JIT_OK`。

### 4. 默认关闭检查

```bash
phprt install pgsql@18 --feature= --toolchain gcc --reinstall
phprt install pgsql@19 --feature= --toolchain gcc --reinstall
```

结果（两个安装树一致）：

- `pg_config --configure` 不含 `--with-llvm` 和 `--with-includes`
- `lib/llvmjit.so`、`lib/llvmjit_types.bc` 均不存在
- `state.json` 无显式 feature、compiler 为 gcc
- 对默认 `pgsql@18` 树运行 `llvm-jit-test.sh` 退出码 2，提示先启用 `llvm` feature

## 说明

- 默认关闭时不追加 `--with-llvm` / `--with-includes`，不生成 `llvmjit.so` /
  `llvmjit_types.bc`。
- 开启 `llvm` 后 `llvmjit.so` 动态依赖宿主 `libLLVM.so.XX`，不满足纯 product-local
  自包含/可搬迁；默认关闭的普通构建不受影响。
- `EXPLAIN` 的 JIT 汇总只在 `COSTS` 打开时打印（PG 18 源码
  `src/backend/commands/explain.c:641`），因此脚本使用 `EXPLAIN (ANALYZE, COSTS ON)`。
- 开发过程中一次 `pgsql@18` gcc+llvm 的 `--reinstall` 在 PostGIS `make` 阶段失败，
  原因是 PostGIS 并行生成 `raster/rt_pg/rtpostgis.sql.tmp` 时文件被另一并行规则删除
  （`Unable to locate target new version number in rtpostgis.sql`）；重新安装即通过，
  与 LLVM JIT 改动无关。
