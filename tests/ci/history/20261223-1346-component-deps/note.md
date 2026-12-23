2026-12-23 组件间依赖与 feature 转发（P0-1）验证记录

执行命令（见 test.sh）：
- `cargo test --bin phprt`：完整 bin 单测 499 个通过；本轮同时用 `cargo test --bin phprt component_`
  跑了 36 个组件相关用例，覆盖
  组件目标解析、`component("名字")` 命名空间、feature 门控、缺组件 / 跨产品 / 成环、
  `component_configure` / `component:NAME[...]` / `component_deps` 转发、状态持久化、
  构建签名与 Markdown/graph 输出。
- `cargo test --test static_plan component_dependencies`：新增 5 个多系列 plan 用例通过；另跑
  `cargo test --test static_plan component_dependency_forwarding` 的临时 recipe 转发用例通过：
  - XML 栈（7.4～8.6）：关闭默认 `libxml` 后 `xml` / `dom` / `simplexml` /
    `xmlreader` / `xmlwriter` / `soap` / `xsl` 自动带入 `libxml`，`xsl` 带入 `dom`，
    `xmlreader` 不强制带入 `dom`，并且 `needs` 显示 `component:*` 边；
  - PDO 驱动（7.4～8.6）：`pdo_mysql` / `pdo_pgsql` / `pdo_sqlite` 自动带入 `pdo`，
    不误加 `component:pgsql` / `component:mysqlnd` / `component:sqlite3`；
  - `redis` / `memcached`（7.4～8.5）：bundle 默认 session 可带出 session，显式
    `feature:[-session]` 去掉组件和 configure 参数；`igbinary` / `msgpack` 仅在选中时带入；
  - Swoole 5 条版本线（4.8 / 5.1 / 6.0 / 6.2 / 6.3）：关闭默认 `curl` 后自动带入
    `component:curl`；6.3 的 `sockets` / `sqlite` / `pgsql` 分别带入 `sockets` / `pdo`，
    `mysqlnd` 不写组件目标；
  - 反向核对：`ssh2` / `spx` / `xhprof` / `redis` 不产生多余的 PHP 组件依赖；
  - 临时 recipe fixture：bundle `component_deps`、CLI `component:pdo[other]` 覆盖、
    目标 feature 和 `component_configure` 固定参数、缺失转发目标报错。
- `python3 scripts/check-docs.py check` 与 `python3 scripts/check-bundles.py` 通过。

结果：以上 plan / 单测 / 文档检查全部通过。

未测 / 可能问题：
- 没有执行完整实机构建矩阵（shared / static fold 实际编译、`php -m`、`php -n -m`、
  `ldd`、ini 加载顺序、默认产品 `tests/ci/php-reset-install.sh` 回归）；仅通过
  `plan` 与单元测试验证求解、顺序、参数和签名。
- 当前仓库没有 C2 的 `http` / `raphf` 组件包，`http → raphf` 实际 recipe 未接入；
  组件转发机制已用临时 fixture 覆盖，待 C2 接入时按同一写法补 recipe 和实机验证。
- 没有真实 Redis / Memcached 服务烟测；未覆盖 `php-full-ext@8.6`（其不支持 redis / memcached）。
