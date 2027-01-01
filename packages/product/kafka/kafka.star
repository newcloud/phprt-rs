# Kafka 4.4 服务端，直接安装 Apache 官方二进制发行包。
#
# 不编译源码，不需要 Gradle / Maven / Scala 构建工具；recipe 只做解压后的
# 整体复制。运行阶段需要 Java，但 Java 不属于构建期工具，recipe 不声明
# java，也不在安装校验里调用它。
#
# 官方包解压后顶层只有一个目录，phprt 会把它去掉，所以源码工作目录就是
# 发行包根目录；复制全部顶层条目，保留 bin/config/libs/licenses 的原样布局。

KAFKA_INSTALL = """set -eu
prefix="$1"
mkdir -p "$prefix"
cp -a . "$prefix"/
"""


def target(ctx):
    return product(
        build = script(
            configure = ["sh", "-c", KAFKA_INSTALL, "kafka-install", "{prefix}"],
        ),
        artifacts = [
            "bin/kafka-server-start.sh",
            "bin/kafka-storage.sh",
            "config/server.properties",
            "libs/kafka_*.jar",
        ],
        profile = PROFILE,
        desc = "Kafka " + ctx["product_series"] + " 服务端（官方二进制发行包）",
    )


TARGET = target
