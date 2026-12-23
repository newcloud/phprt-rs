def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["memcached"],
        modes = ["static", "shared"],
        needs = ["libmemcached", "zlib"],
        tools = [tool("autoconf", min = "2.68")],
        # 和 redis 一样：session / igbinary / msgpack 是可选集成，只在选中
        # feature 时引入组件和 configure。
        features = {
            "session": feature(
                needs = [component("session")],
                configure = ["--enable-memcached-session"],
                desc = "把 PHP session 保存到 Memcached",
            ),
            "igbinary": feature(
                needs = [component("igbinary")],
                configure = ["--enable-memcached-igbinary"],
                desc = "使用 igbinary 序列化",
            ),
            "msgpack": feature(
                needs = [component("msgpack")],
                configure = ["--enable-memcached-msgpack"],
                desc = "使用 msgpack 序列化",
            ),
        },
        ignored = {
            "--enable-memcached-protocol": "少用：libmemcached 的二进制协议服务端支持，PHP 扩展用不到",
            "--with-system-fastlz": "少用：扩展自带 FastLZ，不需要系统库",
            "--with-zstd": "缺依赖（未排期）：zstd",
            "--enable-debug": "调试用途：输出 libmemcached 调试信息",
        },
        # libmemcached 是 C++ 库，静态链接需要 libstdc++；PHP 的 PHP_ADD_LIBRARY
        # 会把 -lmemcached 等前置到 LIBS，所以预先把 -lstdc++ 放在 LIBS 末尾。
        env = {"LIBS": "-lstdc++"},
        configure = [
            "--enable-memcached",
            "--with-libmemcached-dir={dep:libmemcached}",
            "--with-zlib-dir={dep:zlib}",
            "--disable-memcached-sasl",
            "--enable-memcached-json",
        ],
        ini = "20-memcached.ini",
        desc = "Memcached 客户端扩展，支持 session 和 JSON 序列化",
    )


TARGET = target
