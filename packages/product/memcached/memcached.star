# Memcached 1.6 服务端，源码构建。
#
# 只构建服务端本体：libevent 由 phprt 的 libevent 依赖提供，关闭文档生成；
# TLS、SASL、seccomp、proxy 等可选/实验开关不启用。extstore 保持上游默认开启。

def target(ctx):
    return product(
        needs = ["libevent"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--with-libevent={dep:libevent}",
                "--disable-docs",
            ],
        ),
        artifacts = ["bin/memcached"],
        profile = PROFILE,
        desc = "Memcached " + ctx["product_series"] + " 内存缓存服务",
    )


TARGET = target
