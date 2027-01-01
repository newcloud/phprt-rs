# RabbitMQ 产品（rabbitmq）接入方案

状态：已完成（2027-01-01）。现行行为见 [manual/RABBITMQ.md](../../manual/RABBITMQ.md) 与
[`packages/product/rabbitmq/share/NOTES.md`](../../../packages/product/rabbitmq/share/NOTES.md)；
实测记录见 `tests/ci/history/20270101-2200-rabbitmq-product/`。采用 **A 方式（Erlang 由宿主提供）+ C 方式（文档给出 Erlang 安装指引）**。

本文记录给 phprtv3 增加 RabbitMQ 服务端产品 `rabbitmq` 的方案和落地结果，只支持
`4.4` 版本线（当前补丁 4.4.2）。落地文件：`docs/manual/RABBITMQ.md`、
`docs/manual/README.md`、`docs/README.md`、`packages/product/rabbitmq/`、
`bundles/product/rabbitmq/` 和 `packages/product/rabbitmq/share/`。

## 1. 决策与目标

### 已确认的决策

- **A 方式：Erlang 由宿主提供。** phprt 不下载、不构建、不安装、不托管 Erlang/OTP。
  安装、`plan` 和安装后 `verify` 都不调用 `erl`；运行 RabbitMQ 时由使用者或运行环境
  提供 Erlang/OTP。与 `kafka` 产品把 Java 留给宿主的前提一致。
- **C 方式：文档给出 Erlang 安装指引。** 在 `docs/manual/RABBITMQ.md` 里写清版本要求、
  版本检查命令和可选安装来源；不执行需要 root 的安装命令，不修改宿主包管理器配置和
  用户环境，也不把 Erlang 写进自动化脚本。
- **只做 `4.4` 版本线。** 当前使用官方通用 Unix 二进制包
  `rabbitmq-server-generic-unix-4.4.2.tar.xz`，不在本阶段同时引入 4.3 / 4.2 线。
- **不编译 RabbitMQ 本体。** 参考 `packages/product/kafka/`：recipe 只解压官方发行包并
  复制到安装树，不引入 Erlang 构建依赖。
- **不改动 PHP `amqp` 扩展。** 仓库已有 `packages/components/php/amqp/`（2.3，依赖
  `rabbitmq-c` 0.18），本次只补服务端产品，不改 PHP 默认组件集合，也不新增 PHP 组件 share。

### 目标

- 新增 `rabbitmq@4.4` 产品，能通过 phprt 完成 `plan`、`install`、`show`、`update`、
  `--lock`、离线安装等已有流程。
- 安装树保留官方发行包的 `sbin/`、`plugins/` 等目录，运行期所有可变文件放在安装树外。
- 提供本机启动与队列读写测试脚本，验证启动、管理 API/消息入队出队、退出清理和安装树
  不被写入。
- 文档说明 Erlang 27.0～29.x 的要求、安装来源、版本检查、启动、停止和生产注意事项。

### 非目标

- 不在本次打包 Erlang/OTP，不新增 `erlang` 产品或依赖。
- 不构建 RabbitMQ 源码，不构建 Erlang 插件，不裁剪官方发行包内容。
- 不生成 systemd unit（与 Kafka share 一致）；不管理用户数据目录、cookie、账号和集群配置。
- 不覆盖 Erlang 集群、TLS、SASL、联邦、Shovel、MQTT/STOMP、管理界面和性能调优。
- 不把 Erlang 安装命令写进自动化流程，不自动执行 `sudo` 或发行版包管理器命令。

## 2. 现状与已确认事实

### 仓库现状

- 已有队列/消息产品：`redis@7.4` / `redis@8.12`、`beanstalkd@1.13`、`kafka@4.4`。
- 已有数据产品：`greatsql@8.4`；`pgsql@18` / `pgsql@19` 在工作区修改中，尚未提交。
- 已有 PHP AMQP 客户端组件：`packages/components/php/amqp/`，2.3 线，依赖
  `packages/dep/rabbitmq-c/`；但服务端产品尚不存在。
