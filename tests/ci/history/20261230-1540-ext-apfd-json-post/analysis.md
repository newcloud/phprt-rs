# apfd 1.0.3 与 json_post 1.1.0 源码与接入分析（2026-12-30）

## 来源

| 项 | apfd | json_post |
| --- | --- | --- |
| 扩展 | PECL `apfd` | PECL `json_post` |
| 版本线 / 补丁 | `1.0` / 1.0.3 | `1.1` / 1.1.0 |
| 发布日期 | 2021-10-04 | 2021-09-23 |
| 下载地址 | `https://pecl.php.net/get/apfd-1.0.3.tgz` | `https://pecl.php.net/get/json_post-1.1.0.tgz` |
| sha256 | `de222ad4231f410d71b8232b01e3e22c9cc27a68e6d272f153b230f2b048995f` | `31af67f0f08e6a928750a3bff863d5caa5fbc29d3568d117d5a0e74857cde376` |
| 上游索引 | `https://pecl.php.net/rest/r/apfd/allreleases.xml`（stable） | `https://pecl.php.net/rest/r/json_post/allreleases.xml`（stable） |
| 许可 | BSD-2-Clause | BSD-2-Clause |
| 本地缓存 | `/home/z/testphp/downloads/php-apfd/apfd-1.0.3.tgz`（另放 `downloads/apfd/` 备查） | `/home/z/testphp/downloads/php-json_post/json_post-1.1.0.tgz`（另放 `downloads/json_post/` 备查） |

两者都是 Michael Wallner（m6w6）维护的 SAPI 表单处理扩展，无外部库依赖。

## apfd 1.0.3

- `config.m4:1-5` 只有 `--enable-apfd`，编译 `php_apfd.c`。
- `package.xml` 最低要求 PHP 5.3.0；源码有 `PHP_VERSION_ID >= 70000` 分支，无平台限制。
- 模块只注册 `RINIT(apfd)` 与 `MINFO(apfd)`，没有函数、常量或 INI。
- `php_apfd.c:136` 在 `RINIT` 检查 `SG(request_info)`：请求方法存在、不是 `POST`、`Content-Type` 非空时，截取分号/逗号/空格前的媒体类型并小写，在 `SG(known_post_content_types)` 查找已注册处理器（第 137～144 行）。
- 命中后（第 147～161 行）备份并重置 `$_POST` / `$_FILES`，调用该类型的 `post_reader`、SAPI 的 `default_post_reader` 和 `sapi_handle_post()`，再通过 `apfd_update()` 把 `_POST` / `_FILES` 写回 `EG(symbol_table)`（第 66～73 行）。
- 没有外部依赖；PHP 7.4～8.6 可编译，实际行为只能在 Web SAPI（含 `cli-server`）中验证，CLI 下 `request_method` 为空不会触发。

## json_post 1.1.0

- `config.m4:1-5` 只有 `--enable-json-post`（连字符），编译 `php_json_post.c`，并调用 `PHP_ADD_EXTENSION_DEP(json_post, json, true)`。
- 源码 `php_json_post.c:208-211` 硬依赖 `ZEND_MOD_REQUIRED("json")`；PHP 7.4～8.6 的 `json` 是固定核心组件，不需要登记外部组件依赖。
- `MINIT`（第 177～195 行）在 SAPI 注册 `text/json` 与 `application/json` 两种内容类型，reader 为 `sapi_read_standard_form_data`，handler 为 `php_json_post_handler`；注册 4 个 `PHP_INI_PERDIR` 配置。
- INI：`json_post.flags`（默认 `1`，即 `PHP_JSON_OBJECT_AS_ARRAY`）、`json_post.onerror.response`（默认 `0`）、`json_post.onerror.exit`（默认 `0`）、`json_post.onerror.warning`（默认 `0`）（第 27～32 行）。
- Handler（第 68～175 行）从 `SG(request_info).request_body` 读请求体（第 75～78 行），用 `php_json_decode_ex()` 按 `flags` 与 `PG(max_input_nesting_level)` 解码（第 84～92 行）；仅在结果是非空数组或对象时替换 `$_POST`（第 94～107 行）。默认把 JSON 对象解析成关联数组。
- 每次解析注册运行期常量 `JSON_POST_ERROR`（第 157 行），值来自 `ext/json` 的错误码；错误时按 INI 设置 HTTP 状态（第 160～162 行）、发 warning（第 163～165 行）或 `sapi_send_headers()` + `zend_bailout()`（第 166～169 行）。
- 包描述写“没有常量”，但源码第 157 行实际注册 `JSON_POST_ERROR`，setup 测试覆盖该常量。

