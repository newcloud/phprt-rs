# 使用边界与常见坑

- **数据库放安装树外面**。安装树（`.phprt/nginx-1.31.11/` 或 `phprt build`
  产出的镜像里的 `/opt/nginx-*/`）在升级、重装时会被替换，`.mmdb` 要放
  `/var/lib/GeoIP/` 这类独立目录。
- **stream 模块**。上游源码带 `ngx_stream_geoip2_module`，但只有 nginx 启用
  `--with-stream` 时才会编译；产品默认没开，所以 `modules/` 下只有 http 模块。
  要 stream 版本需要另给 nginx 加 stream 编译模块。
- **查不到时的值**。`default=<值>` 决定查不到（库外 IP、内网、无效国家码）时
  变量是什么。白名单写法要确认 `default=` 的值会命中"拒绝"，别把库外 IP 放进来。
- **CDN / 代理后面的真实 IP**。`$remote_addr` 是代理 IP，要加 `geoip2_proxy`
  / `geoip2_proxy_recursive`；写了 `source=$变量` 的变量不受这两条影响。
- **自动重载**。`auto_reload 5m` 默认关闭；开启后 nginx 按 mtime 检查，文件变了
  就重载，不用 `nginx -s reload`。
- **字段路径别猜**。不同来源的 `.mmdb` 路径不同，用 `mmdblookup` 查（见
  `fields.md`）。
- **GeoLite2 授权**。免费库需要 MaxMind 账号和 License Key，下载包带授权要求，
  使用时要按 MaxMind 的许可署名；商用精度需求要买 GeoIP2。
- **phprt 的边界**。它只把模块编进安装树；数据库、`nginx.conf` 指令、数据更新
  调度都由使用者维护，见 `update-db.sh` 模板。
