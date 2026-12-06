2026-12-07 01:30 验证 PHP 8.5 `--static` 全链路

方式：`install php@8.5 --static`，项目根 `/tmp/opencode/phprt-static-test`，
下载缓存复用 `/home/z/testphp/downloads`。
测试范围：openssl / libcurl / libxml2 / sqlite / libsodium / zlib-ng-compat / libzip
静态构建；PHP cli 默认组件 fold；产品构建环境的 pkg-config 包装脚本。

结果：
- 7 个声明了 static 的依赖前缀里只有 `.a`，没有 `.so` 残留。
- `ldd bin/php` 不再出现 libssl / libcrypto / libcurl / libxml2 / libsqlite3 /
  libsodium / libz；libffi 和 oniguruma 仍是动态库（recipe 未声明 static）。
- `php -v`、`php -m` 正常；openssl / curl / libxml / sqlite3 / zlib / sodium / zip
  都加载成功；HTTPS curl 请求成功（静态 libcurl + 静态 OpenSSL）。
- state.json 版本 5，`deps.*.build_type = static`，`default_static = true`。
- 不带 `--static` 再跑 install：UpToDate，不重编；`scheme` 输出带 `--static`。

补充验证（同一项目根）：
- `install --reset` 回到 shared，state 里 build_type 全部 shared，`default_static` 省略；
  ffi 恢复 shared standalone，重新出现 autoconf / ffi 两步。
- 再跑 `install --static --component 'ffi=mode:shared'`：走增量 Rebuild，不备份旧树；
  dep 前缀里的 `.so` 被清掉，openssl 只剩 `libssl.a` / `libcrypto.a`；PHP 重新静态链接。
- 直接 `install --static`（ffi 从 shared 变 fold）会因方案变化要求 `--reinstall`，
  这是既有的组件挂载方式变更规则，不是本次新增限制。

补充验证（新项目根 `/tmp/opencode/phprt-both-test`，全局 `dep_build_type = "static+shared"`）：
- 声明 `both = True` 的 openssl / libcurl / libxml2 / sqlite / libsodium / zlib
  一次构建同时产出 `.so` 和 `.a`；state 里 `build_type = static+shared`。
- libzip 没声明 `both`（CMake 的 `BUILD_SHARED_LIBS` 是单开关），构建层跑两遍：
  shared 变体后再跑 static 变体，前缀里同时有 `libzip.so` 和 `libzip.a`。
- 两种产物都在时，PHP 默认链接 `.so`（`ldd` 显示 libssl/libcurl/libxml2/... 来自
  `lib/phprt`）；要静态链接仍需 `--static`。

> 后续简化（同日）：去掉 recipe 的 `both` capability；`static+shared` 默认组合两份
> `on`，一次只能产一种库的 recipe 写 `separate_builds = True` 跑两遍。上面的“一次构建”
> 记录的是当时行为。

没测：
- nginx / FrankenPHP 产品。
- `shared+static`（方案里明确未实现）。
- 仅声明 shared 的依赖在 static 意向下的回退（单测覆盖，未跑真实构建）。

可能问题：
- PHP 的 libffi / oniguruma 仍是动态；要完全静态需要这两个 recipe 声明 static。
- `install --reset` 回退到 shared 会重编整棵树，未在本次验证中重跑。
- dep 自身的静态依赖链（如静态 libcurl 链接静态 openssl）没有用包装脚本；
  本次 libcurl 的 openssl 由它自己的 configure 处理，构建成功。