- Kafka 是官方二进制包产品的参考：不编译、不把 Java 声明为构建工具、不生成 systemd
  unit、运行期服务由宿主提供。

### 上游事实（2027-01-01 查官方文档）

- RabbitMQ 最新稳定版是 **4.4.2**（2026-12-07）。
- 官方通用 Unix 二进制包：`rabbitmq-server-generic-unix-4.4.2.tar.xz`，位于 GitHub
  Release：
  `https://github.com/rabbitmq/rabbitmq-server/releases/download/v4.4.2/rabbitmq-server-generic-unix-4.4.2.tar.xz`。
- 发行包**不包含 Erlang/OTP**；官方文档要求先安装受支持的 Erlang。
- 4.4 线 Erlang 兼容范围：**最低 27.0，最高 29.x**；Erlang 26 已 EOL，不再支持。
  集群内建议所有节点使用同一 Erlang 大版本。
- 通用 Unix 包解压后顶层目录为 `rabbitmq_server-4.4.2/`，包含 `sbin/rabbitmq-server`、
  `rabbitmqctl`、`rabbitmq-plugins` 等脚本。
- 通用 Unix 包默认数据目录在安装目录内（`$RABBITMQ_HOME/var`），默认配置目录为
  `$RABBITMQ_HOME/etc/rabbitmq`；因此必须用环境变量把运行期路径重定位到树外，
  不能直接按默认值启动。
- 测试宿主没有 `erl`；在 podman Fedora 43 容器中从
  `https://yum1.rabbitmq.com/erlang/el/9/x86_64/` 安装 Erlang/OTP 29.2.1（并安装
  `libomp`）完成运行验证，测试后清理容器，Erlang 不作为产品交付物。
- 官方包已通过 `https://gh-proxy.com/https://github.com/rabbitmq/rabbitmq-server/releases/download/v4.4.2/rabbitmq-server-generic-unix-4.4.2.tar.xz`
  下载并计算 sha256：`0760d7f6e6701efce0cd2dd54a74eb17676b82934247b46cf674137c98d99280`，
  已写入 `source.toml`。

### 通用 Unix 包的可重定位变量（已对照脚本并实测确认）

默认路径（generic-unix）：

| 变量 | 默认值 | 是否写入安装树 |
| --- | --- | --- |
| `RABBITMQ_CONFIG_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/rabbitmq.conf` | 是 |
| `RABBITMQ_CONFIG_FILES` | `$RABBITMQ_HOME/etc/rabbitmq/conf.d` | 是 |
| `RABBITMQ_ADVANCED_CONFIG_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/advanced.config` | 是 |
| `RABBITMQ_CONF_ENV_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/rabbitmq-env.conf` | 是 |
| `RABBITMQ_ENABLED_PLUGINS_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/enabled_plugins` | 是 |
| `RABBITMQ_LOG_BASE` | `$RABBITMQ_HOME/var/log/rabbitmq` | 是 |
| `RABBITMQ_MNESIA_BASE` | `$RABBITMQ_HOME/var/lib/rabbitmq/mnesia` | 是 |
| `RABBITMQ_MNESIA_DIR` | `$RABBITMQ_MNESIA_BASE/$RABBITMQ_NODENAME` | 是 |
| `RABBITMQ_FEATURE_FLAGS_FILE` | `$RABBITMQ_MNESIA_BASE/$RABBITMQ_NODENAME-feature_flags` | 是（随 `MNESIA_BASE` 移出） |
| `RABBITMQ_PLUGINS_DIR` | `$RABBITMQ_HOME/plugins` | 只读，可保留在树内 |
| `RABBITMQ_PLUGINS_EXPAND_DIR` | `$RABBITMQ_MNESIA_BASE/$RABBITMQ_NODENAME-plugins-expand` | 是 |
| `RABBITMQ_PID_FILE` | `$RABBITMQ_MNESIA_DIR.pid` | 是 |
| `HOME` | 真实用户 home（cookie 在 `~/.erlang.cookie`） | 隔离 cookie 需要重定位 |

