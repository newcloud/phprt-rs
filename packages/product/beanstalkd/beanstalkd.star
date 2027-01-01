# Beanstalkd 工作队列服务，1.13。
#
# 上游只有简单 Makefile，不需要 configure。USE_SYSTEMD=no 固定关闭
# systemd socket 激活，避免 Makefile 自动探测宿主 libsystemd 并链进去。
#
# 1.13 的 Makefile 无条件加 `-Wall -Werror -Wformat=2`，在 GCC 15 下会因
# 两处上游代码告警（tube.c 的 strncpy 截断、main.c 的旧式信号处理函数声明）
# 编译失败。用 CC 追加对应告警的 -Wno-error，只把它们降回警告，不开 -w。

BEANSTALKD_BUILD = """set -eu
prefix="$1"
cc="$CC -Wno-error=incompatible-pointer-types -Wno-error=stringop-truncation"
make USE_SYSTEMD=no CC="$cc"
make USE_SYSTEMD=no CC="$cc" PREFIX="$prefix" install
"""


def target(ctx):
    return product(
        build = script(
            configure = ["sh", "-c", BEANSTALKD_BUILD, "beanstalkd-build", "{prefix}"],
        ),
        artifacts = ["bin/beanstalkd"],
        profile = PROFILE,
        desc = "Beanstalkd " + ctx["product_series"] + " 工作队列服务",
    )


TARGET = target
