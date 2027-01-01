# Kafka 4.4 产品 profile。
#
# Kafka 只安装官方二进制发行包，不编译，也不把 Java 写成构建期工具。
# 运行时的 Java 由使用者或启动环境提供，安装和 verify 都不调用 java。

PROFILE = product_profile(
    tools = [
        "sh",
    ],
    verify = [
        "sh", "-c",
        "test -x {tree}/bin/kafka-server-start.sh && test -x {tree}/bin/kafka-storage.sh && test -d {tree}/libs",
    ],
    entry = "",
    audit = "none",
)
