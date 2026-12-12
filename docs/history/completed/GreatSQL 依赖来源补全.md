# GreatSQL 依赖来源补全

状态：已完成（2026-12-12，本次工作区提交）。仅作历史；现行行为见
[manual/GREATSQL.md](../../manual/GREATSQL.md)。

本文只补 GreatSQL 8.4 剩下的依赖来源槽，不重做 `need()` 的声明模型。模型本身见
[依赖来源声明的归属](依赖来源声明的归属.md) 和
[构建选择的统一描述](构建选择的统一描述.md)。

## 1. 现状

GreatSQL 8.4 的 12 个依赖槽：

| 允许的来源 | 槽 |
| --- | --- |
| managed / system | openssl |
| bundled / managed / system | zlib、zstd、icu、libcurl |
| managed-only | libaio、ncurses |
| **只有 bundled / system** | **lz4、rapidjson、editline、tirpc、protobuf** |

5 个只有 bundled / system 的槽现状：

- `--dep 'lz4=source:system'` 已经能用，`plan` 只把 `-DWITH_LZ4=bundled` 换成
  `-DWITH_LZ4=system`；其余 4 个槽同理。
- `source:managed` 一律被拒：

  ```text
  error: product:greatsql@8.4 的 lz4 不接受 source:managed（允许：bundled / system）
  ```

- 原因是 4 处都缺：`recipes/dep/` 没有 dep recipe，`catalog.toml` 没有版本线，
  产品 `LINES` 和 bundle `[deps]` 没有可选的线。
- `system` 能切，但要求宿主装对应的开发包，和 GreatSQL 现在“不依赖宿主 dev 包”
  的目标冲突，只能算 escape hatch。

## 2. 范围

| 槽 | 本期 | 说明 |
| --- | --- | --- |
| lz4 | 做 | 普通 CMake 库，先做，用来走通新槽的完整成本 |
| rapidjson | 做 | 纯头文件，验证无编译依赖的 managed 路径 |
| editline | 做 | 先实测 system，再加 managed；行为差异风险最高 |
| tirpc | 做 | pkg-config 接入，顺带评估去掉 gnu17 workaround |
| protobuf | 不做 | bundled 24.4 + abseil 已是 shared，managed 成本高收益低 |
| libaio、ncurses | 不改 | 加 system 会把宿主开发包重新变成前提 |
| boost | 不改 | `cmake/boost.cmake` 写死 bundled 路径和版本检查，没有别的分支 |
| libfido2 | 不改 | 当前 `WITH_FIDO=none`，开启会额外要求 libudev |

目标：

- lz4、rapidjson、editline、tirpc 四个槽支持 `bundled` / `managed` / `system`。
- 三种来源在 `plan`、`scheme`、`install` 里行为一致：图、configure 参数、运行时库
  收集都跟着来源走。
- **默认来源不变，仍是 bundled。** 本方案只补能力；是否把默认切成 managed 单独评估
  （会影响下载和构建节点，属于另一个决定）。

非目标：

- 不新增 CLI 参数，不改变 `--dep` 的语法。
- 不改变“非 managed 不加载 dep recipe、不下载、不构建”的短路规则。
- 不切换任何现有默认线或默认来源。

## 3. 每个槽的接入方式

MySQL 的 CMake 模块对这 4 个槽都只认 `bundled` / `system`，所以 managed 一律写成
`-DWITH_*=system`，再用模块自己的缓存变量把查找结果指到 phprt 前缀。

