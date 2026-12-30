# 包级 LTO 声明与原生开关

状态：已完成（2026-12-24；当前工作区已实现，尚未单独提交 commit）。现行行为见
[CONTRACT.md](../../design/CONTRACT.md) 的 LTO 策略、[TOOLS.md](../../design/TOOLS.md)
和 [USER.md](../../manual/USER.md)；本文只记录当时的取舍、实测证据和未验证事项，
不作实施依据。

## 1. 背景

LTO 策略已经分成两个作用域：

- Product LTO：Product、组件、扩展，使用 `[product_build.lto]` 覆盖平台默认；
- Build Environment LTO：依赖，使用 Platform 的 `[toolchain.lto]`。

并非所有包都能直接接受 phprt 统一注入的 LTO 参数：

- `libaio 0.3.113` 用内联汇编 `.symver` 做符号版本，GCC LTO 会触发
  `invalid attempt to declare external version name as default`；Fedora 43 的
  `libaio.spec` 用 `%define _lto_cflags %{nil}` 整体关闭该包 LTO。
- `GreatSQL 8.4.4`（MySQL 8.4 分支）的 CMake 自己有 `WITH_LTO` 开关：默认 `OFF`，
  `FPROFILE_USE=ON` 时才默认 `ON`。开启时 CMake 自己往 `CMAKE_C_FLAGS` /
  `CMAKE_CXX_FLAGS` 追加 `-flto`，往 `CMAKE_CXX_LINK_FLAGS` /
  `CMAKE_SHARED_LINKER_FLAGS` 追加 `-flto=<nproc>`，并设置 `gcc-ar` / `gcc-ranlib`。
  另外，只要外部 flags 已经包含 ` -flto`，CMake 会设置
  `CMAKE_COMPILER_FLAG_WITH_LTO=1`，让部分 `WITH_LTO OR
  CMAKE_COMPILER_FLAG_WITH_LTO` 分支生效。

## 2. Fedora 43 的实测对照

Fedora 43 宿主机：

```text
%{_lto_cflags} = -flto=auto -ffat-lto-objects
%{optflags}    = -O2 -flto=auto -ffat-lto-objects ... -specs=...redhat-annobin...
```

`libaio.spec`：

```spec
%build
# This package uses ASMs to implement symbol versioning and is thus
# incompatible with LTO
%define _lto_cflags %{nil}
```

`/home/z/testphp/source/mysql8.4-8.4.13.1-1.fc43.src/mysql8.4.spec` 第 618-626 行
同时传了：

```spec
-DCMAKE_C_FLAGS="%{optflags}%{?with_debug: ...}" \
-DCMAKE_CXX_FLAGS="%{optflags}%{?with_debug: ...}" \
-DCMAKE_EXE_LINKER_FLAGS="-pie %{build_ldflags}" \
-DWITH_LTO=ON \
...
-DCMAKE_C_LINK_FLAGS="%{build_ldflags}" \
-DCMAKE_CXX_LINK_FLAGS="%{build_ldflags}" \
```

已用 dnf 安装的 `mysql-server-8.4.13.1-1.fc43` 验证：RPM 的 `%{OPTFLAGS}` 含
`-flto=auto -ffat-lto-objects`，临时实例能正常启动并返回 `8.4.13`。最终 ELF 已被
链接和打包处理，看不到 `.comment` / `.gnu.lto*` 段。

## 3. GreatSQL 的实测结论

当前 phprt 的 `product_lto` 已启用统一 GCC 配方（`-flto=auto
-ffat-lto-objects`、`gcc-ar` / `gcc-ranlib`），但实际 GreatSQL 构建中：

- `greatsql.star` 显式传了 `-DCMAKE_C_FLAGS=...` / `-DCMAKE_CXX_FLAGS=...`，CMake
  忽略环境变量注入的 `CFLAGS` / `CXXFLAGS`；
- 实际 `CMAKE_C_FLAGS` / `CMAKE_CXX_FLAGS` 只有 recipe 自己的参数和上游
  `WITH_LTO` 追加的 `-flto`，没有 `-flto=auto` / `-ffat-lto-objects`；
- 链接参数只有上游的 `-flto=24`；
- 归档使用上游 `WITH_LTO` 找到的 `/usr/bin/gcc-ar` / `/usr/bin/gcc-ranlib`。