`RABBITMQ_BASE` 在 Linux 上是 Windows 专用变量，不使用。实测把所有上述路径和 cookie 重定位
到安装树外后，节点、`rabbitmqctl`、management 插件和 PHP AMQP 收发正常；启动前后安装树清单
一致，只读挂载的安装树没有产生任何写入文件。

### Spack 参考（2027-01-01 调研）

调研对象是 Spack 的 `spack/spack-packages` 仓库：

| 包 | 版本与构建方式 | 关键做法 | 对 phprt 的参考价值 |
| --- | --- | --- | --- |
| `rabbitmq`（`builtin/packages/rabbitmq/package.py`） | 只有 `3.6.15`；`Generic` 包，直接安装官方 generic-unix 包 | `install_tree(".", prefix)` 整体复制解压结果；没有声明 Erlang 依赖，也没有配置、启动脚本、运行期目录隔离或验证 | 证明“官方二进制包 + 整体复制”可作为配方；但版本太旧，不能照搬其 URL/版本，也不提供 4.4 需要的 Erlang 版本约束和运行期隔离方案 |
| `erlang`（`builtin/packages/erlang/package.py`） | 源码 `AutotoolsPackage`；包含 `29.2.1`、`27.3` 等版本 | 构建依赖 `autoconf`、`automake`、`m4`、`perl`、`libtool`（`c`，24+ 还要 `cxx`）；链接依赖 `ncurses`；27.3.4.20+ 依赖 `openssl` 并用 `--with-ssl=...`；始终 `--enable-builtin-zlib`，29 起 `--enable-builtin-zstd` | 如果以后改走 B 方案（由 phprt 打包 Erlang），可作为 Erlang 依赖和 configure 选项的起点；说明 Erlang 的接入成本明显高于 RabbitMQ 本体 |

对当前方案的结论：

- **维持 A + C 方案**：Spack 的 `rabbitmq` 包本身不负责 Erlang 运行时，与“Erlang 由宿主
  提供”的方向一致；同时它的版本滞后，说明只抄一个旧配方不够，需要按 4.4 文档重新确认
  版本和 Erlang 兼容范围。
- **不照搬 Spack 的 `install_tree` 运行方式**：Spack 安装后运行期路径默认落在 prefix 或
  用户环境；phprt 要求运行期不写安装树，因此仍要按第 4 节做环境变量重定位和安装树
  前后一致性校验，这部分不能从 Spack 配方直接获得。
- **B 方案暂不启动**：Spack 的 `erlang` 包表明源码构建 OTP 需要 autoconf/automake/libtool/
  ncurses/openssl 等一批依赖，并引入 Erlang 版本树维护；除非后续明确要求“一键自包含
  Erlang”，否则不把它纳入本次范围。

## 3. 产品形态

### 新增文件（已落地）

```text
packages/product/rabbitmq/
├── package.toml         # kind = "product"，name = "rabbitmq"，series = "4.4"
├── source.toml          # 4.4.2 官方二进制包地址、sha256、GitHub Releases 更新规则
├── rabbitmq.star        # 官方包解压后整体复制到安装树，不编译
├── _profile.star        # tools = ["sh"]、verify、entry = ""、无 Erlang 检查
└── share/
    ├── NOTES.md
    ├── rabbitmq.conf.example
    ├── amqp-smoke.php
    └── start-test.sh

bundles/product/rabbitmq/
└── rabbitmq@4.4.toml    # product_build.lto.enabled = false，无 deps

docs/manual/RABBITMQ.md  # 安装、Erlang 前提、目录重定位、启动验证
```

### package / recipe / profile

