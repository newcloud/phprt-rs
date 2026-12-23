# 对照 static-php-cli 的构建体系改进

状态：方案，未实现。实施后按第 6 节同步现行文档；文档与代码冲突时以代码实际
行为为准。原 P0-1 已拆为独立方案
[组件间依赖与 feature 转发](../history/completed/组件间依赖与feature转发.md)，本页只保留其余改进项。

## 1. 目标与边界

对照 static-php-cli v3，补齐 phprtv3 在三类能力上的缺口：

- PHP 扩展静态编译：扩展之间的依赖、feature 转发和构建后验证。
- 第三方库静态化：静态链接闭包、pkg-config / 静态归档的完整性和宿主库隔离。
- 产物裁剪与可复现构建：调试符号保留、机器可读安装清单和位级可复现参数。

不在本方案范围：musl / Zig 工具链、`dl()` / 运行时加载差异、UPX、PGO / LTO
调优、编译并行度。依赖 opt 存储、`build_id`、shared / static 变体、Strip 策略
本身按现有设计保留，不重写。

## 2. 现状对比

### 2.1 PHP 扩展静态编译

| 点 | static-php-cli | phprtv3 现状 | 差距 |
| --- | --- | --- | --- |
| 扩展间依赖 | 扩展包声明 `depends` / `suggests`；如 `swoole` 依赖 `ext-openssl`、`ext-curl`，`redis` 按解析到的 `igbinary` / `msgpack` / `session` / `zstd` / `liblz4` 动态拼 configure 参数；解析时把传递依赖扩展标为 static | 组件 `needs` 只指向 dep 槽；`redis` 的 igbinary / msgpack / lz4 / zstd 等写进 `ignored` | 组件不能依赖另一个组件，也不能根据另一个组件是否选中追加参数 |
| 构建后验证 | 每个扩展跑 `php -n --ri <name>`，再跑 `src/globals/ext-tests/<ext>.php`；共享扩展自动加载依赖 | 只有 `verify_modules` 检查 `php -m` 的模块名 | 缺少按扩展的 `--ri` 和功能冒烟 |
| PHP 源码处理 | buildconf 前把外部扩展源码同步到 `php-src/ext/<name>`；集中处理 PHP 8.6 的 `XtOffsetOf -> offsetof` 和已移除宏 | `fold` 时复制组件源码到 `ext/<name>` 并触发 `buildconf --force`；`openssl` / `sqlite3` / `zlib` 各自在 `prepare` 里复制 `config0.m4` | 公共兼容处理分散在各 recipe；部分 8.6 扩展仍因公共 Zend API 变化失败 |
| shared 构建隔离 | phpize 构建执行 `make distclean`，避免 `.lo` / `.libs` 残留污染后续 static in-tree 构建；传递 re2c 变量 | standalone 与 fold 用不同路径，需要确认不会复用带 phpize 残留的源码目录 | 缺少明确的清理或隔离约束，扩展同时声明 static / shared 时有踩坑风险 |

### 2.2 第三方库静态化

| 点 | static-php-cli | phprtv3 现状 | 差距 |
| --- | --- | --- | --- |
| `.pc` 修正 | 各库调用 `patchPkgconfPrefix()` / `patchLaDependencyPrefix()`；如 openssl 补 `Requires.private: zlib`，libxml2 修正 `-liconv`，libxslt 补 `-lstdc++` | 多数 recipe 直接用上游 `.pc`；只有 `libpq.star` 手写 sed 去掉内部库 | 没有统一的 `.pc` 前缀和私有依赖校验，错误到消费者 configure 才暴露 |
| 静态归档 | `libxslt.a` / `libexslt.a` 用 `ar d` 去掉误嵌入的 `.a` 成员 | 没有统一的静态归档检查 | 内嵌 `.a`、空归档等要到链接失败才发现 |
| 静态链接闭包 | `SPCConfigUtil` 统一计算传递依赖的 flags；共享扩展链接时用 `-Wl,--start-group` 包静态库 | 有 `PHPRT_PKG_STATIC=1`、linker 闭包和 shared / static 变体 | 没有在链接前校验所有 `-l` 都能解析到 opt 或系统白名单 |
| 产物完整性 | 库声明 `static-libs`、`headers`，安装完成时检查 | 依赖 `artifacts` 主要只列 `.a` / `.so` | 头文件、`.pc` 缺失不阻止依赖判定为就绪 |
| 可选依赖处置 | 大量显式 `--disable-*` / `-DWITH_*=OFF`，避免宿主探测 | `features` + `disable` 机制存在，但只有部分 dep 写全 | `audit` 只审计 PHP 组件（`src/audit.rs` 限定 `Kind::Component`），不覆盖 dep configure 选项 |

### 2.3 产物裁剪与可复现构建

