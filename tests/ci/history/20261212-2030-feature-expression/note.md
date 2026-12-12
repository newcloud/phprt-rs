2026-12-12 20:30 M2.5 三层 feature 集合表达式（`...` / `-名字` / `[]`）

测试 M2.5 的产品、组件、依赖三层表达式语义和 state v9。

脚本：
- `test.sh` 只跑 `plan`：nginx 的默认 / `...,-xcrypt` / `[]` / `xcrypt` / `--feature=`，
  以及 php libcurl 的组件 delta、`--dep` 精确替换、`--dep '...,brotli'`、`--dep
  'feature:[]'`。
- 单元 / 集成测试覆盖 v8→v9 迁移、`...` 冲突、compose / merge 组合表、
  `tests/feature_expression.rs` 的 scheme 往返。

完整构建（临时根 `/tmp/opencode/nginx-close-root`，`--parallel 4`）：

1. `install nginx@1.31 --feature '...,-xcrypt' --reinstall`
   - state：`version=9`，`features=["...","-xcrypt"]`；
   - plan：没有 `dep:libxcrypt`，`--with-ld-opt` 不含 libxcrypt 的 `-L`；
   - `sbin/nginx -V` 正常；`readelf -d` 有系统 `libcrypt.so.2`（与 M1 关闭 xcrypt
     时的动态链接一致）。
2. `install nginx@1.31 --feature '...,xcrypt' --reinstall`
   - state：`features=["...","xcrypt"]`；
   - `readelf -d` 没有 `libcrypt`（libcrypt.a 静态链入，与 M1 默认一致）；
   - `scheme` 输出 `--feature '...,xcrypt'`。

结果：
- 产品 `--feature` 四种写法（精确 / `...` 加减 / `[]` / 清空）一致；
- 组件 `dep:libcurl[brotli]` 保留 bundle 默认；`--dep 'libcurl=feature:[brotli]'`
  精确替换；`--dep '...,brotli'` 追加；`--dep 'feature:[]'` 清空；
- state v8 迁移和 scheme 往返由测试覆盖。

没测：
- nginx `--feature '[]'` 的完整构建（plan 已验证，和关闭 xcrypt 的 configure 相同）；
- GreatSQL 的 M2.5 重编（rocksdb 的 M2 构建已记录，表达式只改选择层）；
- router / ndb（M3 / 后续）。

可能问题：
- 组件 `dep:` 列表按 delta 处理，`--dep` 才是替换；两者语义不同，文档已分开写。
- 旧组件 state 的 `deps` 会规范成 `[...,名字]`，首次安装后会改变 state 文本，
  但构建结果不变。
