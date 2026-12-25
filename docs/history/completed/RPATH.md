# RPATH：phprt 安装期工具与内嵌后端的验证

状态：已完成（2026-12-25）。现行行为见 `docs/design/TOOLS.md` §1.1 和 `docs/manual/USER.md` 的运行时布局一节；本文仅作实施记录。

## 1. 做了什么

安装阶段改写 ELF rpath 用的 patchelf 原来写在 11 个产品 profile 的 `tools` 里
（`tool("patchelf", min = "0.13")`）。编译产品本身不需要它，需要它的是 phprt 的依赖隔离和
可搬移布局，所以改为 phprt 自己的声明：

- 新增 `packages/install-tools.toml`（`tools = [{ name = "patchelf", min = "0.13" }]`），由
  `src/install_tools.rs` 读取并校验；
- `tools::requirements` 的产品分支追加这份列表；dep / tool / 组件不加。解析、宿主优先、自建、
  state 记录、`--lock` 都沿用现有机制，`src/build.rs` 找 patchelf 路径的代码不变；
- 11 个产品 profile 删掉 `tool("patchelf", ...)`；`scripts/package.sh` 拆包时带上新文件。

验收（`tests/ci/history/20261225-1300-rpath-backend/`）：PHP 8.5 最小安装在宿主没有 patchelf
时自建 patchelf 0.19.3 并安装成功；默认 bundle 安装后 `php -m` 含 curl / openssl，`env -i php -v`
正常，全树没有非 `$ORIGIN` 的 RPATH。

## 2. 放弃的部分：内嵌 Rust 后端

原计划第二阶段在 `phprt.toml` 加 `rpath_backend`，用内嵌 Rust 库代替 patchelf 命令。两个候选
都在真实 PHP 安装上失败，第二阶段整体撤掉，只保留 patchelf：

| 库 | 结果 |
| --- | --- |
| oxipatch 0.1.0 | 写出坏文件：.dynstr 和程序头表迁到新 LOAD 段时，DT_STRTAB 少算了程序头表的 0x310 字节，加载器读到错位字符串，`bin/php` 报 `error while loading shared libraries: dclose`。`readelf` 按文件偏移读节头，看起来正常 |
| arwen 0.0.5 | 不写坏文件，但文件里原来没有 rpath、或新 rpath 比旧的长时直接报错（`Overlapping immovable sections`），`bin/php`、`libzstd.so` 第一次改写就失败 |
| `patchelf` crate（内置 patchelf 0.18 C++ 源码） | 未采用：GPL-3.0 与 phprt 的 MIT 冲突，且需要 C++17 编译器编 phprt |

两个库在小测试程序上的单元测试都能通过，只有真实大文件才暴露问题。以后再评估内嵌实现时，
验收必须用真实产品安装树。
