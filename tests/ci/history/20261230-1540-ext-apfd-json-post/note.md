2026-12-30 接入 PIE 候选 PECL apfd 1.0.3 与 json_post 1.1.0（PHP 7.4～8.6，联合测试）。

源码与实现：
- apfd 来源 `https://pecl.php.net/get/apfd-1.0.3.tgz`，sha256
  `de222ad4231f410d71b8232b01e3e22c9cc27a68e6d272f153b230f2b048995f`；上游索引
  `https://pecl.php.net/rest/r/apfd/allreleases.xml` 取 stable；缓存
  `/home/z/testphp/downloads/php-apfd/apfd-1.0.3.tgz`（另放 `downloads/apfd/` 备查）。
- json_post 来源 `https://pecl.php.net/get/json_post-1.1.0.tgz`，sha256
  `31af67f0f08e6a928750a3bff863d5caa5fbc29d3568d117d5a0e74857cde376`；上游索引
  `https://pecl.php.net/rest/r/json_post/allreleases.xml` 取 stable；缓存
  `/home/z/testphp/downloads/php-json_post/json_post-1.1.0.tgz`（另放 `downloads/json_post/` 备查）。
- `packages/components/php/apfd/`：
  - `package.toml`：compat `1.0` 覆盖 7.4～8.6。
  - `source.toml`：`1.0` 线 artifact 1.0.3。
  - `apfd.star`：`modes = ["static", "shared"]`、`modules = ["apfd"]`、autoconf >= 2.68、
    configure `--enable-apfd`、ini `20-apfd.ini`；无外部依赖、无 `prepare`、无 INI/函数/常量。
    RINIT 在非 POST 请求上查找 `SG(known_post_content_types)`，调用已注册的 reader /
    default_post_reader / `sapi_handle_post()`，把结果写回 `$_POST` / `$_FILES`；只在
    Web SAPI（含 `cli-server`）生效。
- `packages/components/php/json_post/`：
  - `package.toml`：compat `1.1` 覆盖 7.4～8.6。
  - `source.toml`：`1.1` 线 artifact 1.1.0。
  - `json_post.star`：`modes = ["static", "shared"]`、`modules = ["json_post"]`、
    autoconf >= 2.68、configure `--enable-json-post`（连字符）、ini `20-json_post.ini`；
    无外部库，依赖内置 `json`（源码 `ZEND_MOD_REQUIRED("json")`）。
  - PHP 8.6 `prepare` 两处兼容（grep 标记幂等，仅 8.6 生效）：
    1. `JSON_G(error_code)` → `JSON_G(error_details).code`：PHP 8.6 的 ext/json
       全局错误码由 `php_json_error_code error_code` 改为
       `php_json_error_details error_details`（含 code/line/column）。
    2. `zval_dtor(arg);` → `zval_ptr_dtor_nogc(arg);`：PHP 8.6 删除了
       `zval_dtor` 宏，旧宏展开为 `zval_ptr_dtor_nogc`。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加入
  `apfd = "1.0"`、`json_post = "1.1"`；各 full-ext 的 `[default_components]` 加入
  `apfd = {}`、`json_post = {}`；无新增 `[deps]`。
- 烟测：
  - `tests/php-ext/apfd.php`：断言模块加载、版本 1.0.3、`ReflectionExtension::info()`
    的 APFD Support / 内容类型表；启动 `php -S`（当前 PHP 二进制，继承
    PHPRC/PHP_INI_SCAN_DIR 并传 `-d extension_dir`），用原始 HTTP 验证 PUT
    URL-encoded（带 charset 参数）、PUT multipart 字段与文件上传（文件名/类型/大小/
    error/内容）、PATCH、POST 原生解析、PUT 空请求体；加载 `json_post` 时额外验证
    PUT/PATCH JSON 联合解析。
  - `tests/php-ext/json_post.php`：断言模块加载、版本 1.1.0、`ReflectionExtension::info()`
    的 json_post support 与 4 个 INI；启动 `php -S` 验证 POST `application/json` /
    `text/json` / 带 charset、嵌套对象、空对象、根数组、标量忽略、畸形 JSON 默认行为
    （`JSON_POST_ERROR` = `JSON_ERROR_SYNTAX`，无 warning）、`flags=0` 解析为
    `stdClass` 且空对象不替换、`json_post.onerror.response=400` + warning 日志、
    `json_post.onerror.exit=1` 空响应体；加载 `apfd` 时验证 PUT `application/json`
    与 PATCH `text/json` 联合解析。
