# 上游自管 LTO（`lto = "self"`）时静态库的 Strip

状态：已完成（2026-12-25）。现行规则见 `docs/design/CONTRACT.md` 的 `lto` 字段。

## 问题

```bash
cargo run -- install greatsql@8.4 --parallel 8 --lto --toolchain clang ...
```

```text
error: strip .phprt/greatsql-8.4.4-5/lib/libcoredumper.a 失败：/usr/bin/llvm-strip: error:
'.../libcoredumper.a(coredumper.c.o)': The file was not recognized as a valid object file
```

现行规则（`src/strip.rs` 的 `LTO_STATIC_ARGS`）：对应作用域开 LTO 时，`.a` 一律
`--strip-debug`。这条规则默认 `.a` 成员是 ELF，只对 phprt 注入的 LTO 配方成立：
GCC 配方和 Clang 配方都带 `-ffat-lto-objects`。

GreatSQL 声明 `lto = "self"`，phprt 只传 `-DWITH_LTO=ON`，LTO 参数由上游 CMake 加。
上游在 Clang 下只加 `-flto`，不加 `-ffat-lto-objects`，`.o` 是纯 LLVM bitcode
（文件头 `BC\xC0\xDE`），不是 ELF，`llvm-strip` 拒绝处理。

同一条命令在 GCC 下不报错。GCC 的 LTO 对象不管 fat 还是 slim 都是 ELF，LTO 数据在
`.gnu.lto_*` 段里，`strip --strip-debug` 能处理。

## 结论

`.a` 成员的格式由两项已知事实决定：

- recipe 的 `lto` 声明：是 phprt 注入，还是上游自管；
- 本次选中的编译器族：`gcc` 或 `clang`。

| LTO 方式 | 编译器族 | `.a` 成员 | 静态库 Strip |
| --- | --- | --- | --- |
| 关闭 | 任意 | 普通 ELF | 按配置的 `static_library_args` |
| phprt 注入 | gcc / clang | fat ELF（配方自带 `-ffat-lto-objects`） | `--strip-debug` |
| `self` | gcc | ELF（fat 或 slim 都是 ELF） | `--strip-debug` |
| `self` | clang | 上游没加 fat 参数时是纯 bitcode | 不 Strip |

- 可执行文件和共享库在三种方式下都照常按配置 Strip：链接完成后一定是原生 ELF。
- 不做运行时探测（不读文件头再决定跳过），也不加失败兜底：注入方式或 `self` + gcc
  下 Strip 仍失败时照样报错，说明配方或能力表写错了。
- `greatsql.star` 不新增字段。`lto = "self"` 已经是声明；在它旁边加注释说明 Clang 下
  静态库不 Strip 的原因。

## 声明位置

这是编译器族的属性，写进已有的能力表 `packages/toolchain.toml`，不在 Rust 里写
`if family == "clang"`：

```toml
[compilers.gcc.lto]
# GCC 的 LTO 对象始终是 ELF：上游自管 LTO 时静态库仍可 --strip-debug。
self_static_strip = true

[compilers.clang.lto]
# 上游自管 LTO 时不一定加 -ffat-lto-objects，.o 可能是纯 bitcode，llvm-strip 不认。
self_static_strip = false
```

- 字段必填，类型 bool；缺失或类型不对时加载报错（和 `allowed_linkers` 等字段一样，
  `src/lto.rs` 的未知字段提示要加上它）。

## 实现

1. `src/lto.rs`：`Recipe` 增加 `self_static_strip: bool`，从能力表读取并校验。
2. `src/strip.rs`：`run_with(prefix, policy, lto: bool)` 改为传静态库模式：

   ```rust
   pub enum StaticMode {
       Configured,   // LTO 关闭：用 static_library_args
       LtoKeep,      // --strip-debug，保留 LTO 段
       Skip,         // self + 族不允许：不处理 .a
   }
   ```

   由 `lto::Effective` 推出：`!enabled` → `Configured`；`enabled && !self_managed` →
   `LtoKeep`；`self_managed` → 看 `recipe.self_static_strip`，true 为 `LtoKeep`，
   false 为 `Skip`。推导函数放在 `Effective` 上，产品（`src/build.rs` 产品安装后）和
   依赖（依赖完成时）两处调用共用。
3. 依赖节点现在只记 `lto_enabled: bool`，改为记录推出的 `StaticMode`。
4. 构建签名：`Effective::identity_text()` 在 `mode=self` 时追加
   `self_static_strip=<bool>`，能力表改这个值会让受影响节点重建。
5. plan 输出：`Skip` 时在 Strip 段显示「静态库不 Strip（上游自管 LTO，clang 对象可能是
   bitcode）」，`--json` 同步输出该字段。

## 测试

- `src/strip.rs` 单元测试：`Skip` 时 `.a` 不变，`.so` 和可执行文件照常 Strip；
  `LtoKeep` 维持现有 GCC / Clang fat 归档用例。再加一个 Clang 非 fat（`-flto=thin`，
  无 `-ffat-lto-objects`）归档用例，证明 `llvm-strip --strip-debug` 确实失败，作为
  `self_static_strip = false` 的依据。
- `src/lto.rs`：能力表缺 `self_static_strip` 时报错；`Effective` → `StaticMode` 推导
  覆盖四种组合。
- `tests/lto_policy.rs`：GreatSQL（`lto = "self"`）在 `--toolchain clang --lto` 下 plan
  显示静态库不 Strip，`--toolchain gcc --lto` 下不显示。
- 实测：重跑问题里的 GreatSQL Clang LTO 安装（`--parallel 8`），确认通过且
  `lib/*.a` 未被修改；GCC LTO 下 `lib/*.a` 仍去掉调试信息。验证记录放
  `tests/ci/history/<时间戳>-lto-self-strip/`。

## 落地后同步

- `docs/design/CONTRACT.md`：`lto` 字段说明写上 `self` 时静态库 Strip 的规则。
- `docs/design/TOOLS.md`：能力表 `[compilers.<族>.lto]` 字段表加 `self_static_strip`。
- `docs/manual/USER.md`：LTO 段和 Strip 段两处静态库规则补上 `self` + clang 不 Strip，
  以及 plan 输出的新行。
- 本文移到 `docs/history/completed/`，更新 `docs/README.md` 索引。

## 不在本方案内

Clang 下 GreatSQL 安装出的 `.a`（如 `libmysqlclient.a`）是纯 bitcode，只能被同版本或
更新的 LLVM 做 LTO 链接；GCC 或不开 LTO 的使用方链接会失败。这和 Strip 无关。是否让
GreatSQL 在 Clang 下补 `-ffat-lto-objects`（改上游行为）另行决定。
