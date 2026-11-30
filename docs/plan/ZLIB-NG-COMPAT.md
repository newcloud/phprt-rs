# zlib-ng-compat 替换 zlib（PHP 8.1–8.6 / nginx 1.29–1.31）

状态：方案，未实现。实现后按第 9 节同步现行文档；代码与本文冲突时以代码实际行为为准。

## 1. 目标与范围

把下列产品的默认 zlib 从上游 zlib 1.3 换成 zlib-ng 的 compat 构建。zlib-ng
用 `--zlib-compat` 编译，产物仍是 `libz.so.1` + `zlib.h`，对消费者保持同一套
ABI / 头文件。

| 产品 | 系列 | 默认 zlib |
| --- | --- | --- |
| PHP | 8.1 / 8.2 / 8.3 / 8.4 / 8.5 / 8.6 | `zlib-ng-compat@2.3` |
| PHP | 7.4 / 8.0 | 保持 `zlib` 1.3，不改 |
| nginx | 1.29 / 1.30 / 1.31 | `zlib-ng-compat@2.3` |

这里的 `2.3` 是 zlib-ng 的版本线，具体补丁由 catalog 决定（当前按 2.3.3 计划）。
PHP 7.4 / 8.0 不声明 zlib-ng 兼容性；验收只核对它们仍然使用上游 zlib 1.3。

默认值写在 bundle 的 `[deps]`。显式 `--dep zlib=1.3` 仍然可以退回上游 zlib，
因为消费者允许的 zlib 线仍是 1.3。

## 2. 现状

- catalog 只有 `[zlib]` 1.3（当前 1.3.2），没有 zlib-ng。
- PHP 7.4–8.6 和 nginx 1.29–1.31 的 bundle `[deps]` 都写 `zlib = "1.3"`。
- `components/php/zlib.star` 的 `PRODUCT_LINES` 各系列都是 `["1.3"]`。
- `components/php/gd.star` 的 `IMAGE_LINES` 里 zlib 是 `["1.3"]`；
  `components/php/memcached.star` 的 `LINES["3.4"]` 里 zlib 是 `["1.3"]`；
  nginx 三个产品 recipe 的 `LINES` 里 zlib 也是 `["1.3"]`。
- dep recipe 文件名、catalog 段名、`target.name` 目前是 1:1；构建目录是
  `build/<name>/<archive-stem>`，安装前缀是 `deps/<name>-<version>`。
- state 的 `line` 是纯版本线；`bindings` 也是 `name -> line`。

## 3. 设计决定

### 3.1 三种身份

本方案必须把三个名字分开，不能混用：

| 身份 | 例子 | 用途 |
| --- | --- | --- |
| 逻辑依赖 | `zlib` | `needs`、`{dep:zlib}`、图节点、state 的 key |
| provider / recipe | `zlib-ng-compat` | recipe 文件、构建目录、安装前缀、构建签名 |
| catalog source | `zlib-ng` | 版本线、URL、sha256、upstream、下载缓存 |

消费者永远只看到逻辑名 `zlib`。provider 只在选择、构建路径和 state 的 line 编码里出现。

### 3.2 catalog 与 recipe

catalog 只增加源码段，不增加 alias，也不使用 `ref`：

```toml
[zlib-ng]
# zlib-ng 2.3 的源码；compat 构建由 recipe 的 --zlib-compat 决定。
"2.3" = [ { version = "2.3.3", url = "https://github.com/zlib-ng/zlib-ng/archive/refs/tags/2.3.3.tar.gz", sha256 = "<实现时回填>" } ]
```

新增两个 dep recipe：

- `recipes/dep/zlib-ng.star`：native 构建。
  - 不写 `CATALOG`，默认使用 `[zlib-ng]`；
  - 不写 `COMPAT`；
  - `configure` 不带 `--zlib-compat`；
  - 产物 `lib/libz-ng.so`（SONAME `libz-ng.so.2`）。
- `recipes/dep/zlib-ng-compat.star`：compat provider。
  - `CATALOG = "zlib-ng"`；
  - `COMPAT = {"2.3": {"zlib": ["1.3"]}}`；
  - `dep(name = "zlib", ...)`，逻辑名是 `zlib`，文件名/provider 名是 `zlib-ng-compat`；
  - `configure` 带 `--zlib-compat`；
  - 产物 `lib/libz.so`（SONAME `libz.so.1`）。

