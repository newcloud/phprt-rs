2026-12-23 PECL http / raphf ZTS 最小安装验证

范围：
- PHP 7.4：`raphf`；PHP 8.0～8.6：`http`（自动带入 `raphf`）；
- 每个系列以 `--thread-safety zts --disable-default-component all --component '<comp>'`
  最小安装，shared 与 `--static` 各一次；
- PHP 测试脚本 `smoke.php` 覆盖：`raphf` 扩展与 `raphf\stat_persistent_handles()` /
  `clean_persistent_handles()`；`http` 扩展、`http\Url` / `QueryString` / `Message`、
  `Deflate` / `Inflate` 往返、`http\Client('curl')` 访问本地 PHP 内置服务器并校验响应；
- 检查 `php -v` 含 `ZTS`、`php -i` 的 `Thread Safety => enabled`、state 的
  `thread_safety=zts`、shared ini 顺序、static 无 ini 与 `ldd`。

验证结果：
- `test.sh` 完整矩阵 `ZTS ALL PASS`：
  - PHP 7.4：`raphf` shared / `--static` 通过；
  - PHP 8.0～8.6：`http`（自动带入 `raphf`）shared / `--static` 通过；
  - 每个系列 state 只含显式组件，`scheme` 包含 `--thread-safety zts`，不把隐式
    `raphf` 写成显式组件；
  - PHP 烟测在每系列 shared / static 下均通过；
- PHP 8.0 测试先暴露了一个 libcurl 7.88 构建问题：GCC 15 / gnu17 下旧 configure
  的 IPv6 探测因 `main()` 无返回类型编译失败，误判不支持 IPv6；没有 IPv6 时
  libcurl 拒绝 `CURLOPT_ADDRESS_SCOPE`，pecl_http 4.3.1 默认 `address_scope` 选项让
  每次 `http\Client::enqueue()` 失败。已在 `packages/dep/libcurl/libcurl.star` 对
  7.88 线显式加 `--enable-ipv6`；8.23 探测正常，不强制。修复后 8.0 ZTS
  shared / static 通过，完整 ZTS 矩阵再次 `ZTS ALL PASS`；
- PHP 7.4 的 `php -v` 输出 `( ZTS )`（带空格），脚本用 `grep ZTS` 兼容；`php -i`
  输出在 `pipefail` 下先保存变量再匹配，避免 grep -q 提前关闭管道触发 SIGPIPE；
- `test-zts-embed.sh` 在 `php-zts-embed@8.6` 上做最小 shared / `--static` 安装
  （`--disable-default-component all --component http`）并运行同一 `smoke.php`：
  `ZTS EMBED ALL PASS`，确认 `myphp-zts-8.6` 为 ZTS、`lib/libphp.so` 存在、普通/静态
  烟测及 ini 规则通过；
- 同一 `smoke.php` 也已在非 ZTS 8.5 shared / static 手工运行通过；
- 默认版本（非 ZTS）矩阵与 8.6 重新解压验证记录见
  `tests/ci/history/20261223-1509-ext-http-raphf/note.md`。

没测：
- 未测试 ZTS 下的可选库（libevent / idn2 / icu / idn / idnkit）及 PHP shared
  `iconv` / `hash` 组合。