| 槽 | managed 的 configure | 说明 |
| --- | --- | --- |
| lz4 | `-DWITH_LZ4=system`<br>`-DLZ4_INCLUDE_DIR={dep:lz4}/include`<br>`-DLZ4_SYSTEM_LIBRARY={dep:lz4}/lib/liblz4.so` | `cmake/lz4.cmake` 找 `lz4frame.h` 和 `liblz4` |
| rapidjson | `-DWITH_RAPIDJSON=system`<br>`-DPATH_TO_RAPIDJSON={dep:rapidjson}/include` | 头文件库，只查 `rapidjson/rapidjson.h` |
| editline | `-DWITH_EDITLINE=system`<br>`-DFOUND_EDITLINE_READLINE={dep:libedit}/include`<br>`-DEDITLINE_LIBRARY={dep:libedit}/lib/libedit.so` | `readline.cmake` 会自己拼 `include/editline` |
| tirpc | `-DWITH_TIRPC=system` | 走 pkg-config；phprt 已把 dep 的 `lib/pkgconfig` 加进 `PKG_CONFIG_PATH` |
| protobuf | — | 本期不实现 |

**不要用 `CMAKE_PREFIX_PATH`。** zstd 的 managed 已经占用这个变量，多个
`-DCMAKE_PREFIX_PATH=...` 只会保留最后一个，先加的槽会静默失效。上面的表统一用
各模块自己的缓存变量，每个槽只改自己那一行。

依赖包和版本线：

| 槽 | package | 线 | 版本 |
| --- | --- | --- | --- |
| lz4 | `lz4` | 1.10 | 1.10.0（与源码包内置一致） |
| rapidjson | `rapidjson` | 1.1 | 1.1.0-06d58b9e（源码包内置的 master 快照） |
| editline | `libedit` | 3.1 | 3.1-20240808（与源码包内置的 fork 对齐） |
| tirpc | `libtirpc` | 1.3 | 1.3.5（与源码包内置一致） |

## 4. 通用改动清单

每个要加 managed 的槽都按同一组位置改，顺序固定：

1. `recipes/catalog.toml`：新增 `[<包名>]` 版本线数组（url + sha256）。
2. `recipes/upstream/<包名>.star`：上游查询规则。
3. `recipes/dep/<包名>.star`：构建 recipe；产物要能被运行时收集。
4. `recipes/products/greatsql/8.4.star`：
   - `LINES` 增加该槽允许的线；
   - `need(...)` 的 `sources` 加 `managed`；
   - `configure.managed` 增加上表的参数。
5. `recipes/bundles/greatsql/8.4.toml`：`[deps]` 写该槽的默认线。默认来源仍是
   `[dep_sources]` 里的 `bundled`，这一项本来就有，不改。
6. `tests/dep_source.rs`：补这个槽的三来源断言（图、configure、版本线）。
7. `docs/manual/GREATSQL.md`：来源表和对应说明。

不需要改 `src/`：来源解析、短路、选线和 configure 注入都已经支持，缺的只是数据。

## 5. 阶段与验收

每个阶段独立提交；每个阶段都必须做一次真实构建，不能只看 `plan`。

### M1：lz4

- 新增 `lz4` 的 catalog / upstream / dep recipe，线 1.10。
- 产品 `LINES` 加 `lz4 = ["1.10"]`，bundle `[deps]` 加 `lz4 = "1.10"`。
- 验收：
  - `plan` 三种来源的图与 configure 断言通过；
  - `phprt install greatsql@8.4 --dep 'lz4=source:managed' --parallel=4 --reset`；
  - `mysqld --version` 正常；
  - `ldd` 的 `liblz4.so.1` 来自安装树 `lib/phprt/`；
  - `scheme` 能导出回同一条 install 命令。

### M2：rapidjson

- 新增头文件 recipe，线 1.1；只安装 `include/rapidjson` 和许可证。
- 版本必须跟源码包内置的快照一致（`1.1.0-06d58b9e`）：正式 1.1.0 缺少
  `std::regex` 修复，MySQL 的 `HAVE_RAPIDJSON_WITH_STD_REGEX` 检查会失败。
- 产品 `LINES`、bundle `[deps]`、`need(...)` 同 M1。
- 验收：
  - plan 三来源断言通过；
  - 完整 install，确认 CMake 的 `HAVE_RAPIDJSON_WITH_STD_REGEX` 检查通过；
  - 不产生新的运行时库。

### M3：editline

