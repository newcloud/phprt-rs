# PHP 扩展 http / raphf 接入

状态：已完成（2026-12-23，本次工作区提交）。仅作历史；现行行为见
[manual/PHP.md](../../manual/PHP.md) §4.1 / §4.1.1、
[design/PHP-8.6-EXTENSIONS.md](../../design/PHP-8.6-EXTENSIONS.md) §3.9、
[manual/RECIPES.md](../../manual/RECIPES.md) §4。代码与本文冲突时以代码实际行为为准。

本文承接原 static-php-cli 扩展接入方案（已删除；剩余项见
[static-php-cli 剩余扩展接入方案](../../plan/static-php-cli-剩余扩展接入方案.md)）的 C2 中
`raphf` + `http` 两项，同时使用
[组件间依赖与 feature 转发](组件间依赖与feature转发.md)已经落地的
`component("名字")` 组件依赖能力。C2 的 `lz4` / `xz` / `fastchart` / `mysqlnd_*`
不在本方案范围内。

实际构建验收使用最小安装方式：使用
[组件全禁与最小安装方案](组件全禁与最小安装方案.md)的
`--disable-default-component all --component 'http'` 清空默认组件，再由
`component("raphf")` 自动带入 `raphf`。这样既不靠默认组件集掩盖依赖缺口，也容易覆盖
PHP 7.4～8.6 的 shared 与 `--static` 矩阵；本方案直接使用这个最小安装入口，不另造开关。

`http` 和 `raphf` 都是 PECL 外部扩展，不属于 PHP 内置扩展：

- `raphf`：`m6w6/ext-raphf`，包目录应为 `packages/components/php/raphf/`；
- `http`：`m6w6/ext-http`，包目录应为 `packages/components/php/http/`；
- 两者都通过 `package.toml`、`source.toml`、`.star` recipe 声明，不放在
  `packages/product/php-<系列>/ext/`。

## 1. 目标

- 把 `raphf` 和 `http` 作为外部 PHP 组件接入 phprt，按实际验证结果声明
  `[compat]` 与 Bundle 版本线。
- `http` 通过 `needs = [..., component("raphf")]` 声明对 `raphf` 的 PHP 组件硬依赖；
  选中 `http` 时 `raphf` 自动进入方案，并且先构建、先加载。
- 在 PHP 7.4～8.6 中按实际通过的系列完成 shared 与 static fold 两种构建及功能烟测：
  `raphf` 覆盖 7.4～8.6；`http` 4.3.1 上游要求 PHP >= 8.0，覆盖 8.0～8.6，7.4 明确
  不声明（7.x 的 3.x 还需 `propro`，未接入）。
- 补齐 `http` / `raphf` 的 Bundle 声明、上游选项 `audit` 处置和用户文档。

非目标：

- 不处理 C2 其余扩展；不把 `http` 的可选库全部默认开启。
- 不新增组件依赖 / feature 转发语法，直接复用已落地机制。
- 不把 `http` / `raphf` 写成内置组件，不修改 `core_components` 或产品内置组件清单。
- 不把 `raphf` 的 PHP 8.6 API 补丁无条件套到 7.4～8.5；补丁按源码要求和实测系列写。

## 2. 源码与契约确认

接入前先确认以下上游事实，并把结论记录到
`tests/ci/history/<时间>-ext-http-raphf/`：

1. **版本线与源码地址**
   - 查 `m6w6/ext-raphf`、`m6w6/ext-http` 的稳定版本/标签，按现有
     `source.toml` 规则写下载地址、sha256 和 upstream（不写补丁号）。
   - 先确认只有一条线还是需要按 PHP 系列拆 recipe；拆线规则沿用
     `docs/design/ADD-RECIPE.md`，每个 `[compat.<线>]` 只写实际测试通过的系列。
