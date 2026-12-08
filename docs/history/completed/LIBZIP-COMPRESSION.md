# libzip 压缩后端（bzip2 / lzma / zstd）

状态：已完成（2026-12-08，5825d9b）。仅作历史；现行行为见
[FEATURES.md](../../design/FEATURES.md) §3.1 / §4 和 [USER.md](../../manual/USER.md) §10.3。
代码与本文冲突时以代码实际行为为准。

## 1. 目标

按 Fedora `libzip.spec` 的 `%build` 配置，给 libzip 补上 RPM 已启用的三个压缩后端：

```cmake
-DENABLE_BZIP2:BOOL=ON
-DENABLE_LZMA:BOOL=ON
-DENABLE_ZSTD:BOOL=ON
```

做成一个依赖库 feature，并默认开启。`ENABLE_OPENSSL=ON` 已经由现有 `encryption`
feature 覆盖，zlib 是固定依赖，本次不动。

## 2. 现状与缺口

`recipes/dep/libzip.star` 当前把三个后端显式关掉，并且仓库里没有对应依赖库：

```python
"-DENABLE_LZMA=OFF",
"-DENABLE_ZSTD=OFF",
"-DENABLE_BZIP2=OFF",
```

`recipes/dep/` 和 `recipes/catalog.toml` 里都没有 bzip2、xz、zstd，只有 zlib。
所以本次不只是改 libzip 的 configure 参数，还要新增三个 dep recipe、catalog 段和
`recipes/upstream/*.star`（否则 `cargo test -p phprt-upstream` 的脚本清单检查会失败）。

## 3. 为什么是一个 feature，不是三个

libzip 用标准 `find_package(BZip2)` / `find_package(LibLZMA)` 和自带的
`cmake/Findzstd.cmake`，三者都靠 `CMAKE_PREFIX_PATH`（或 `libzstd` 的 pkg-config）定位。

如果拆成三个 feature，每个都追加一条 `-DCMAKE_PREFIX_PATH`，三个同时开启时后面的
`-D` 会覆盖前面的，bzip2 / xz 的路径被丢掉；libzip 的 CMake 只会打一条
`message(WARNING)` 然后静默关掉对应后端，看起来开了、实际没编进去。

因此做成单 feature `compression`，一次追加包含全部四个依赖前缀的
`CMAKE_PREFIX_PATH`。这也和 RPM「三个一起 ON」一致。

需要单独控制某一个后端时，才改用每个 feature 传具体库变量
（`-DBZIP2_LIBRARY_RELEASE` / `-DLIBLZMA_LIBRARY` / `-Dzstd_LIBRARY`）；本次不做。

## 4. 新增依赖

| 库 | 版本 | 构建方式 | 关键点 |
| --- | --- | --- | --- |
| bzip2 | 1.0.8 | `script` flow | 上游没有 configure；`make` 产 `libbz2.a`，`make -f Makefile-libbz2_so` 产共享库；上游 `install` 不装 `.so`，要手工补 |
| xz | 5.8.5 | autoconf | 发行包自带 configure；只留 liblzma，关掉工具和 NLS；`--with-pic` |
| zstd | 1.6.0 | cmake | 关 programs / tests / contrib；同时产静态库和共享库；1.6.0 是 2026-11 的 CVE 修复版 |

catalog：

```toml
[bzip2]
"1.0" = [ { version = "1.0.8", url = "https://sourceware.org/pub/bzip2/bzip2-1.0.8.tar.gz", sha256 = "<下载后计算>" } ]

[xz]
"5.8" = [ { version = "5.8.5", url = "https://github.com/tukaani-project/xz/releases/download/v5.8.5/xz-5.8.5.tar.xz", sha256 = "753b33d20371fc0765e202763ef7771000b255fcb0b73951cf8c2baa86be47d2" } ]

[zstd]
"1.6" = [ { version = "1.6.0", url = "https://github.com/meta/zstd/releases/download/v1.6.0/zstd-1.6.0.tar.gz", sha256 = "2ba599ae2a257976278e7e71e998433a387bfd18aa7b78678229fd5d84f5e9b8" } ]
```

upstream 脚本：

- `bzip2`：`https://sourceware.org/pub/bzip2/` 目录索引。
- `xz`：`tukaani-project/xz.git/info/refs` 的 tag。
- `zstd`：`meta/zstd.git/info/refs` 的 tag（`facebook/zstd` 已转到 `meta/zstd`，写最终站点）。

## 5. libzip feature

`recipes/dep/libzip.star` 新增：

```python
"compression": feature(
    needs = ["bzip2", "xz", "zstd"],
    configure = [
        "-DENABLE_BZIP2=ON",
        "-DENABLE_LZMA=ON",
        "-DENABLE_ZSTD=ON",
        "-DCMAKE_PREFIX_PATH={dep:zlib};{dep:bzip2};{dep:xz};{dep:zstd}",
    ],
    disable = [
        "-DENABLE_BZIP2=OFF",
        "-DENABLE_LZMA=OFF",
        "-DENABLE_ZSTD=OFF",
    ],
),
```

同时删掉 base `build.configure` 里的三条 `=OFF`，交给 feature 的 `disable`。
`encryption` 保持不变。

## 6. 默认值

`recipes/bundles/defaults.toml`：

```toml
[deps]
bzip2 = "bzip2@1.0"
xz = "xz@5.8"
zstd = "zstd@1.6"

[dep_features]
libzip = ["compression"]
```

- 全局 `[dep_features]` 的 key 是具体包名 `libzip`。
- 补 `[deps]` 是为了给三条线明确默认，避免“自动使用唯一可用线”的提示。
- 这些 `[deps]` 只在依赖槽真正进入依赖图时生效，不会引入新的构建。

PHP 现有 `[component_presets].zip = { deps = { libzip = ["encryption"] } }` 不用动，
全局默认会和它取并集。

## 7. 运行时

`deploy_libs()` 沿 `needs` / 已启用 feature 的 `needs` 把依赖的 `.so` 复制进
`lib/phprt`，所以 libbz2 / liblzma / libzstd 会自动进运行目录；PHP 的 `lib/*.so`
rpath 是 `$ORIGIN/phprt`，不需要改 profile。

构建期的组件步骤（如 `ffi`）会运行产品自己的 `php`，而 `php` 已经链接了 libzip。
libzip 的传递依赖不在该组件的 `link_closure` 里，因此组件步骤的 `LD_LIBRARY_PATH`
额外追加产品依赖闭包的 `lib` / `lib64`；否则构建中途 `php` 会因找不到
`libbz2.so.1.0` 退出。

## 8. 落地后要同步的现行文档

- `docs/design/FEATURES.md` §3.1：加 libzip 三个压缩后端的处置行。
- `docs/design/FEATURES.md` §4：当前全局默认补 `[dep_features] libzip = ["compression"]`。
- `docs/README.md`：把本文从“未实现方案”移到“已完成方案”时更新索引。

## 9. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release

cargo run -- plan php@8.5
cargo run -- plan php@8.5 --component 'zip=dep:libzip[-compression]'
cargo run -- audit php@8.5
cargo run -- install php@8.5
```

- `plan` 默认：libzip 的 configure 出现三个 `=ON`，`CMAKE_PREFIX_PATH` 含 zlib、bzip2、xz、zstd，依赖顺序含三个新库。
- `plan` 显式关闭：出现三个 `=OFF`，且 plan 里没有 bzip2 / xz / zstd。
- `install` 后 `ldd .phprt/php-*/lib/phprt/libzip.so` 能看到 `libbz2` / `liblzma` / `libzstd`。