- `package.toml`：`schema = 1`、`kind = "product"`、`name = "rabbitmq"`、
  `series = "4.4"`、`recipe = "rabbitmq.star"`。
- `rabbitmq.star`：把解压后的发行包顶层内容整体 `cp -a` 到安装树（phprt 会去掉顶层
  `rabbitmq_server-4.4.2/` 目录）；参考 Kafka 的 recipe 写法。
- `artifacts` 声明：
  `sbin/rabbitmq-server`、`sbin/rabbitmqctl`、`sbin/rabbitmq-plugins`、
  `plugins/rabbit_common-*/ebin/rabbit_common.app`。官方包里的其余目录原样保留，不裁剪。
- `_profile.star`：
  - `tools = ["sh"]`；
  - `verify` 只检查可执行文件和目录存在（不调用 `erl`、不启动 RabbitMQ）；
  - `entry = ""`，不生成项目入口脚本，直接用 `sbin/` 下的命令；
  - `audit = "none"`（与 Kafka 一致，以实际 profile 约定为准）。
- `bundles/product/rabbitmq/rabbitmq@4.4.toml`：产品为 `rabbitmq`、版本线 `4.4`、
  `package_name = "rabbitmq"`、`tag = "default"`；关闭 LTO；无产品依赖槽。

### source.toml 与更新规则

- 版本线 `4.4`，初始补丁 `4.4.2`：
  `url = "https://github.com/rabbitmq/rabbitmq-server/releases/download/v4.4.2/rabbitmq-server-generic-unix-4.4.2.tar.xz"`。
- `sha256` 已按实际下载的官方包填入：
  `0760d7f6e6701efce0cd2dd54a74eb17676b82934247b46cf674137c98d99280`。
- `upstream` 参考现有 GitHub Releases API 源（如 `packages/dep/openssl/source.toml`）：
  请求 `https://api.github.com/repos/rabbitmq/rabbitmq-server/releases?per_page=100`，
  只匹配 stable release 的 `rabbitmq-server-generic-unix-<版本>.tar.xz` 资产；注意
  release tag 带 `v`（`v4.4.2`），资产文件名不带 `v`。预发布/rc 资产不进入补丁列表。
- 验证 `phprt catalog update rabbitmq` 能识别 4.4.x 新补丁且生成地址正确；实际网络
  受限时按已有 catalog 更新的测试方式验证解析规则，不把未验证的规则写进文档承诺。

## 4. 运行模型与隔离设计

### Erlang 运行前提

- 宿主的 Erlang/OTP 必须满足 4.4 的兼容范围：**27.0～29.x**。
- 文档给出检查命令：

  ```bash
  erl -noshell -eval 'io:format("~s~n", [erlang:system_info(otp_release)]), halt().'
  ```

  以及 `rabbitmq` 测试脚本启动前的版本检查：缺失 `erl` 或主版本不在 27～29 时直接
  报错退出，不尝试安装。
- `erl` 通过 `PATH` 提供；`erl`、`escript`、`epmd` 都由 `PATH` 找到，启动脚本不需要
  `ERLANG_HOME` / `ERL_DIR`。

### C 方式：文档里的 Erlang 安装指引

`docs/manual/RABBITMQ.md` 需要写以下内容，但不自动执行：

1. 说明版本范围（27.0～29.x）和 Erlang 26 已 EOL，给出上面的版本检查命令。
2. 给出官方文档列出的可选来源：
   - Fedora / RHEL / CentOS：Team RabbitMQ 的 zero-dependency Erlang RPM
     （`https://github.com/rabbitmq/erlang-rpm` 及其 dnf/yum 仓库）；
   - Debian / Ubuntu：Team RabbitMQ 的 Debian/Ubuntu 仓库（官方文档的安装指引）；
   - 其他环境：从源码或使用 `kerl` 构建 Erlang/OTP。
