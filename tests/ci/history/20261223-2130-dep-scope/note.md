2026-12-23 组件与依赖命名作用域修正：恢复四个依赖逻辑名并移除 Package 手写 id。

阶段 1 身份与作用域：
- 依赖包恢复为 `lz4`、`zstd`、`brotli`、`protobuf`，目录、`package.toml`、recipe、
  bundle、消费方、craft 参数 / `{dep:...}` 引用和测试同步；库产物仍为
  `liblz4.so`、`libzstd.so`、`libbrotli*.so`、`libprotobuf*.so`。
- Bundle `[components]` 与 `[deps]` 允许同名；Resolver 组件候选与依赖候选分开；
  `Bindings`、`state` v14、lock 精确版本表、CLI pins、`scheme` 均分开保存组件线
  与依赖线；`state` v13 迁移把组件 binding 移到 `component_bindings`。

阶段 2 取消手写 Package id（按用户讨论调整）：
- 删除全部 `package.toml` 的 `id = ...`；解析器拒绝未知 `id` 字段。
- 内部键由作用域生成：Product `product:{name}:{series}`、Component
  `component:{product}:{name}`、Dep `dep:{name}`、Tool `tool:{name}`。
- Product Package 的 `name` 是自然定义名，唯一性按 `(name, series)`；可选
  `product` 表示逻辑产品（默认等于 `name`），所以 `php` 8.6 与
  `php-small`（`product = "php"`）8.6 可共存，同名同系列重复报错。
- Component 默认源码段改为 `{product}-{name}`（如 `php-lz4`），Product 默认源码段
  为逻辑产品名；`package.toml` 的 `catalog` 只用于共享源码段，四个组件包不再手写
  `id` / `catalog`。
- Product Bundle 的 `package_name` 改为 Product Package 自然名，`product` 为逻辑
  产品；按 `(package_name, series)` 查找并校验逻辑产品。旧 state / marker 的
  `php-8.x` package_name 按兼容读取归一为 `php`。
- `scripts/check-bundles.py` 同步自然名和逻辑产品校验。

已验证（最终身份调整前）：
- `php@8.5` 与完整 lz4 矩阵（7.4～8.6，shared / `--static`）构建、安装、烟测；
- PHP 8.5 同时安装 `zstd + brotli + protobuf + lz4`；
- GreatSQL managed plan、`php-full-ext@8.5` plan、同名 `lz4` add + scheme + state
  往返；结果见 `test.sh` 与 `/tmp/opencode/scope-test-matrix.log`（`ALL PASS`）。

最终身份调整后按用户要求停止测试进程，仅做 `cargo check --bin phprt` 静态编译
检查；完整回归待恢复测试后补跑。
