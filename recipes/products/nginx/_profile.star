# nginx 各系列共用的产品 profile。
# 组件模块折叠进 nginx 的 ./configure：static 用 --add-module，dynamic 用
# --add-dynamic-module。命名跟 nginx 上游一致（static / dynamic module），
# 也与 --static 的折叠语义对齐。

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("perl", min = "5.20"),
        tool("patchelf", min = "0.13"),
        "sh",
    ],
    modes = {
        "static": mode(
            strategy = "fold",
            configure = ["--add-module={component_source}"],
        ),
        "dynamic": mode(
            strategy = "fold",
            configure = ["--add-dynamic-module={component_source}"],
            artifacts = ["modules/*.so"],
        ),
    },
    defaults = {"bundled": "static", "external": "dynamic"},
    runtime = runtime(
        lib_dir = "lib/phprt",
        rpath = {
            "sbin/nginx": "$ORIGIN/../lib/phprt",
            "modules/*.so": "$ORIGIN/../lib/phprt",
        },
    ),
    verify = ["{tree}/sbin/nginx", "-V"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
