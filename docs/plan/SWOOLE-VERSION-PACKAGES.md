# Swoole 按版本线拆包

状态：方案，未实现。现行做法仍是 `packages/components/php/swoole/` 一个包按 `line` 分支；
代码与本文冲突时以代码实际行为为准。

## 1. 目标

`swoole` 现在把 4.8 / 5.1 / 6.0 / 6.2 / 6.3 五条版本线放在同一个 Package 和同一个
Recipe 里，`configure`、`prepare`、`needs`、`ignored`、`runtime_ignore` 都要在
`target(ctx)` 里按 `self["line"]` 分支。拆成五个独立组件包，每个包只保留一条
`[compat]` 线和一条 `source.toml` 版本线，Recipe 不再按线分支：

| 包名 | 目录 | compat 线 | PHP 系列 | platform | openssl 依赖线 |
| --- | --- | --- | --- | --- | --- |
| `swoole-4.8` | `packages/components/php/swoole-4.8/` | `4.8` | 7.4、8.0、8.1、8.2 | `cfg(not(windows))` | 1.1.1 |
| `swoole-5.1` | `packages/components/php/swoole-5.1/` | `5.1` | 8.0、8.1、8.2、8.3 | `cfg(not(windows))` | 1.1.1、3.0、3.5 |
| `swoole-6.0` | `packages/components/php/swoole-6.0/` | `6.0` | 8.1、8.2、8.3、8.4 | `cfg(not(windows))` | 1.1.1、3.0、3.5 |
| `swoole-6.2` | `packages/components/php/swoole-6.2/` | `6.2` | 8.4、8.5 | `cfg(not(windows))` | 1.1.1、3.0、3.5、4.0 |
| `swoole-6.3` | `packages/components/php/swoole-6.3/` | `6.3` | 8.2、8.3、8.4、8.5 | 无（上游提供 Windows） | 1.1.1、3.0、3.5、4.0 |

- 每个包一个 `package.toml`、一个 `source.toml`（只保留对应版本线的补丁和同一个
  PECL `[upstream]` 规则）、一个 Recipe（不再读 `self["line"]`）。
- PHP 模块名仍是 `swoole`，`modules = ["swoole"]`、`ini = "27-swoole.ini"`。
- 旧 `packages/components/php/swoole/` 删除；旧 `--component swoole` 不再有效，不保留
  兼容别名；组件名和 state key 改为 `swoole-<线>`。

## 2. Recipe 拆分

各包保留自己那一线的 `needs`、`prepare`、`configure`、`runtime_ignore`、`ignored`：

- 4.8：`needs = ["libcurl", "openssl"]`；`configure = ["--enable-openssl"]`；
  `prepare` 保留把 bundled nghttp2 源码放进 `PHP_HTTP2=yes` 条件的补丁；
  `runtime_ignore` 保留 libbrotli 两项；`ignored` 含 4.8 线的选项。
- 5.1：`needs = ["libcurl", "openssl", "nghttp2"]`；
  `configure = ["--enable-openssl", "--with-nghttp2-dir={dep:nghttp2}"]`；无 prepare；
  `runtime_ignore` 保留 libbrotli 两项。
- 6.0 / 6.2 / 6.3：`needs = ["libcurl", "openssl", "nghttp2"]`；
  `configure = ["--enable-swoole", "--with-openssl-dir={dep:openssl}",
  "--with-nghttp2-dir={dep:nghttp2}"]`；`prepare` 保留关闭 brotli auto 分支的 sed；
  6.0 的 `ignored` 多一项 `--enable-openssl`，6.2 多一项 `--enable-swoole-stdext`，
  6.3 两者都没有。
- `features` 五条线当前都只有 `cares`（`needs = ["c-ares"]`，默认关）。
- 每个组件显式声明：
  - `modes = ["static", "shared"]`
  - `modules = ["swoole"]`
  - `ini = "27-swoole.ini"`
  - `ini_lines = ["extension=swoole.so"]`，避免默认写成 `extension=swoole-6.2.so`
  - `artifacts = ["lib/php/extensions/*/swoole.so"]`，避免 shared profile 的
    `{name}.so` 去招 `swoole-6.2.so`
  - `source_path = "ext/swoole"`，供 static fold 落到 PHP 源码树 `ext/swoole`

## 3. 框架适配

### 3.1 static fold 目标目录