1. 先用 `--dep 'editline=source:system'` 在宿主（已有 libedit-devel 3.1）跑完整构建，
   确认 CMake 探测通过，并实际运行 `bin/mysql` 的交互、历史和补全。
2. 通过后再加 `libedit` 的 dep recipe（线 3.1，版本对齐源码包里的
   3.1-20240808），补 managed 分支。
3. 验收：
   - system 和 managed 各一次完整 install；
   - `bin/mysql` 能启动、能补全；
   - `ldd` 多出 `libedit.so.1`，来源是 `lib/phprt/`（managed）或宿主（system）。

### M4：tirpc

- 新增 `libtirpc` recipe；关掉 GSSAPI，避免把 krb5 等拖进来。
- managed 只传 `-DWITH_TIRPC=system`，依靠 pkg-config 找 `.pc`。
- libtirpc 1.3.5 的 `auth_none.c` 还是 K&R 风格，GCC 15 默认 C23 会报错；
  recipe 在自己的 configure 里带 `CFLAGS=-O2 -std=gnu17`。
- 不用 autoconf flow：libtirpc 的 `distclean` 会删掉 `Makefile.in`，参数变化后
  再 configure 找不到输入文件；用 script flow，clean 只跑 `make clean`。
- 验收：
  - 完整 install；
  - CMake 的 `pkgcfg_lib_TIRPC_tirpc` 指向 phprt 前缀，`ldd` 的 `libtirpc.so.3`
    来自安装树；
  - **全局的 `-std=gnu17` 暂时保留**：默认来源还是 bundled，MySQL 自带的 tirpc
    仍需要它；只有把默认切到 managed，或给 libtirpc 打补丁去掉 K&R 原型后，
    才能删除这条 workaround。

### M5：protobuf（不做）

记录理由，避免以后重复评估：

- bundled 24.4 + abseil 20230802.1 已经按 shared 构建，装进 `lib/private/`；
  mysqld 的 `NEEDED` 里有 `libprotobuf-lite.so.24.4.0` 和 85 个 `libabsl_*.so`。
- managed 需要自己构建同版本 protobuf + abseil，并保证 `protoc`、`libprotoc` 和
  ABI 完全配套。
- 收益接近零，风险最大，保持 bundled / system。

### 通用验收

- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo fmt --all -- --check`
- 真实构建统一带 `--parallel=4`：本机 24 核 / 31Gi 内存，phprt 默认 23 路编 MySQL
  有 OOM 风险。
- 每个阶段的验证记录放 `tests/ci/history/<时间>-greatsql-<槽>-managed/`
  （`test.sh` + `note.md`）。

## 6. 风险

| 风险 | 处理 |
| --- | --- |
| `CMAKE_PREFIX_PATH` 被多个槽争用 | 统一改用模块自己的缓存变量，不用该变量 |
| editline 的 fork 行为差异 | 先切 system 完整构建并跑 `bin/mysql`，通过后再 managed |
| 运行时库收集漏项 | 每阶段用 `ldd` 核对，必须来自 `lib/phprt/`，不能落到 `.phprt/opt` 或系统 |
| 新增下载和构建时间影响默认安装 | 默认来源保持 bundled，managed 只通过 `--dep` 触发 |
| libtirpc 拖入 krb5 等可选后端 | recipe 里显式关闭，保持最小依赖 |
| 版本和源码包内置不一致 | 四个槽都对齐源码包内的版本，先求行为一致 |

## 7. 落地结果

- `docs/manual/GREATSQL.md` 的来源表、示例和 CMake 限制已同步。
- 本文已从 `docs/plan/` 移到 `docs/history/completed/`，`docs/README.md` 的
  未实现方案索引已移除，完成记录在 `docs/history/completed/README.md`。
- 默认来源仍保持 bundled。如果之后决定切换：单独开方案，改
  `recipes/bundles/greatsql/8.4.toml` 的 `[dep_sources]`、手册示例和默认值测试，
  不和本次改动混在一起。