`CATALOG` 和 `COMPAT` 都必须是 recipe 的顶层元数据，和 `LINES` / `PRODUCT_LINES`
同级。不能写成 `dep(catalog = "zlib-ng")`：加载器必须先拿到源码的
`version` / `url` / `sha256` 才能执行 `target(ctx)`。

catalog 不写 `[zlib-ng-compat]`，也不写 `ref`。provider 不是 catalog 条目，
因此不会被 `bind::resolve` 自动绑定。

### 3.3 选择语法

CLI：

```bash
phprt install php@8.5
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3
phprt install php@8.5 --dep zlib=1.3
phprt install php@8.5 --dep zlib=zlib-ng-compat@2.3.3
```

bundle：

```toml
[deps]
zlib = "zlib-ng-compat@2.3"
```

规则：

- `NAME=LINE`：默认实现（当前就是上游 zlib）。
- `NAME=PROVIDER@LINE`：用 provider 的线替代逻辑依赖。
- `NAME=PROVIDER@VERSION`：CLI 可以精确到补丁；bundle 只写线，不写补丁号。
- `--dep zlib-ng-compat=2.3` 报错：provider 不是 catalog 条目，必须通过逻辑名选择。
- `--dep zlib=zlib-ng@2.3` 报错：native 没有 `COMPAT`，不能替代 zlib；要用 native
  只能作为独立依赖 `--dep zlib-ng=2.3`，并由组件 `needs = ["zlib-ng"]`。
- `--dep zlib=openssl@3.5` 报错：`openssl` 没有声明提供 `zlib`。

### 3.4 兼容矩阵

`COMPAT` 的 key 是 provider 自己的线，value 是它能替代的逻辑依赖线：

```python
COMPAT = {
    "2.3": {"zlib": ["1.3"]},
}
```

求解时：

```text
allowed(zlib) = catalog[zlib].lines
              ∩ product.LINES[zlib]
              ∩ 已选组件的 PRODUCT_LINES / PRODUCT_DEP_LINES

ok = COMPAT[provider_line]["zlib"] ∩ allowed(zlib) ≠ ∅
```

消费者 recipe 一行不改：

- `components/php/zlib.star` 仍是 `PRODUCT_LINES = ["1.3"]`；
- `gd` 的 `IMAGE_LINES` 仍是 zlib 1.3；
- `memcached` 的 `LINES["3.4"]` 仍是 zlib 1.3；
- nginx 三个产品 recipe 的 `LINES` 仍是 zlib 1.3。

provider 的 2.3 线映射到逻辑 1.3，所以这些约束全部通过。新增兼容性只改
`zlib-ng-compat.star` 的 `COMPAT`，不扩散到消费者。

## 4. 改动清单

### 4.1 catalog / upstream

- `recipes/catalog.toml`：新增 `[zlib-ng]` 的 `"2.3"` 线；保留 `[zlib]` 1.3。
- `recipes/upstream/zlib-ng.star`：查询 zlib-ng 的 tag（`2.3.3` 这类，标签不带 `v`），
  写 `https://github.com/zlib-ng/zlib-ng/archive/refs/tags/{link}.tar.gz`。
- 不新增 `recipes/upstream/zlib-ng-compat.star`；provider 跟随 source 的更新。
- `catalog update zlib-ng` 更新源码；`catalog update zlib-ng-compat` 应报
  “catalog 里没有这个组件”，文档写明更新 source。
- `docs/CATALOG-UPDATE.md` 的组件数从 54 改为 55（只多一个 source，没有 alias）。

### 4.2 dep recipe

- 新增 `recipes/dep/zlib-ng.star`（native）。
- 新增 `recipes/dep/zlib-ng-compat.star`（provider）。
- `zlib-ng-compat.star` 的 `target.name` 是 `zlib`；文件名校验要允许 provider
  recipe 的 `name` 与文件名不同，条件是存在 `CATALOG` 和 `COMPAT`，且
  `COMPAT` 的内层 key 等于 `name`。
- 两个 recipe 的 `needs` 都为空；不需要 `tools`（`make` / `cc` / `ar` 来自产品
  profile）。
- 构建签名必须包含 provider 和 source，避免切换 provider 后复用旧构建。

### 4.3 bundle 默认值

只改 `[deps]` 的默认线：

| 文件 | 现在 | 方案 |
| --- | --- | --- |
| `bundles/php/8.1.toml` ~ `8.6.toml` | `zlib = "1.3"` | `zlib = "zlib-ng-compat@2.3"` |
| `bundles/php/7.4.toml` / `8.0.toml` | `zlib = "1.3"` | 不改 |
| `bundles/nginx/1.29.toml` / `1.30.toml` / `1.31.toml` | `zlib = "1.3"` | `zlib = "zlib-ng-compat@2.3"` |

