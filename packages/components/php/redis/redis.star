def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["redis"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        # 默认沿用 redis 自带的序列化实现；lzf 压缩用扩展自带的 liblzf。
        # session / igbinary / msgpack 是可选集成：只有选中 feature 时才引入
        # 对应 PHP 组件并追加 configure，不能写死在基础 configure 里。
        features = {
            "lzf": feature(configure = ["--enable-redis-lzf"]),
            "session": feature(
                needs = [component("session")],
                configure = ["--enable-redis-session"],
                desc = "把 PHP session 保存到 Redis",
            ),
            "igbinary": feature(
                needs = [component("igbinary")],
                configure = ["--enable-redis-igbinary"],
                desc = "使用 igbinary 序列化",
            ),
            "msgpack": feature(
                needs = [component("msgpack")],
                configure = ["--enable-redis-msgpack"],
                desc = "使用 msgpack 序列化",
            ),
        },
        ignored = {
            "--enable-redis-lz4": "可选集成未开放：lz4 压缩后端",
            "--with-liblz4": "可选集成未开放：lz4 压缩后端",
            "--enable-redis-zstd": "缺依赖（未排期）：zstd",
            "--with-libzstd": "可选集成未开放：zstd 压缩后端",
            "--with-liblzf": "少用：扩展自带 liblzf，不需要系统库",
        },
        configure = [
            "--enable-redis",
            "--enable-redis-json",
        ],
        ini = "20-redis.ini",
        desc = "Redis 客户端扩展，支持 session 和 JSON 序列化",
    )


TARGET = target