- 开发中发现并处理的问题：
  - 初次 8.6 shared 编译 `json_post` 失败：`zval_dtor` 隐式声明错误（PHP 8.6 移除
    宏），以及随后 `JSON_G(error_code)` 字段不存在；由 8.6 `prepare` 两处补丁修复。
  - 7.4 首次烟测失败：畸形请求体用 `{"a` 在该版本/系列解析器下错误码为 3
    （control char），与 `JSON_ERROR_SYNTAX`（4）不一致；测试改用 `{`，各系列均返回
    `JSON_ERROR_SYNTAX`，错误码断言稳定。
  - source.toml 初稿 sha256 少抄字符导致离线缓存校验失败并删掉缓存文件；核对实际
    `31af67f0f08e6a928750a3bff863d5caa5fbc29d3568d117d5a0e74857cde376` 后修复并补回缓存。

验证结果：
- 合并矩阵（`--disable-default-component all --component apfd --component json_post`，
  离线，JOBS=3 / PARALLEL=6）：
  - shared：7.4、8.0、8.1、8.2、8.3、8.4、8.5、8.6 全部 PASS，
    日志 `/home/z/testphp/apfdjp-test-shared/logs/`，总日志 `/tmp/opencode/apfdjp-shared.log`；
  - `STATIC=1`（PHP `--static` fold）：同样 8 个系列全部 PASS，
    日志 `/home/z/testphp/apfdjp-test-static/logs/`，总日志 `/tmp/opencode/apfdjp-static.log`；
  - 各系列 smoke 日志均为 `PHP <版本> smoke OK` + `apfd smoke ok` + `json_post smoke ok`，
    无 warning / notice / deprecated / error。
- 先导单系列验证：8.6 shared、7.4 shared 均通过；临时目录已清理，结果由完整矩阵覆盖。
- `php-full-ext@8.6`、`php-zts-embed@8.6 --component apfd --component json_post` 的
  `plan` 均通过并包含 `component:apfd` 与 `component:json_post`。
- `audit php@8.5` / `audit php@8.6`：
  - `component:apfd`：`--enable-apfd` → configure，`stale` / `features` 为空；
  - `component:json_post`：`--enable-json-post` → configure，`stale` / `features` 为空；
  - 两次完整 audit 退出码为 1，原因是隔离 build 目录中其他组件源码未解压
    （8.5 报 47 项、8.6 报 35 项），与 apfd / json_post 无关。
- 回归检查：`python3 scripts/check-bundles.py` 通过；`git diff --check` 通过；
  `php -l` 两个烟测文件通过；`scripts/check-docs.py check` 只报既有坏链
  `docs/history/completed/PARENT-CONSTRAINTS.md -> ../../plan/STATIC-LTO.md`。

未测 / 边界：
- 上游 PHPT 未逐条运行：apfd 的 `001`～`003` 依赖 run-tests 的 `--PUT--`，`json_post001`
  需要 json_post；json_post 的 12 个 PHPT 依赖 `--POST_RAW--` CGI 环境。本仓库用内置
  server 的自建烟测覆盖等价行为。
- 未跑 `php-full-ext@8.6` 完整安装、ZTS 变体。
- apfd 仅 SAPI 生效，CLI 下无行为；上游最后版本 2021 年，8.6 编译/运行已实测通过。
- json_post 32 位大整数 flags 场景未验证（本地 64 位）；`json_post.flags` 的其他
  位组合只验证默认值与 0。
