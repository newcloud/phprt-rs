# 2027-01-01 20:40 PostGIS 依赖拆分接入

按 `docs/plan/PGSQL-PRODUCT.md` §4.1 新增 PostGIS 的四个独立依赖库，未接入 PostGIS 本体：

- `packages/dep/geos/`：GEOS 3.14.1（C++17，CMake）
- `packages/dep/proj/`：PROJ 9.6.2（C++17，CMake；复用 `sqlite`，关闭 TIFF / CURL，
  内嵌 proj.db）
- `packages/dep/json-c/`：JSON-C 0.18-20240915（CMake）
- `packages/dep/protobuf-c/`：protobuf-c 1.5.2（autoconf，依赖 `protobuf` 24.4）

## 验证方式

未在仓库 pgsql 产品里加 PostGIS 集成，只在临时资源副本中把四个 dep 加入 pgsql 的
`needs` 后跑 `phprt install pgsql@18`，验证四个库能独立构建安装。安装后做各自的最小检查：

- GEOS：`geos-config --version` → 3.14.1
- PROJ：`projinfo EPSG:4326`、`cs2cs EPSG:4326 EPSG:3857`
- JSON-C：`pkg-config --modversion json-c` → 0.18
- protobuf-c：`pkg-config --modversion libprotobuf-c` → 1.5.2；用
  `protoc --plugin=protoc-gen-c=...` 生成一个最小 `.proto` 的 C 代码

## 构建中处理的兼容问题

1. **PROJ 关闭 CURL 时必须同时关闭 projsync**：`src/apps/CMakeLists.txt` 在
   `ENABLE_CURL=OFF` 且 `BUILD_PROJSYNC=ON` 时报 `projsync requires Curl`；recipe 已加
   `-DBUILD_PROJSYNC=OFF`。
2. **protobuf-c 的 C++ 编译需要 `<cstdint>`**：protobuf 24 的 abseil 20230802 在 GCC 15
   下缺传递包含，recipe 用 `CXXFLAGS=-O2 -include cstdint`。
3. **protobuf.pc 带出 utf8 静态库**：phprt 的 shared 变体清理会删掉前缀里的 `.a`，
   protobuf-c 通过 `script` flow 从 `pkg-config --libs protobuf` 过滤
   `-lutf8_validity` / `-lutf8_range`，只保留 `libprotoc` / `libprotobuf` 和 absl 动态库；
   同时显式传 `PROTOC`，避免回退到宿主旧版 protoc。

## 结果

四个 dep 构建与最小 smoke 全部通过；`cargo test -p phprt-upstream` 通过；
`phprt plan pgsql@18` 仍正常（仓库产品未引入这些依赖）。