`[default_components]` 里的 `zlib = {}` 不变，不写 `version:`。组件允许的线
（zlib / gd / memcached / nginx）不改。

### 4.4 求解与绑定

- `RecipeMeta` 增加 `catalog` / `compat` 元数据；`load_metas` 解析并校验。
- `bind::resolve` 解析 `provider@line`；
  - provider 不在 catalog 里，不参与自动绑定；
  - 选择 provider 时用 `CATALOG` 找源码线，用 `COMPAT` 求交；
  - `zlib-ng` native 仍是普通 dep，单线时可能被自动绑定；不在闭包就不构建。
- `load_targets` 改为按绑定选 recipe：
  - `zlib = "zlib-ng-compat@2.3"` 加载 `dep/zlib-ng-compat.star`；
  - 从 `[zlib-ng]` 的 2.3 线注入 `self`；
  - `target.name = "zlib"`，`provider = "zlib-ng-compat"`，`catalog = "zlib-ng"`；
  - 不再加载 `dep/zlib.star`，避免两个 `dep:zlib` 节点。
- `zlib-ng-compat` 不是 catalog 条目，`--dep zlib-ng-compat=2.3` 和 bundle 里直接写
  provider 都要报错。

### 4.5 路径与构建

构建目录、安装前缀、下载缓存按三种身份分开：

```text
build/zlib-ng-compat/<archive-stem>     # compat
build/zlib-ng/<archive-stem>            # native
build/zlib/<archive-stem>               # 上游 zlib

deps/zlib-ng-compat-2.3.3               # compat 前缀
deps/zlib-ng-2.3.3                      # native 前缀
deps/zlib-1.3.2                         # 上游 zlib 前缀

downloads/zlib-ng/<archive>             # native / compat 共用一份缓存
```

叶子是压缩包的 stem：GitHub archive 的 stem 是 `2.3.3`，发布包名是
`zlib-ng-2.3.3.tar.gz` 时 stem 才是 `zlib-ng-2.3.3`。两种情况下父目录都分别是
`zlib-ng-compat` 和 `zlib-ng`，不会互相覆盖。

需要改的公共路径点：

- `layout::build_dir_of` 用 `build_key = provider 或 name`；
- `sources::collect` 的 `unpack` 用 `build_key`，`archive` 用
  `cache_key = catalog 或 name`；
- `render` 的 `build_dir` / `prefix` 用 `build_key`；
- `build.rs` 的 `work_dir` / `dep_prefix` / `link_prefixes` / `deploy_libs` 用
  `build_key`；
- `{build}` / `{source:zlib}` / `{dep:zlib}` 指向 provider 的目录；
- `{source:zlib-ng}` / `{dep:zlib-ng}` 指向 native。

如果 native 和 compat 同时被选中，两者各解压一份，但只下载一份；下载阶段按
archive 去重，解压阶段按 unpack 各做一次。

### 4.6 state / lock / marker

状态里不加 `provider` 字段，用 `line` 编码：

```text
deps.zlib.line     = "zlib-ng-compat@2.3"
deps.zlib.version  = "2.3.3"
bindings.zlib      = "zlib-ng-compat@2.3"
```

规则：

- 旧 state 的裸线 `"1.3"` 按默认实现读；
- 注入 recipe 的 `ctx["self"]["line"]` 仍是纯线 `2.3`，provider recipe 里的
  `self["line"] == "2.3"` 才正常；
- `--lock`、`scheme --lock`、`myphp` marker 必须输出编码后的
  `--dep zlib=zlib-ng-compat@2.3`；
- `update` 从 state 解析 provider，再在 `[zlib-ng]` 的 2.3 线内升级补丁；
- 切换回真 zlib 时写 `--dep zlib=1.3`，state 的 line 恢复为 `1.3`。

### 4.7 输出与错误

`plan` 至少显示逻辑节点、provider、source 和构建路径，例如：

```text
dep:zlib 2.3.3  provider zlib-ng-compat  source zlib-ng  compat zlib 1.3
  build   .phprt/build/zlib-ng-compat/zlib-ng-2.3.3
  prefix  .phprt/php-8.5.13/deps/zlib-ng-compat-2.3.3
```

错误信息要能区分：

