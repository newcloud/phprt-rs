2026-12-07 19:00 依赖的工具要求与产品解耦

背景：依赖节点的 `tools` 继承了产品 profile 的基线，`build.json` 里因此混进
`m4` / `pkg-config` / `patchelf` 这些产品工具。同一个 zlib 在 php 下和 nginx 下
工具列表不同，算出两个 `build_id`，跨产品复用失效。

改动：
- `recipes/defs.star`：`dep()` 给每个依赖注入产品无关的基线
  `tool("make", min = "4.0")` + `ar` + `ranlib` + `sh`；其余工具由 dep recipe 自己声明。
- `src/tools.rs`：`requirements()` 里依赖和工具只用节点自己的 `tools`；产品 profile
  的 `tools` 只作用于产品和组件。
- `src/build.rs`：产品输入（FrankenPHP 的 `php-path` 等）只进产品和组件的 `PATH`，
  不再进依赖；plan 和 run 两处一致，避免记录和实际执行不一致。
- 单测：同一 dep 在两个 profile 不同的产品下工具集相同；真实 recipes 里依赖带基线、
  不带 m4/pkg-config/patchelf。
- 文档：`TOOLS.md`、`PRODUCT.md`、`CONTRACT.md`、`DEP-STORE.md`、`DESIGN.md`、
  `USER.md`、`AGENTS.md`。

验证（`/tmp/opencode/dep-neutral`，先 nginx@1.30，再 php@8.6）：
- nginx：下载 / 解压 / 编译各 6 个。
- php：`下载完成: 9 个，已存在 1 个，复用 2 个`、
  `解压完成: 9 个，已存在 1 个，复用 2 个`、
  `编译完成: 10 个，复用 2 个，已构建跳过 1 个`；复用的是 openssl 和 zlib。
- 两个产品的 `.phprt-deps.json` 指向同一个 id：
  openssl `ffbb8b98b2db…`，zlib `cdd34a4a671a…`。
- `opt/zlib-ng-compat-2.3.3` 与 `opt/openssl-3.5.10` 各只有一个构建变体。
- zlib 的 `build.json` 工具 = `ar, make, ranlib, sh`；openssl = 这四项 + 自己声明的
  `perl`；两者都没有 m4 / pkg-config / patchelf。
- `nginx -V` 正常；`php -m` 有 openssl、zip。
- `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、
  `cargo test --workspace`、`cargo build --release` 全部通过。

没测：
- FrankenPHP 依赖构建时的 `PATH`（本机没有 ZTS PHP 树，没跑 frankenphp）；改动是
  plan / run 两处对称去掉 `input_bins`。
- toolchain 的 `cflags` 仍会进依赖的 `CFLAGS`：php@7.4 这类带兼容参数的系列，
  依赖 `build_id` 仍会和别的产品不同，这是本次没动的另一处耦合。
- 旧的 opt 条目不会自动消失，需要重装后 `opt gc` 回收。
