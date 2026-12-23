2026-12-23 17:57 版本升级步骤 4（新主线）：libcurl 8.24.0

升级单元：新增 libcurl 8.24 主线（PHP 8.1～8.6 使用；7.4/8.0 保持 7.88）。

改动：
- `packages/dep/libcurl/source.toml`
  - 新增 `[versions."8.24"]`：version=8.24.0，
    url=https://curl.se/download/curl-8.24.0.tar.xz，
    sha256=fc2186817a3966cc99567da5d7284bcd5ed0538d654a634f666ebeeeebe4b174
    （catalog update --fill-sha256 回填；curl.se 直连查询/下载超时，环境代理完成 2.9MB）
  - 旧 8.23 / 7.88 线及补丁保留。
- `packages/product/php-8.1..8.6/package.toml`
  - `[components.curl.deps] libcurl = ["8.23", "8.24"]`
  - 7.4 / 8.0 保持 `["7.88"]`。
- `bundles/platform/fedora43.toml` / `debian13.toml`
  - 新增 `[dep_options.libcurl."libcurl@8.24"] features = ["ssl", "nghttp2", "zlib", "libidn2"]`
  - 保留 7.88 / 8.23 选项。
- `bundles/product/php/php@8.1..8.6.toml`、
  `php-full-ext@8.1..8.6.toml`、`php-zts-embed@8.6.toml`
  - `[deps] libcurl = "8.24"`；7.4 / 8.0 保持 7.88。
- 更新 `src/package.rs` 的 `php_81_80_product_packages_match_index_contract`：8.1 的
  curl 组件 libcurl 允许线断言改为 `["8.23", "8.24"]`，8.0 保持 `["7.88"]`。
- 新增 `tests/php-ext/curl.php`：扩展加载、libcurl 版本检查（后为兼容 7.4/8.0 保持
  7.88 线，组件测试最低版本改为 7.88.0；8.24 由步骤 plan/state 断言验证）、
  SSL/HTTP2/zlib features 与 http/https protocols、`curl_init` / `curl_setopt` /
  `curl_multi_*` 基础 API（无外部网络请求）。

代表构建（PHP 8.6.1，临时根 `/tmp/opencode/upgrade-libcurl-8.6`）：
- `install php@8.6 --disable-default-component all --component curl --sapi cli --offline --ui plain --no-refresh`
- 首次构建依赖共享 opt 目录约 162 秒（libunistring/libidn2/nghttp2/openssl/zlib-ng/libcurl + PHP）。
- state：components = curl；deps.libcurl line=8.24、version=8.24.0；
  curl_version() = 8.24.0，features 含 SSL/HTTP2/zlib；`tests/php-ext/curl.php` 通过。
- 旧线可选：`plan php@8.6 ... --dep libcurl=8.23` 解析到 8.23.0；
  7.4 / 8.0 默认仍解析到 7.88.1。

多版本动态并发收尾：
- `JOBS=4` 运行 `tests/ci/php-ext-matrix.sh --isolate --series "8.1 8.2 8.3 8.4 8.5" curl`，
  共享 `/home/z/testphp/build`、`/home/z/testphp/downloads` 和已构建依赖 opt，
  5 个系列全部通过，并自动执行 `tests/php-ext/curl.php`；8.6 已在代表构建验证。
- 7.4 / 8.0 plan 确认保持 libcurl 7.88.1。

--static 收尾：
- `JOBS=4 STATIC=1 KEEP=1 tests/ci/php-ext-matrix.sh --isolate --series "8.1 8.2 8.3 8.4 8.5 8.6" curl`，
  共享静态依赖 opt 目录。
- 结果：`8.1/8.2/8.4/8.5/8.6` 首轮通过；`8.3` 再次因共享 build tools 并发 strip
  公共 patchelf 报 `文本文件忙`，单独重跑通过（非 libcurl 问题）。
- 对所有 6 个安装树确认：`ldd php` 不链接 `libcurl.so`；
  `myphp-<系列> -n tests/php-ext/curl.php` 全部通过（`-n` 证明 curl 静态编入）。
- 未做：默认组件全量 `--static` 回归、真实网络请求测试、nginx/GreatSQL 后续阶段。