- provider 没有 `COMPAT`；
- provider 的线未在 `CATALOG` 里声明；
- `COMPAT` 不支持当前逻辑线；
- provider 不是 catalog 条目；
- native 被当成 provider；
- bundle 里直接写 provider。

## 5. 加载期校验

- `CATALOG` 必须存在，指向 dep source；不能指向产品 / 组件。
- `CATALOG` 目标不能自己再写 `CATALOG`（禁止链式）；不能指向自己。
- `CATALOG` 和 `COMPAT` 必须同时出现：
  - 有 `CATALOG`、没有 `COMPAT`：报错；
  - 有 `COMPAT`、没有 `CATALOG`：报错。
- `COMPAT` 的 key 必须是 `CATALOG` 里存在的线。
- `COMPAT` 的内层 key 必须等于 recipe 的 `name`（先限制一个 provider 只提供一个
  逻辑名）。
- `COMPAT` 的 value 必须是逻辑依赖 catalog 里存在的线，且逻辑依赖必须是 dep。
- `zlib-ng-compat` 的 `name = "zlib"`、文件 stem 是 `zlib-ng-compat`；
  `target.name != file.name` 仅对带 `CATALOG` + `COMPAT` 的 provider 放行。
- `[zlib-ng]` 必须有同名 recipe（`zlib-ng.star`）；provider recipe 不需要自己的
  catalog 段。

## 6. 验收

### 6.1 静态检查

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release
cargo run -- audit php@8.5
```

### 6.2 选线

```bash
# PHP 8.1–8.6 默认必须是 zlib-ng-compat 2.3.3
for s in 8.1 8.2 8.3 8.4 8.5 8.6; do
  cargo run -- plan php@$s | grep -A2 'dep:zlib'
done

# PHP 7.4 / 8.0 必须仍是 zlib 1.3.2
cargo run -- plan php@7.4 | grep -A2 'dep:zlib'
cargo run -- plan php@8.0 | grep -A2 'dep:zlib'

# nginx 三个系列
for s in 1.29 1.30 1.31; do
  cargo run -- plan nginx@$s | grep -A2 'dep:zlib'
done