2. **`raphf` 能力**
   - 上游配置参数、模块名 `raphf`、是否同时支持 static 与 shared。
   - static-php-cli 记录的 PHP 8.6 兼容补丁：
     - `ZEND_RESULT_CODE` → `zend_result`；
     - `zval_dtor` → `zval_ptr_dtor_nogc`；
     - `Makefile.frag` 中 `clean` hook 与头文件发布修复；
     - 让 `http` 能找到 `ext/raphf/php_raphf_api.h` 的头文件布局修复。
   - 这些修复只能通过组件 `prepare` 做幂等处理，并确认 shared 与 static fold 都需要
     哪些步骤；不修改上游 tarball，不在通用执行器里按文件名特殊处理。
3. **`http` 依赖与 configure**
   - 确认 configure 参数和上游探测逻辑；static-php-cli 的参考写法是
     `--with-http`、`--with-http-zlib-dir=...`、`--with-http-libbrotli-dir=...`、
     `--with-http-libcurl-dir=...`，以及对可选库的 `--without-http-*-dir`。
   - 区分必须依赖与可选集成：
     - 必须依赖：`raphf` PHP 组件、`libcurl`、`zlib`、`libbrotli` 对应的 dep 槽；
     - 可选 / 条件集成：`iconv`、`icu` / `libicu`、`idn2`、`libevent`、
       `libidn` / `libidnkit` / `libidnkit2` 等，按实测决定写成 feature、普通 dep
       feature 还是 `ignored`，不能因为上游列出就全部写成硬依赖。
   - 确认 `http` 的 PHP 模块依赖表是否还要求 PHP 其它组件（例如是否只是 C `libcurl`
     还是也需要 PHP `curl` 扩展）；若需要 PHP 组件依赖，同样用 `component("名字")`
     写进 `needs`，不能猜测或用裸名。
4. **选项盘点**
   - 新增两个 recipe 后必须按 [FEATURES.md](../../design/FEATURES.md) 跑
     `phprt audit php@8.5`，把每个上游选项处置成 `configure` / `features` /
     `dep_configure` / `component_configure` / `ignored`（含理由）。

## 3. 推荐文件与声明草图

以下为方向示意，版本线、configure 参数和补丁以第 2 节实测结果为准：

```text
packages/components/php/raphf/
  package.toml
  source.toml
  raphf.star

packages/components/php/http/
  package.toml
  source.toml
  http.star
```

`raphf`：

```python
def target(ctx):
    return component(
        modules = ["raphf"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = [
            # 仅实际需要的 PHP 系列执行；必须幂等
        ],
        configure = ["--enable-raphf"],
        ini = "20-raphf.ini",
        desc = "RAPHF 资源与持久化句柄扩展",
    )
```

`http`：

```python
def target(ctx):
    return component(
        modules = ["http"],
        modes = ["static", "shared"],
        needs = ["libcurl", "zlib", "libbrotli", component("raphf")],
        tools = [tool("autoconf", min = "2.68")],
        configure = [
            "--with-http",
            "--with-http-zlib-dir={dep:zlib}",
            "--with-http-libbrotli-dir={dep:libbrotli}",
            "--with-http-libcurl-dir={dep:libcurl}",
        ],
        features = {
            # 可选集成只按实际验证结果加入；未接入的写 ignored 并给理由
        },
        ini = "21-http.ini",
        desc = "PECL HTTP 扩展，依赖 RAPHF 和 libcurl",
    )
```

- `http` 和 `raphf` 作为两个独立外部组件，不能合并成一个 recipe。
- `raphf` 的 ini 文件名必须排在 `http` 前，保证 shared 模块加载时 `http` 能找到
  `raphf` 模块；示例用 `20-raphf.ini` / `21-http.ini`，实际以产品现有 ini 编号规则为准。
- `http` 的可选 feature 若启用额外 dep，按 dep 的 `needs` 引入，不把 `libcurl` /
  `libbrotli` 等全部写成无条件 feature。
- 若 `raphf` 头文件在 shared 模式包含路径与 static fold 不同，在 recipe 中用
  `prepare` / `env` 或标准 configure 参数解决，不新增占位符或 Rust 特判。

## 4. Bundle 与文档改动

- 在 `bundles/product/php/php@<系列>.toml` 和
  `bundles/product/php/php-full-ext@<系列>.toml` 的 `[components]` 写入通过验证的
  `raphf` / `http` 版本线；只在对应系列实测通过时写。
