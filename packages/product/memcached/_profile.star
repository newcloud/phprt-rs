# Memcached 各系列共用的产品 profile。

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
    verify = ["{tree}/bin/memcached", "-V"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