# 显式退回和显式 provider
cargo run -- plan php@8.5 --dep zlib=1.3 | grep -A2 'dep:zlib'
cargo run -- plan php@8.5 --dep zlib=zlib-ng-compat@2.3 | grep -A2 'dep:zlib'
```

### 6.3 安装与运行时

至少完成：

```bash
cargo run -- install php@8.5
./myphp-8.5 -v
./myphp-8.5 -m | grep -E 'zlib|zip|phar|gd'
./myphp-8.5 -i | grep -i zlib
./myphp-8.5 -r 'var_dump(gzencode("x"), gzdecode(gzencode("x")));'
# zip / Phar / gd 按实际选中的扩展补测
```

判据：

- `php -i` 的 zlib 版本包含 `zlib-ng`（2.3.3 预计报告 `1.3.1.zlib-ng`）；
- `ldd` 的 `libz.so.1` 指向安装树的 `lib/phprt`，不是宿主 `/lib64`；
- `gzencode` / `gzdecode` 成功；
- `zip`、`Phar`、`gd`（如选中）能加载并完成一次压缩 / 解压 / PNG 读写。

nginx：

```bash
cargo run -- install nginx@1.29
./.phprt/nginx-1.29.8/sbin/nginx -V
curl --compressed -sS -D - -o /dev/null http://127.0.0.1:8080/
```

1.30 / 1.31 至少各跑一次 `plan`，并抽测一次安装和 `gzip` / `gzip_static`。

### 6.4 失败路径

```bash
cargo run -- plan php@8.5 --dep zlib-ng-compat=2.3     # 必须失败
cargo run -- plan php@8.5 --dep zlib=zlib-ng@2.3      # 必须失败
cargo run -- plan php@8.5 --dep zlib=openssl@3.5      # 必须失败
```

### 6.5 已有安装树

bundle 默认值只影响新的解析；已有 `.phprt` 的 state 里可能仍记录
`deps.zlib.line = "1.3"`。验收时用新的 `--root`，或显式
`--dep zlib=zlib-ng-compat@2.3`，不要假设旧树会自动切换。

## 7. 风险与未决

- **版本字符串**：zlib-ng 2.3.3 compat 头文件报告
  `ZLIB_VERSION "1.3.1.zlib-ng"`、`ZLIB_VERNUM 0x131f`，不是 zlib 1.3.2。
  PHP 的 `ZLIB_VERNUM >= 0x1240` 检查能过，但如果有依赖用
  `pkg-config --atleast-version=1.3.2`，可能失败。验收要覆盖 libzip / libpng /
  freetype / libtiff / libssh2 / librdkafka / imagemagick 中实际用到的项。
- **`COMPAT` 是人工声明**：构建后建议校验 `zlib.h` 的 `ZLIB_VERNUM` 与
  `COMPAT` 一致；不一致时不能静默通过。
- **native 没有消费者**：`zlib-ng.star` 本轮只做加载 / plan 级验证，不进入任何
  bundle，也不参与默认构建；等有组件需要 `zlib-ng.h` / `libz-ng.so.2` 时再补集成。
- **缓存共享**：native 和 compat 共用源码缓存；确认下载阶段按 archive 去重，
  解压阶段按 provider 各做一次。
- **路径**：`build` / `prefix` 必须使用 provider，不能使用逻辑名；否则真 zlib 和
  compat 会混目录。`sources::collect` 当前同时用 `target.name` 算缓存和解压，
  必须拆成 `cache_key` / `build_key`。
- **provider 粒度是产品级**：某个组件不兼容时，只能在该产品不使用 provider；
  本方案不提供 per-consumer 的 provider 开关。
- **`[zlib]` 1.3 线必须保留**：它是 ABI 锚点，7.4 / 8.0 和显式回退都依赖它。
- **已有 state**：bundle 改动不会自动迁移旧树；需要显式 `--dep` 或新 root。
- **`zlib-ng` 上游更新**：新线（如 2.4）加入 catalog 后，native 自动可用；
  compat 必须在 `COMPAT` 里补对应条目，否则该 provider 线不可选。

## 8. 实施顺序

1. 加 `[zlib-ng]` catalog、`recipes/upstream/zlib-ng.star`、native / compat 两个
   dep recipe；先不改 bundle，确认 `plan php@8.5 --dep zlib=zlib-ng-compat@2.3`
   能解析。
2. 加 `CATALOG` / `COMPAT` 元数据、provider 选择、`COMPAT` 求交和错误信息；
   确认 `zlib=1.3` 仍正常。
3. 改 `load_targets`、`Target` 内部 `provider` / `catalog`、`build_key` /
   `cache_key`，以及 `layout` / `sources` / `render` / `build` 的路径点；确认
   native / compat 的 build、prefix、缓存互不覆盖。
4. 改 state / lock / scheme / marker 的 line 编码；确认 `--lock` 能重放 provider。
5. 最后改 bundle 默认值：PHP 8.1–8.6、nginx 1.29–1.31；7.4 / 8.0 保持 `1.3`。
6. 跑第 6 节验收；把踩到的兼容性问题写回本文档，再同步现行文档。

## 9. 落地后同步的现行文档

- `docs/CONTRACT.md`：dep 的 `CATALOG` / `COMPAT` 字段、provider 语义、校验；
- `docs/SOLVER.md`：provider 选择、`COMPAT` 与 `allowed` 的求交、错误优先级；
- `docs/CLI.md`：`--dep NAME=PROVIDER@LINE`、bundle 写法、失败示例；
- `docs/STATE.md` / `docs/LOCK.md`：line 的 `provider@line` 编码、旧 state 兼容、
  `scheme --lock` / marker；
- `docs/OUTPUT.md`：`plan` / `graph` 显示 provider 和 source，构建路径；
- `docs/BUILD.md` / `docs/EXTRACT.md`：provider 级 build / unpack 目录；
- `docs/CATALOG-UPDATE.md`：source 与 provider 的关系、55 个 source、无 alias；
- `docs/ADD-RECIPE.md`：provider recipe 模板和 `CATALOG` / `COMPAT` 写法；
- `docs/GLOSSARY.md`：逻辑依赖 / provider / catalog source；
- `docs/DESIGN.md`：三种身份的模块职责和数据流；
- 本文落地后按 `docs/` 的规则移动/删除：实现完成后把有用内容并入现行文档，
  不保留“已实现”的方案副本。

## 10. 不在范围

- 不修改 PHP 7.4 / 8.0 的 zlib 线；
- 不新增 zlib-ng 2.4 或其他线；
- 不为 native `zlib-ng` 接入默认方案或消费者；
- 不修改 `gd` / `memcached` / nginx 的 zlib 允许线；
- 不新增 catalog `ref` / alias；
- 不提供 per-consumer 的 provider 开关；
- 不改 PHP / nginx 的 zlib configure 参数或扩展代码。
