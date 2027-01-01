# Redis 各系列共用的产品 profile。
#
# Redis 自己用 src/Makefile 构建：不读 configure，链接参数直接使用环境里的
# LDFLAGS（phprt 已把依赖 -L 和构建期 rpath 注入进去）。产品自身只安装 bin/
# 下的二进制，不产出共享库或配置目录；依赖库复制到 lib/phprt。

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("pkg-config", min = "0.29"),
        "sh",
    ],
    runtime = runtime(
        lib_dir = "lib/phprt",
    ),
    verify = ["{tree}/bin/redis-server", "--version"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