- 若 `http` / `raphf` 需要约束依赖线，在各自 `package.toml` 的
  `[compat.<线>.deps]` 写允许线；依赖库默认线只写 Bundle 的 `[deps]`（已有 `libcurl`、
  `zlib`、`libbrotli` 等共用默认线，不重复写）。
- 按现有外部扩展规则，是否需要进入 `php-full-ext@8.6.toml` 的
  `[default_components]` 以 8.6 实测结果为准；未通过 8.6 时只声明通过的 compat 系列。
- 同步文档：
  - [manual/PHP.md](../../manual/PHP.md)：PHP 外部扩展支持表与示例；
  - [manual/RECIPES.md](../../manual/RECIPES.md)：如新增常见改法示例；
  - [design/PHP-8.6-EXTENSIONS.md](../../design/PHP-8.6-EXTENSIONS.md)：8.6 兼容状态；
  - 原 static-php-cli 扩展接入方案（已删除，剩余项见
    [static-php-cli 剩余扩展接入方案](../../plan/static-php-cli-剩余扩展接入方案.md)）：
    C2 中 `raphf` + `http` 标记完成后移出未完成范围；
  - 落地后把本方案移入 `docs/history/completed/` 并更新索引。

## 5. 测试与验收

### 5.1 单元 / plan 用例

在 `tests/static_plan.rs` 或独立的 plan 测试中覆盖：

- `--component 'http'` 时 plan 自动包含 `component:raphf`，且顺序
  `component:raphf` 在 `component:http` 前；
- `http` 的 `needs` 显示 `component:raphf` 和 `libcurl` / `zlib` / `libbrotli` 等
  dep 槽；反向验证 `--component 'raphf'` 不会带入 `http`；
- shared 模式下 `raphf` / `http` 的 ini 文件名和加载顺序；
- static fold 模式下 `--static` 选中 `http` 时 `raphf` 一并折叠；
- 各系列不满足 compat 时在求解阶段拒绝，不产出半份计划；
- 若 `http` 可选 feature 打开，确认对应 dep 槽和 feature 参数进入计划。
- 最小安装组合：`--disable-default-component all --component 'http'` 的 plan 只保留
  `http` 显式组件，并自动带入 `component:raphf`；`--disable-default-component all
  --component 'raphf'` 不会带入 `http`。`install` 落盘时 `state.components` 只写显式
  组件、不把闭包里的 `raphf` 写成隐式选择；同一组参数重复 `plan` / `install` 和
  `scheme` 导出的方案结果一致。

### 5.2 多版本实际构建矩阵

测试机制遵循 [tests/ci/README.md](../../../tests/ci/README.md) 的“一次性脚本和记录”
规则，并可复用其多版本做法：

- `tests/ci/php-ext-matrix.sh`：自动读取配方 `[compat]` 得到每个 PHP 系列的组件，
  逐系列跑 `plan`，再按需每系列一次安装并做 `php -m` / 功能烟测；支持 `STATIC=1`、
  `SMOKE_PHP`、`--series` 和 `--matrix`。当前脚本还没有 `--disable-default-component
  all` 入口，历史脚本可直接调用下面的最小安装命令，或等后续按需复用其兼容线推导。
- `tests/ci/php-reset-install.sh`：并发执行 `install --reset`，并对所有系列执行
  `--static`，检查入口、版本、默认模块、`php -n -m`、扩展函数和静态 `ldd`；用于最后
  的默认产品回归。它同样按现有默认组件集安装，不代替最小安装验证。
- 落地时在 `tests/ci/history/<时间>-ext-http-raphf/test.sh` 按声明支持的 PHP 系列
  写一次矩阵，命令示例统一用逗号分隔组件：

```bash
# 最小 shared 安装（http 自动带入 raphf）
phprt install php@8.5 --disable-default-component all --component 'http'

# 最小 static fold 安装
phprt install php@8.5 --disable-default-component all --component 'http' --static

# 只验证 raphf 不会反向带入 http
phprt install php@8.5 --disable-default-component all --component 'raphf'
```