3. 提醒：这些安装步骤可能需要 root 权限，且发行版自带仓库的 Erlang 版本可能过旧或
   不在支持范围内，安装前先检查版本；phprt 不执行这些命令，也不修改宿主配置。
4. 集群部署时所有节点使用同一 Erlang 大版本的注意事项。

### 运行期文件隔离

启动脚本和文档模板使用以下方式把运行状态放临时目录/用户配置目录，不写安装树：

- 设置 `RABBITMQ_CONFIG_FILE` 指向树外渲染后的 `rabbitmq.conf`；
- 设置 `RABBITMQ_LOG_BASE`、`RABBITMQ_MNESIA_BASE`、`RABBITMQ_MNESIA_DIR`、
  `RABBITMQ_PLUGINS_EXPAND_DIR`、`RABBITMQ_PID_FILE`、`RABBITMQ_ENABLED_PLUGINS_FILE`
  等指向临时目录（完整变量集合阶段 1 确认）；
- 测试时设置临时 `HOME`（或等价的 cookie 路径隔离方式），避免读写真实的
  `$HOME/.erlang.cookie` 和用户目录下 RabbitMQ 状态；
- 插件源目录 `RABBITMQ_PLUGINS_DIR` 保持指向安装树内的只读 `plugins/`，插件展开目录
  放临时目录；
- 节点的 `RABBITMQ_NODENAME` 使用测试专用名字（含随机/pid 后缀 + `@localhost` 或
  经实测可解析的主机部分），避免与宿主已有节点冲突；
- AMQP 监听端口、管理 HTTP 端口和 Erlang 分布监听端口全部改用非默认临时端口，并在
  临时配置/环境变量中显式指定。

### 进程与清理

- 安装树校验：测试启动前记录安装树文件清单/校验信息，停止后比对，确认安装树没有
  新增或改写的文件。
- 启动：用 `sbin/rabbitmq-server` 前台方式启动（后台运行并收集日志），不用脚本默认
  写入安装树的方式；等待 `rabbitmqctl await_startup` / `rabbitmq-diagnostics status`
  就绪。
- 停止：优先 `rabbitmqctl shutdown`，等待进程退出；超时才终止测试启动的进程。
- **epmd**：Erlang 分布会启动/使用 `epmd`（默认 TCP 4369）。测试脚本必须先检查宿主
  是否已有 `epmd`，不得直接 `pkill epmd` 影响其他 Erlang 服务；优先使用独立 `epmd`
  端口（如 `ERL_EPMD_PORT`，具体变量和可行性阶段 1 实测）或只清理本次测试启动的
  `epmd`。清理后确认没有残留 `beam.smp`/`erl_child_setup` 进程、监听端口和临时目录。
- 不写 `~/.config/systemd/user`，不修改任何用户已有服务的配置。

### share 测试的收发验证

`packages/product/rabbitmq/share/start-test.sh` 默认流程候选：

1. 检查 `RABBITMQ_TREE` 下必要的 `sbin/` 工具和宿主 `erl` 版本；
2. 在临时目录渲染 `rabbitmq.conf.example`，设置所有重定位环境变量和临时 `HOME`；
3. 启动单个节点并等待就绪，`rabbitmqctl status` 断言节点运行；
4. 用临时配置启用管理插件（启用文件、插件展开目录都指向临时目录），通过管理 HTTP
   API 声明队列、向默认交换机发布一条消息、从队列取出并断言消息体一致；
5. 退出时停止节点、只清理本次启动的 epmd 和临时目录；
6. 比对安装树在启动前后的清单，确认没有被写入。

管理插件的 HTTP 端口配置键、启用插件时是否需要重启节点、管理 API 的认证（默认
`guest` 仅允许本机连接）都已实测确认并固化到模板和脚本。按用户要求，实际落地的
`start-test.sh` 直接要求 `PHP_BIN` 带 `amqp` 扩展，并运行 `amqp-smoke.php` 做真实
AMQP 协议收发（声明 durable 队列、经默认交换机发布、取回校验和删除）。

