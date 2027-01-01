def target(ctx):
    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # Memcached 只使用 libevent 的事件循环，不需要 libevent 的 TLS 后端；
                # 关掉 openssl 后 libevent 不引入额外的运行库依赖。
                "--disable-openssl",
                "--disable-samples",
                "--disable-libevent-regress",
                "--disable-doxygen-doc",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libevent.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libevent.a"],
            },
        ),
        artifacts = ["include/event.h", "include/event2/event.h"],
        desc = "libevent 事件通知库，供 Memcached 使用",
    )


TARGET = target
