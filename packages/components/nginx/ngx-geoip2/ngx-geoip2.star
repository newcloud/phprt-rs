def target(ctx):
    # 上游 config 用 auto/feature 检查 -lmaxminddb，不读 pkg-config；靠
    # CPATH / LIBRARY_PATH 把 dep 的头文件和库目录喂给编译和链接测试。
    # 不追加 --with-cc-opt：产品已用该单值选项写自己的 -I/-L，后写的会覆盖。
    # nginx 没启用 stream 时上游不生成 ngx_stream_geoip2_module.so。
    return component(
        modes = ["static", "dynamic"],
        artifacts = ["modules/ngx_http_geoip2_module.so"],
        needs = ["libmaxminddb"],
        env = {
            "CPATH": "{dep:libmaxminddb}/include",
            "LIBRARY_PATH": "{dep:libmaxminddb}/lib",
        },
        desc = "ngx_http_geoip2_module：MaxMind GeoIP2 / GeoLite2 数据库查询",
    )


TARGET = target