### PHP 8.6 兼容补丁（必需）

1. **错误码全局字段变更**：PHP 8.5 及更早的 `ext/json/php_json.h` 中模块全局变量为 `php_json_error_code error_code`；PHP 8.6 改为 `php_json_error_details error_details`（含 `code` / `line` / `column`，`ext/json/json.c` 也改用 `JSON_G(error_details)`）。`php_json_post.c` 第 157 / 159 / 164 行仍访问 `JSON_G(error_code)`，8.6 编译会因成员不存在失败。`prepare` 仅在 8.6 把 `JSON_G(error_code)` 替换为 `JSON_G(error_details).code`。
2. **`zval_dtor` 宏移除**：PHP 8.6 的 `Zend/zend_variables.h` 删除了 `#define zval_dtor(zvalue) zval_ptr_dtor_nogc(zvalue)`（8.5 及更早存在）。`php_json_post.c:99` 的 `zval_dtor(arg);` 在 8.6 编译报隐式声明错误；`prepare` 在 8.6 改为同一底层函数 `zval_ptr_dtor_nogc(arg);`。

上述两处补丁都覆盖在 `packages/components/php/json_post/json_post.star` 的 `prepare` 中，用 grep 标记保证幂等；7.4～8.5 不改动源码。

## 联合行为

- `apfd` 在非 POST 请求上查找 `SG(known_post_content_types)`；`json_post` 的 `MINIT` 已把 `application/json` / `text/json` 注册进该表，因此两者同时加载时，`PUT` / `PATCH` 携带 JSON 也能由 `json_post` 的 handler 解析进 `$_POST`。
- 单独加载 `json_post` 时仍只处理 POST；单独加载 `apfd` 时不识别 JSON（但可解析 URL-encoded / multipart）。

## 组件与 bundle 落点

- `packages/components/php/apfd/`：`package.toml` compat `1.0` 覆盖 7.4～8.6；`source.toml` 1.0 线 artifact 1.0.3；`apfd.star` 配置 `modes = ["static", "shared"]`、`--enable-apfd`、`20-apfd.ini`。
- `packages/components/php/json_post/`：`package.toml` compat `1.1` 覆盖 7.4～8.6；`source.toml` 1.1 线 artifact 1.1.0；`json_post.star` 配置 `modes = ["static", "shared"]`、`--enable-json-post`、`20-json_post.ini`，以及 8.6 的两处 `prepare` 补丁。
- Bundle：7.4～8.6 `php@` / `php-full-ext@` 顶层与 `php-zts-embed@8.6` 加入 `apfd = "1.0"`、`json_post = "1.1"`；各 full-ext `[default_components]` 加入 `apfd = {}`、`json_post = {}`；无新增 `[deps]`。

## 验证方式

- 矩阵：`tests/ci/php-ext-matrix.sh --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" apfd json_post`，最小安装同时装两个组件，分别运行 shared 与 `STATIC=1`，共 16 个系列用例。
- `tests/php-ext/apfd.php`：启动当前 PHP 二进制的内置服务器（`php -S`），用原始 HTTP 请求验证 PUT URL-encoded（含 charset 参数）、PUT multipart 表单与文件上传、PATCH、POST 保持原生行为、空请求体；加载 `json_post` 时额外验证 PUT/PATCH JSON 联合解析。
- `tests/php-ext/json_post.php`：同样用内置服务器验证 POST `application/json` / `text/json` / 带 charset、嵌套对象、空对象、根数组、标量忽略、畸形 JSON 默认行为、`flags=0` 解析为 `stdClass`、`onerror.response` + warning、`onerror.exit`；加载 `apfd` 时验证 PUT/PATCH JSON 联合解析。
- 上游 PHPT：apfd 的 `001`～`003` 使用 `--PUT--`，`json_post001` 需同时加载 json_post（即联合测试场景）；json_post 的 12 个 PHPT 使用 `--POST_RAW--`。均依赖 `run-tests.php` 的 CGI 请求环境；本仓库矩阵用自建 SAPI 烟测替代，没有逐条跑上游 PHPT。