## 5. 分阶段实施

### 阶段 1：手工可行性验证（已完成；podman 中验证并清理临时容器）

1. 准备临时 Erlang/OTP 27～29（放临时目录，不写宿主包管理和用户环境），记录来源和
   版本检查结果；测试完成后清理。
2. 下载官方 `rabbitmq-server-generic-unix-4.4.2.tar.xz`，记录 sha256，解压查看顶层
   目录、`sbin/rabbitmq-server`、`rabbitmq-defaults`、`rabbitmq-env`、插件目录结构。
3. 用临时目录和临时 `HOME` 启动一个隔离节点，验证：
   - 所有变量能覆盖默认写入路径，安装树无变化；
   - 节点名、主机名解析、AMQP 端口和分布端口可用；
   - `rabbitmqctl status` 就绪，管理插件可启用；
   - 管理 HTTP API 能声明队列、发布和取出消息；
   - 停止后无残留 `beam.smp` / `epmd` 等进程和端口。
4. 把命令、环境变量、启动日志片段和清理验证记录到
   `tests/ci/history/<时间戳>-rabbitmq-feasibility/`。

**阶段 1 是继续实施的门槛**：如果发现无法只靠环境变量把可变文件完全移出安装树，
或 epmd/节点名/端口无法可靠隔离，先停下来重新评估方案，不带着污染安装树的风险写产品。

### 阶段 2：产品接入

1. 新增 `packages/product/rabbitmq/` 的 `package.toml`、`source.toml`、
   `rabbitmq.star`、`_profile.star`。
2. 新增 `bundles/product/rabbitmq/rabbitmq@4.4.toml`。
3. 生成/更新 `docs/manual/RABBITMQ.md` 与文档索引。
4. 验证：
   - `phprt plan rabbitmq@4.4`；
   - `phprt install rabbitmq@4.4`（或 `--downloads` + 离线按现有流程验证）；
   - `phprt show rabbitmq@4.4`；
   - 安装树 `sbin/rabbitmq-server --version`（或发行包等价版本命令）和 `verify` 通过；
   - `phprt catalog update rabbitmq` 的解析规则检查；
   - 安装阶段不要求、不调用 `erl`；在无 `erl` 环境也能完成安装。

### 阶段 3：文档与 share 材料

1. 新增 `docs/manual/RABBITMQ.md`：
   - 安装、安装树布局；
   - A/C 方式的 Erlang 前提和安装来源、版本检查；
   - 通用 Unix 包的目录重定位环境变量；
   - 手工启动、停止、配置示例、管理 API 验证；
   - 数据目录、cookie、节点名、端口、`ulimit -n` 等生产注意事项；
   - 版本更新和 `source.toml` 规则说明。
2. 新增 `packages/product/rabbitmq/share/`：
   - `NOTES.md`：按本仓库 share 风格自包含说明安装、Erlang 前提、启动、测试结果和未覆盖项；
   - `rabbitmq.conf.example`：使用占位符渲染，至少包含 AMQP 监听端口、管理端口（如使用）、
     `loopback_users` 默认行为说明；不写死用户路径；
   - `start-test.sh`：临时配置、重定位、启动、就绪检查、管理 API 收发、清理、安装树
     未变更校验；成功后输出 `RABBITMQ_SHARE_TEST_OK`。
3. 同步 `docs/manual/README.md`（新增 RabbitMQ 专用条目）和 `docs/README.md` 中相关产品
   清单（按现有登记方式）。
4. 按仓库已有检查跑文档/头文件相关校验，包含
   `python3 scripts/check-bundles.py`、`python3 scripts/check-docs.py check`。

### 阶段 4：验收与提交

- 实测记录写入 `tests/ci/history/<时间戳>-rabbitmq-product/` 和 share 的
  `NOTES.md`。
