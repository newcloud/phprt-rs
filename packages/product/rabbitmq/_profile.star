# RabbitMQ 4.4 产品 profile。
#
# RabbitMQ 只安装官方通用 Unix 二进制发行包，不编译，也不把 Erlang/OTP 写成
# 构建期工具。运行时的 Erlang 由使用者或启动环境提供，安装和 verify 都不调用 erl。

PROFILE = product_profile(
    tools = [
        "sh",
    ],
    verify = [
        "sh", "-c",
        "test -x {tree}/sbin/rabbitmq-server && test -x {tree}/sbin/rabbitmqctl && test -x {tree}/sbin/rabbitmq-plugins && test -d {tree}/plugins && test -f {tree}/plugins/rabbit_common-*/ebin/rabbit_common.app",
    ],
    entry = "",
    audit = "none",
)