多版本执行时对 PHP 7.4～8.6 中每个声明支持的系列分别运行上面命令（可先把
`--root` 指到临时项目根，并复用下载/构建缓存）。最小安装本身只应包含 `http`
自动带入的 `raphf`，不得靠 bundle 的 `[default_components]` 掩盖缺失依赖：

- **shared**：对每个声明支持的系列执行最小 shared 安装，验证：
  - 生成 `.so`、对应 `etc/conf.d/*.ini`，且 `raphf` 的 ini 排在 `http` 前；
  - `php -m` 同时出现 `raphf`、`http`，无加载失败；
  - `http` 的功能烟测可用（如 `extension_loaded('http')` 和 `http\Client` /
    `http\Message` 等类或函数调用，具体以上游 API 为准；在历史脚本的
    `SMOKE_PHP` 或等价检查中补 `raphf`、`http` 两项）；
  - 重复一次相同的 `install` 不改变方案，`scheme` 导出的命令能复现同一组显式组件。
- **static fold**：对每个声明支持的系列执行最小 `--static` 安装，验证：
  - `php -n -m` 包含 `raphf` 和 `http`；
  - `php -n` 下功能烟测通过；
  - `ldd` 不会把树内 `libcurl` / `zlib` / `libbrotli` 重新链接为动态树内库。
- **边界**：PHP 8.6 分别验证 `raphf` 的 API 补丁和头文件发布、`http` 编译；
  任一未通过就收窄该组件的 compat 系列，再跑对应矩阵，不把失败系列留在声明里。
  PHP 7.4～8.5 也要按各自系列实跑，不能只根据 8.6 结果写宽 compat。
- **默认产品回归**：最小安装矩阵通过后，至少用 `tests/ci/php-reset-install.sh` 跑一次
  `SERIES=8.5 STATIC_SERIES=8.5`（或其他代表性系列）的默认 `--reset` 和 `--static`，
  确认 `raphf` / `http` 的 Bundle 变更不改变原有默认构建结果。

### 5.3 记录与验收

按 [tests/ci/README.md](../../../tests/ci/README.md) 在
`tests/ci/history/<时间>-ext-http-raphf/` 落盘 `test.sh` 与 `note.md`，记录覆盖的
PHP 系列、组件版本线、最小安装 / shared / static 组合、烟测脚本、失败日志路径和
未测项。

验收条件：

- `phprt audit php@8.5`（及声明支持的系列）退出码 0，`http` / `raphf` 的上游选项
  全部有处置；
- `phprt plan php@8.5 --component 'http'` 显示 `component:raphf` 边并在 `http` 前；
- `raphf`、`http` 在所有声明的 compat 系列上，以
  `--disable-default-component all --component 'http'` 的最小 shared 与 `--static`
  实际构建通过，烟测通过；
- `php -m` / `php -n -m` 中依赖模块顺序正确，无 `raphf` 缺失导致的 `http` 加载失败；
- 最小安装后的 `state.components` 只含显式组件，闭包带入的 `raphf` 不写回 state；
- Bundle 文件通过 `python3 scripts/check-bundles.py`，文档通过
  `python3 scripts/check-docs.py check`；
- 本方案移入 `docs/history/completed/`，现行文档与 [docs/README.md](../../README.md) 已更新。

## 6. 风险与处理

| 风险 | 处理 |
| --- | --- |
| `http` 找不到 `raphf` 头文件或共享符号 | static 与 shared 分别验证；必要时在 `raphf` 的幂等 `prepare` 中发布头文件，shared 检查包含路径和模块加载顺序 |
| PHP 8.6 移除 `ZEND_RESULT_CODE` / `zval_dtor` | 只对实际失败的系列在 `raphf` recipe 的 `prepare` 里做幂等替换，逐系列实编，不全局套用 |
| `http` 可选库很多导致依赖膨胀 | 先确认必需依赖（raphf / libcurl / zlib / libbrotli），其余按 `audit` 和实测处置为 feature 或 `ignored` |
| 版本线/ABI 不兼容 | 按 `ADD-RECIPE.md` 用 compat 限系列，必要时拆线；不在没实测前写宽 compat |
| `http` 与 PHP `curl` 扩展混淆 | 先查 upstream `config.m4` / 模块依赖：C 库写 dep 槽 `libcurl`，PHP 扩展依赖才写 `component("curl")`，两者不猜 |
| 默认 `php-full-ext@8.6` 受影响 | 只有 8.6 实际测试通过后才把组件加入 8.6 默认集，否则保留为可选组件并记录 |
| 最小安装测试入口 | 使用已落地的 `--disable-default-component all --component 'http'`；验收必须跑该入口的 shared 与 `--static` 矩阵，不能用手工覆盖默认集代替 |