- 提交范围只包含本产品相关文件（`packages/product/rabbitmq/`、
  `bundles/product/rabbitmq/`、`docs/manual/RABBITMQ.md`、文档索引的必要改动），
  不混入工作区已有的 pgsql / STACK / dep 等其他未提交改动。
- 完成后确认临时 Erlang、临时 RabbitMQ、epmd、临时目录都已清理。

## 6. 文档与测试要回答的问题

- 安装后有哪些文件、入口命令在哪里；
- 运行 RabbitMQ 需要什么 Erlang 版本，从哪里装，怎么检查；
- 如何把配置、数据、日志、插件展开目录和 cookie 放到安装树外；
- 如何在临时端口/节点名下启动、验证就绪、停止；
- 怎样用管理 HTTP API（或已有 `amqp` 扩展的 PHP）做一次真实消息入队和取出；
- 怎样确认安装树没有被运行期写入；
- 哪些内容本次没覆盖：多节点、集群、TLS/SASL、持久化恢复、跨版本升级、
  systemd 集成、性能调优。

## 7. 风险与待确认

1. **宿主 Erlang 缺失（已解决）**：测试宿主没有 `erl`，已在 podman Fedora 43 容器中
   安装 Erlang/OTP 29.2.1 完成验证；测试后清理临时容器。产品本身仍不打包 Erlang。
2. **路径重定位完整性（已验证）**：实测确认配置、插件启用文件、cookie、日志、Mnesia/
   Khepri 数据、feature flags、pid 和插件展开目录全部可在安装树外；启动前后清单一致。
3. **epmd 共享（已验证）**：使用 `ERL_EPMD_PORT=14369` 启动独立 epmd，停止节点后用
   `ERL_EPMD_PORT=14369 epmd -kill` 清理，未触碰宿主默认端口 epmd。
4. **节点名与主机名解析（已验证）**：测试节点名 `rabbit_share_<pid>@localhost` 可正常
   启动并供 `rabbitmqctl` 连接。
5. **RabbitMQ 4.4 配置键与默认行为（已验证）**：`listeners.tcp.default`、
   `management.tcp.ip` / `management.tcp.port`、`distribution.listener.*` 等配置键和
   management 插件启用文件行为均以 4.4.2 实测为准。
6. **官方包校验和下载（已解决）**：已实际下载官方包并填入真实 sha256。
7. **生产限制**：通用 Unix 包不包含系统限制调优、systemd 服务守护和持久化配置；
   文档提醒 `ulimit -n`、guest 用户仅本机可用、数据目录权限和 cookie 权限等，但不替
   用户改系统。
8. **版本更新匹配规则（已验证）**：`phprt catalog update --dry-run rabbitmq` 能识别
   GitHub Release 的 4.4.x 通用 Unix 资产并报告 4.4 线无更新 4.4.2。

## 8. 完成判据

- `rabbitmq@4.4` 能通过 phprt `plan`、安装、`show` 和更新流程；安装不依赖也不调用 Erlang。
- 官方包 sha256 与 `source.toml` 一致，`catalog update rabbitmq` 解析规则验证通过。
- 在宿主提供 Erlang 27～29 时，share 测试脚本能在临时目录启动节点，完成
  `rabbitmqctl status`、管理 API/队列收发和退出清理；不在宿主留下残留进程、端口或临时目录。
- 启动和停止前后安装树文件清单一致，真实用户 home 和已有 systemd 配置未被修改。
- `docs/manual/RABBITMQ.md`、`docs/manual/README.md` 和 share 文档与实测一致，包含 A/C
  方式的 Erlang 前提和未覆盖项。
- `python3 scripts/check-bundles.py` 通过；`python3 scripts/check-docs.py check` 在本文件
  链接上是通的（仓库中另有与本次无关的 `history/completed/PARENT-CONSTRAINTS.md` 旧链接
  问题）。相关测试记录已落盘。
