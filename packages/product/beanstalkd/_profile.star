# beanstalkd 各系列共用的产品 profile。

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "sh",
    ],
    runtime = runtime(
        lib_dir = "lib/phprt",
    ),
    verify = ["{tree}/bin/beanstalkd", "-v"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
