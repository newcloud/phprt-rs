一次性记录，不作实施依据；现行行为见 `docs/manual/NGINX.md` 第 4 节，
方案见 `docs/plan/NGINX-MODULES.md`。

# ngx-geoip2 3.4 接入

`tests/ci/history/20261227-1949-nginx-geoip2/test.sh` 在临时根里跑完整个流程并通过
（`ALL PASS`）：

- plan：nginx `1.29` / `1.30` / `1.31` 都解析出 `component:ngx-geoip2` 和
  `dep:libmaxminddb 1.14.1`。
- dynamic 安装（`install nginx@1.31 --component ngx-geoip2 --offline`）：
  `nginx -V` 有 `--add-dynamic-module=.../ngx-geoip2/3.4`；
  `modules/ngx_http_geoip2_module.so` 存在；`ldd` 无 `not found`，
  `libmaxminddb` 解析到树内 `lib/phprt`，rpath 是 `$ORIGIN/../lib/phprt`。
- dynamic 运行期烟测：`load_module` + `geoip2 <fixture>.mmdb`（字段 `ip`，
  `default=none source=$arg_ip`）；`?ip=1.1.1.1` 返回 `1.1.1.1`，
  `?ip=203.0.113.1` 返回 `none`。
- 切 static（`add nginx@1.31 'ngx-geoip2=mode:static' --force`）：
  `nginx -V` 有 `--add-module=.../ngx-geoip2/3.4`，`sbin/nginx` 的 `ldd` 有
  `libmaxminddb` 并解析到树内；不写 `load_module` 的配置同样烟测通过。

测试数据库用 `downloads/maxminddb-fixtures/MaxMind-DB-test-ipv4-24.mmdb`
（字段只有 `ip`，不是生产用的 GeoLite2 库）。

## 未测项

- 1.29 / 1.30 只跑了 `plan`，没有真实编译。
- 没有测试 `geoip2_proxy` / `geoip2_proxy_recursive` 和 `auto_reload`。
- 没有测 stream 模块（nginx 未启用 `--with-stream`，上游不编译它）。

## 发现的问题

- 在同一个安装树里把 ngx-geoip2 从 dynamic 切到 static 后，旧产物
  `modules/ngx_http_geoip2_module.so` 仍留在 `modules/` 下，没有被清掉
  （`nginx -V` 已经变成 `--add-module`）。全新 static 安装不受影响；
  这是 fold 组件切换 mode 时通用的产物清理问题，本次没有改。
