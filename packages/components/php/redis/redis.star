def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["redis"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        # 默认沿用 redis 自带的序列化实现；lzf 压缩用扩展自带的 liblzf。
        features = {
            "lzf": feature(configure = ["--enable-redis-lzf"]),
        },
        ignored = {
            "--enable-redis-igbinary": "少用：需要 igbinary 扩展；序列化用 redis 自带实现",
            "--enable-redis-msgpack": "少用：需要 msgpack 扩展；序列化用 redis 自带实现",
            "--enable-redis-lz4": "缺依赖（未排期）：liblz4",
            "--with-liblz4": "缺依赖（未排期）：liblz4",
            "--enable-redis-zstd": "缺依赖（未排期）：zstd",
            "--with-libzstd": "缺依赖（未排期）：zstd",
            "--with-liblzf": "少用：扩展自带 liblzf，不需要系统库",
        },
        configure = [
            "--enable-redis",
            "--enable-redis-session",
            "--enable-redis-json",
        ],
        ini = "20-redis.ini",
        desc = "Redis 客户端扩展，支持 session 和 JSON 序列化",
    )


TARGET = target