| 点 | static-php-cli | phprtv3 现状 | 差距 |
| --- | --- | --- | --- |
| Strip 与调试符号 | 默认 strip；strip 前用 `objcopy --strip-debug` + `--add-gnu-debuglink` 把调试信息拆到 `buildroot/debug/*.debug`；`--no-strip` 不关闭优化 | `src/strip.rs` 有 Bundle / CLI Strip 策略，8.6 product bundle 与 fedora43 platform 已开启；默认关闭，直接裁剪，不保留调试文件 | 无法在发布裁剪后保留可调试文件 |
| 安装清单 | `buildroot/build-manifest.json` 记录 schema、工具版本、target、请求包、解析包和 targets（PHP 版本、SAPI、扩展模式） | `state.json`、`.phprt-installed`、`.phprt-deps.json`；marker 是指纹，`.phprt-deps.json` 只写不读 | 没有一份可读的完整解析结果和安装清单 |
| 位级复现 | manifest 记录上下文；提供构建配置覆写 | `build_id` 保证相同记录可复用；未见 `SOURCE_DATE_EPOCH`、路径重写、确定性归档的统一处理 | “可追溯”强，“同输入重建得到相同产物”未保证 |

## 3. 改进项

### P0-2 依赖静态就绪检查

把“库文件存在”扩展为可被静态消费者使用的检查。

1. **pkg-config 规范化**：依赖安装完成后，检查前缀下 `.pc` 的 `prefix`、
   `exec_prefix`、`libdir`、`includedir` 是否指向当前 `{prefix}`（或可写成
   `${prefix}` 相对形式）；允许 recipe 通过显式规则修正 `Requires.private` 等
   私有依赖，替代逐个 recipe 手写 sed。
2. **静态链接解析检查**：对所有 static 变体执行一次
   `pkg-config --static --libs` 解析；所有 `-l` 必须能落到当前 opt、已解析依赖
   的 opt 或平台允许的系统库，否则构建前报错。
3. **静态归档检查**：static 变体的 `.a` 必须存在且非空；检查是否嵌套 `.a`
   成员（允许显式豁免），有异常时给出 recipe 修正点。
4. **产物清单**：依赖的 `artifacts` 除库文件外，按 recipe 声明检查需要的头文件
   和 `.pc`；不需要头文件 / `.pc` 的包显式标记，而不是靠消费者构建失败发现。

验收：`libpq.pc` 现有特例可由统一规则覆盖；人为删掉某库的 `.a` 成员或 `.pc`
时在依赖阶段报错；PHP curl / xsl / openssl 构建能通过同一静态解析检查。

### P0-3 机器可读安装清单

在现有 state、marker、`.phprt-deps.json` 之外，写一份只用于展示和审计的清单
（不参与解析或缓存命中）：

- 位置：安装树旁的 `<安装目标>-<补丁>/manifest.json`，或 `.phprt/<安装目标>-<系列>/`
  下的独立文件；具体路径按现有布局约定确定。
- 内容：schema 版本、phprt 版本、安装目标与 Bundle 身份、平台与
  toolchain / linker、产品版本、选中的 SAPI / 线程模型、组件版本 / 模式 /
  feature、依赖槽的包名 / 版本 / 变体 / `build_id`、有效 Strip 策略、源码
  版本与 sha256。
- 由已解析的 plan 和构建结果生成；安装失败或中断不写完整清单；`--json`
  可导出同一份内容。
- 后续可增加已安装文件路径与 sha256 清单，先不改变现有 marker 的幂等判断。

验收：同一方案重跑得到相同清单；改 feature、依赖版本或 Strip 策略后清单变化；
删除产物不影响解析和 `--reinstall`。

### P1-4 组件级构建后验证

- 组件 recipe 增加 `verify`（命令模板，支持 `{tree}`），或由产品 profile 提供
  统一的 `verify_extension`：至少执行 `{tree}/bin/php -n -m` 检查模块名，
  以及 `{tree}/bin/php -n --ri <module>` 成功。
- 对需要功能确认的扩展，允许 recipe 声明一个安装后的最小冒烟命令（例如
  curl / openssl / redis 的核心函数）；命令失败时安装失败并输出日志位置。
- 复用现有 `verify_modules` 的模块加载逻辑，避免出现两套判断；`add` / `remove`
  的模块检查继续沿用。

验收：缺符号或扩展未加载时安装阶段失败；static fold 和 shared `.so` 两种模式
都能验证。

### P1-5 Strip 可选保留分离调试文件

- 在 Strip 策略中增加独立选项（默认关闭），启用时在 strip 前保存调试信息：
  对 ELF 可执行文件和共享库使用 `objcopy` 拆出 `.debug` 文件并添加
  `gnu_debuglink`；保存位置不进入最终运行布局，按安装实例保存到
  `.phprt/debug/<安装目标>-<补丁>/` 或同类目录。