因此 GreatSQL 实际走的是“上游开关自己管理 LTO”。另测出 phprt 当时实现的临时
`dep(..., lto = False)` / `toolchain(..., lto = False)` 入口不一致，统一改为 recipe
顶层三态声明。

## 4. 采用的方案：`off | on | self` 三态 + `self` 互斥

最终采用：

```python
lto = "on"    # 默认；phprt 按 packages/toolchain.toml 统一注入
lto = "off"   # 不参与 LTO
lto = "self"  # recipe 自己读取 ctx["lto"]，通过上游选项控制
```

- 顶层 `lto` 只允许 Product / Dep Recipe；省略等价于 `"on"`；组件和工具不接受该
  字段；`toolchain(...)` 不再带 `lto`。非法值（含旧布尔值）解析期报错。
- `"off"`：
  - Dep：只关闭该节点，其他依赖继续按 Build Environment LTO 执行（libaio）；
  - Product：产品不支持 LTO；Product LTO 有效开启时解析期报错并提示
    `--no-lto`（PHP）。
- `"self"`：
  - recipe 通过 `ctx["lto"]` 读取当前作用域策略（Product Recipe 读 Product LTO，
    Dep Recipe 读 Build Environment LTO）；
  - phprt 不注入统一 LTO 的 CFLAGS / CXXFLAGS / LDFLAGS 和 AR / RANLIB；
  - 有效 LTO 仍记为开启：Strip 跳过、marker / build_id 身份和 `build.json` 记录
    保持；`build.json` 和身份文本增加 `mode: "self"` 与 `"on"` 区分；
  - 仍校验编译器族、`allowed_linkers` 和 LTO 插件；组件 / 工具没有 `ctx["lto"]`。
- `ctx["lto"]` 进入 `DeclarationKey` 和声明缓存键。元数据加载在策略解析前按 false
  求值，策略解析后目标解析改用带实际策略的缓存。

### 4.1 实际迁移

- `packages/product/php-*/php.star`：删除 `toolchain(..., lto = False)`，改为
  `product(..., lto = "off")`。
- `packages/dep/libaio/libaio.star`：`dep(..., lto = "off")`。
- `packages/product/greatsql/greatsql.star`：

  ```python
  def target(ctx):
      lto = "-DWITH_LTO=ON" if ctx["lto"] else "-DWITH_LTO=OFF"
      return product(
          lto = "self",
          build = cmake(configure = [..., lto]),
          ...
      )
  ```

- 保留 GreatSQL 的 `deps = {"openssl": ["apps"]}`（与 LTO 无关，用于安装
  `my_openssl`）。

### 4.2 未采用的备选

- **Fedora MySQL 式双重参数**：phprt 继续统一注入，同时 recipe 传
  `-DWITH_LTO=ON`。这需要先把 phprt 参数合并进 recipe 明确设置的 CMake cache
  flags，否则环境变量注入会被忽略；还会出现 `-flto=auto` 后追加 `-flto` 的顺序
  问题，因此不采用。
- **正交 `lto_inject` 字段**：目前没有需要“既传上游开关又保留统一注入”的第二个
  包，先不增加状态组合。
- **Clang 下的差异（仅源码分析，未实测、未确认）**：GreatSQL 的 CMake `IF(WITH_LTO)`
  对 Clang 追加的是 full LTO 的 `-flto`，不是任务 3 计划的 ThinLTO `-flto=thin`；
  `-flto=<N>` 探测失败后回退为普通 `-flto`；只在 GNU 分支设置 `gcc-ar` /
  `gcc-ranlib`，不会切到 `llvm-ar` / `llvm-ranlib`，也不校验 Clang 链接器插件。
  这与 `docs/history/completed/CLANG-LTO.md` 的 Clang ThinLTO 配方尚未对齐，留待 Clang LTO
  任务单独验证。

## 5. 验收

- `lto` 三态解析、非法值报错、Product / Dep 作用域和 `ctx["lto"]` 声明缓存；
- `off` 节点不注入 LTO，其他节点不受影响；`self` 节点不注入统一参数 / AR / RANLIB，
  但 `build.json` / 身份记 `mode: "self"`，Strip 按开启处理；
- GreatSQL / libaio / PHP 的真实 recipe 声明；
- 端到端测试与 `plan greatsql@8.4 --json` 的 `-DWITH_LTO=ON/OFF` 切换。