## 7. 落地记录

- 新增 `packages/components/php/raphf/`（2.0.2，7.4～8.6）与
  `packages/components/php/http/`（4.3.1，8.0～8.6）；两者均声明 `static` / `shared`。
- `http` 通过 `needs = ["libcurl", "zlib", "libbrotli", component("raphf")]` 依赖
  `raphf`；shared ini 为 `20-raphf.ini` / `21-http.ini`。
- `raphf` 的 `prepare`：PHP 8.6 在 `src/php_raphf_api.h` 注入 `ZEND_RESULT_CODE ->
  zend_result`、`zval_dtor -> zval_ptr_dtor_nogc`、`XtOffsetOf -> offsetof` 兼容宏
  （7.4～8.5 不生效）；发布 `php_raphf_api.h` 并去掉 `Makefile.frag` clean 钩子；
  展平 `config0.m4` 到 `config.m4` 并删除 `config0.m4`，避免 PHP `buildconf` 的
  `build/config-stubs` 重复注册。
- `http` 的 `prepare`：将 `config9.m4` 的 `m4_foreach` 路径改为绝对源码路径并展平到
  `config.m4` 后删除 `config9.m4`；发布 `src/*.h` 并去掉 clean 钩子。组件 `env`
  设置 `PECL_cv_HAVE_EXT_raphf=yes`，解决 phprt 在全部构建结束后才写 shared ini、
  configure 的 `php -m` 看不到 raphf 的问题。
- `http` 在 PHP 8.6 的额外源码兼容（均包在 `#if PHP_VERSION_ID >= 80600`）：
  `php_http_client_curl_user.c` 把 `ai_user_handler` 转换为 `zend_arg_info`；
  `php_http_filter.c` 补 filter ops 的 NULL seek 槽、`php_stream_filter_alloc` 的
  `PSFS_SEEKABLE_NEVER` 参数与 `bool` persistent 工厂签名；
  `php_http_message.c` / `php_http_message_body.c` 把旧 `_php_stream_write` /
  `_php_stream_read` 映射到 `php_stream_write` / `php_stream_read`。
- 可选库 libevent / libidn2 / libicu / libidn / libidnkit / libidnkit2 固定传
  `--without-http-*-dir`；`--with-http-shared-deps` 默认保留并记 `ignored`；iconv /
  hash 集成跟随 PHP 产品选择，不写成硬组件依赖。
- `packages/dep/libcurl/libcurl.star` 默认 make 增加 `make install-binSCRIPTS`，
  安装 `curl-config` 脚本供 http configure 探测；7.88 线显式 `--enable-ipv6`
  避免 GCC 15 下旧 configure 的 IPv6 探测误判使 `CURLOPT_ADDRESS_SCOPE` 运行时失败。
- Bundle：`php@<系列>`、`php-full-ext@<系列>`、`php-zts-embed@8.6` 补顶层线；
  8.6 完整通过后把 `raphf` / `http` 加入 `php-full-ext@8.6` 默认组件。
- 回归测试：`tests/static_plan.rs` 新增 `component_dependencies_plan_http_raphf`；
  `tests/php_74_package.rs` 外部组件数 22→23；`tests/php_85_package.rs` /
  `tests/php_86_package.rs` 补外部组件断言。
- 最小安装矩阵：7.4 `raphf`（shared / `--static`）、8.0～8.6 `http`（自动带入 raphf，
  shared / `--static`）全部通过；脚本与记录见
  `tests/ci/history/20261223-1509-ext-http-raphf/`。