- 不改变 `--strip` / `--no-strip` 的语义，也不以 `--no-strip` 关闭优化；
  调试文件保存失败作为独立错误或按配置降级，需写清策略。
- 同步检查 `php@8.5` 等 product bundle 是否需要显式开启现有 Strip；不自动
  改变已有默认行为。
- 调试文件不进入 `build_id` 的缓存放行条件，只跟随已生成的产物。

验收：启用后 `file` 显示主产物已裁剪，`.debug` 文件可由调试器关联；`--no-strip`
保留原符号；关闭选项时产物与现在一致。

### P1-6 把 audit 扩展到 dep

- `phprt audit` 除 PHP 组件外，审计当前产品依赖闭包里 dep recipe 的上游
  configure / CMake 选项处置：显式开启、显式关闭、feature / disable，或
  `ignored` 理由。
- 至少覆盖可能被宿主探测静默打开的可选库（zlib、openssl、icu、readline、
  python、lzma 等）；run 时复用现有解压源码，未解压时给出与组件相同的提示。
- 不要求依赖产品决定哪些 dep 需要审计；只输出闭合清单，不改变构建参数。

验收：对现有 PHP 8.5 依赖运行 `audit`，列出未处置项且不误报已有 `features` /
`disable` 参数。

### P2-7 PHP 公共兼容 prepare

- 在 PHP 产品 profile 中提供按系列生效的公共 prepare：处理 `config0.m4` 到
  `config.m4` 的 standalone 需求，以及 8.6 的 `XtOffsetOf` 等公共 Zend API
  兼容改动（范围按实测确定）。
- 命令幂等并进入构建签名；recipe 专属补丁仍留在 recipe 的 `prepare`。
- 不能替代扩展自身的版本兼容验证，只减少重复代码；不适合自动补的项目继续
  在 recipe / 分析表记录原因。

验收：删除各 recipe 重复的 `config0.m4` 复制后 standalone / fold 都能构建；
8.6 对象日志中补丁生效且构建签名变化。

### P2-8 位级可复现参数与验证

- 为构建环境定义可统一注入的 `SOURCE_DATE_EPOCH`（可配置），以及编译器支持
  时的路径映射（如 `-ffile-prefix-map={build}={prefix}` /
  `-fdebug-prefix-map={build}={prefix}`）；归档工具使用确定性选项。
- 提供双目录重建验证步骤：同版本、同 feature、同工具链在两个工作目录构建，
  比较 manifest 和产物哈希；不把“哈希必须相同”作为现有构建的默认承诺，先在
  Linux 上验证并记录差异来源。

验收：至少一个 dep 和一个 PHP 产品完成双重建对比，差异项可定位到具体文件或
编译参数；未启用该选项时现有构建不受影响。

## 4. 实施顺序

1. P0-2 静态就绪检查，先做 `.pc` + 静态链接解析检查，再做归档检查。
2. P0-3 安装清单。
3. P1-4 组件验证；P1-5 调试符号分离；P1-6 dep audit。
4. P2-7 / P2-8 按实际需求推进。

每项独立验收，不要求一次全做；改动通用 Rust 语义时同步补测试和现行文档。

## 5. 风险与处理

| 风险 | 处理 |
| --- | --- |
| `.pc` 规范化误伤上游变量 | 先做检查报告和按库豁免，再逐库启用自动修正；不无条件重写 `.pc` |
| 静态归档检查误报合法的 libtool 合并归档 | 用默认告警 + 显式豁免，确认问题后改为报错 |
| 清单内容随构建细节变化导致误判 | 清单只作展示和审计，不进入 `build_id`、marker 和缓存判定 |
| 调试文件增大磁盘占用 | 选项默认关闭；只保存主产物和声明的入口 / 共享库，按安装实例可清理 |
| 公共兼容 prepare 扩大影响面 | 按 PHP 系列最小范围启用，实测后加入；recipe 专属改动不搬走 |

## 6. 落地后同步的文档

- [design/CONTRACT.md](../design/CONTRACT.md)：组件 `verify`、Strip 调试文件选项、
  清单路径和字段。
- [design/FEATURES.md](../design/FEATURES.md)：组件 feature 验证与审计说明。
- [design/PRODUCT.md](../design/PRODUCT.md)、[design/DESIGN.md](../design/DESIGN.md)：
  manifest、Strip、audit 范围。
- [manual/USER.md](../manual/USER.md)：`phprt audit` 的 dep 输出、manifest 查看、
  Strip 调试文件选项。
- [manual/PHP.md](../manual/PHP.md)：扩展冒烟和静态验证说明。

各项完成后按落地范围把本文对应条目移出；全部完成后将本文移入
`docs/history/completed/` 并更新 [docs/README.md](../README.md)。