PHP profile 的 `bundled_path = "ext/{name}"` 会用包名生成 `ext/swoole-6.2`。
外部 fold 组件允许用 `source_path` 覆盖复制目标：`folded_prepare_commands` 在
`component.source_path` 非空时用它，否则继续用产品 profile 的 `bundled_path`。
`source_path` 的字段文档从“bundled 组件源码路径”扩展为“fold 组件在产品源码树里的
相对路径覆盖”。`render::bundled_source_path` 已有同样的优先级。

### 3.2 同模块/同 ini 互斥

拆包后多个 `swoole-*` 包在部分 PHP 系列上兼容范围重叠（例如 8.2 同时兼容 4.8 /
5.1 / 6.0 / 6.3）。同时选择两个会争用同一个 `swoole.so`、`27-swoole.ini` 和
`ext/swoole`。在 `plan::resolve` 形成最终依赖图前检查选中组件：

- 两个选中组件声明了相同 `modules` 项时报错；
- 两个选中组件声明了相同 `ini` 文件名时报错。

错误信息指出冲突的两个组件和共同模块 / ini，不改写选择。

## 4. Bundle

各 `bundles/product/php/php@<系列>.toml` 顶层为所有兼容的拆分包写默认线（只写
版本线，不装默认组件；TOML key 含 `.` 需要加引号）：

- 7.4：`"swoole-4.8" = "4.8"`
- 8.0：`"swoole-4.8" = "4.8"`、`"swoole-5.1" = "5.1"`
- 8.1：4.8、5.1、6.0
- 8.2：4.8、5.1、6.0、6.3
- 8.3：5.1、6.0、6.3
- 8.4：6.0、6.2、6.3
- 8.5：6.2、6.3
- 8.6：不写任何 swoole（仍不支持 PHP 8.6）

`php-zts-embed@8.6.toml` 不写。G0 回归
`php_default_bundles_declare_every_external_compat_line` 继续按每个组件包的 compat
线检查对应 bundle 顶层，不需要放宽。

## 5. 测试、脚本与文档

- `tests/static_plan.rs`：G0 外部组件双模式遍历改为使用拆分包名；新增回归验证
  `swoole-6.2` / `swoole-6.3` 的 shared ini 行、shared 产物路径和 static fold 目标
  `ext/swoole`；新增互斥校验回归（8.2 同时选 6.0 与 6.3 失败）。
- `tests/php_74_package.rs`、`tests/php_81_package.rs`、`tests/php_84_package.rs`、
  `tests/php_85_package.rs`：按系列选默认线包（4.8 / 5.1 / 6.0 / 6.2），更新
  `show` 行、plan 节点和 `--component` 参数。
- `tests/bundle_pin.rs`：pin `swoole-6.2` 的 6.2 线；`set_pin` 支持带引号的 TOML key。
- `tests/plan_lock.rs`：`source_path` 映射到 `swoole-6.2/source.toml`；state / 导出
  命令使用 `swoole-6.2`。
- `tests/domain.rs`：`add php@8.5 swoole-6.2`。
- `tests/ci/php-ext-matrix.sh`：PHP 烟测把 `swoole-<线>` 组件名映射到模块名
  `swoole`；组件列表用拆分包名。
- `src/build.rs` / `src/plan.rs` 增加对应单测。
- 文档同步：`docs/manual/PHP.md`、`docs/design/CONTRACT.md`、
  `docs/design/PRODUCT.md`、`docs/design/ADD-RECIPE.md`、
  `docs/design/PHP-8.6-EXTENSIONS.md`、`docs/design/FEATURES.md`、
  `docs/design/SOLVER.md`、`docs/design/SOLVER-SCOPE.md`、`docs/design/DESIGN.md`、
  `docs/design/CATALOG-MODEL.md`、`docs/agents/EXAMPLES.md`、
  `docs/agents/PITFALLS.md`、`docs/agents/VALIDATION.md`、`docs/plan/SWOOLE.md`
  中对旧 `--component swoole` 的示例。

## 6. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
python3 scripts/check-bundles.py
python3 scripts/check-docs.py check

# plan：每个兼容系列选一条默认拆包线，并覆盖全部 5 个包
tests/ci/php-ext-matrix.sh --plan-only \
  --matrix '7.4:swoole-4.8;8.0:swoole-5.1;8.1:swoole-6.0;8.2:swoole-6.3;8.3:swoole-6.0;8.4:swoole-6.2;8.5:swoole-6.3'

# shared / static：同样的系列映射，覆盖 static fold 与 shared ini/.so
# 单版本集成：php@8.5 分别编译 swoole-6.2 与 swoole-6.3，确认 swoole.so、
# 27-swoole.ini、php -m 与 Swoole\Server 可用。
```

验证记录与脚本放在 `tests/ci/history/<时间>-swoole-split/`。
