# RabbitMQ 4.4 服务端，直接安装官方通用 Unix 二进制发行包。
#
# 不编译源码，不打包 Erlang/OTP；recipe 只做解压后的整体复制。运行阶段需要宿主
# 提供 Erlang/OTP 27.0～29.x，但 Erlang 不属于构建期工具，recipe 不声明 erl，
# 也不在安装校验里调用它。
#
# 官方包解压后顶层只有一个 rabbitmq_server-4.4.2/ 目录，phprt 会把它去掉，
# 所以源码工作目录就是发行包根目录；复制全部顶层条目，保留 sbin/plugins/etc
# 等原样布局。

RABBITMQ_INSTALL = """set -eu
prefix="$1"
mkdir -p "$prefix"
cp -a . "$prefix"/
"""


def target(ctx):
    return product(
        build = script(
            configure = ["sh", "-c", RABBITMQ_INSTALL, "rabbitmq-install", "{prefix}"],
        ),
        artifacts = [
            "sbin/rabbitmq-server",
            "sbin/rabbitmqctl",
            "sbin/rabbitmq-plugins",
            "plugins/rabbit_common-*/ebin/rabbit_common.app",
        ],
        profile = PROFILE,
        desc = "RabbitMQ " + ctx["product_series"] + " 服务端（官方通用 Unix 二进制包）",
    )


TARGET = target
