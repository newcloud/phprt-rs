LINES = {
    "0.10": {
        "product": ["1.29", "1.30", "1.31"],
        "luajit": ["2.1"],
        "lua-resty-core": ["0.1"],
        "lua-resty-lrucache": ["0.15"],
    },
}


def target(ctx):
    self = ctx["self"]

    return component(
        name = "lua-nginx-module",
        product = "nginx",
        source = "external",
        modes = ["static", "dynamic"],
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["luajit", "lua-resty-core", "lua-resty-lrucache"],
        # dynamic 模块直接调用 pcre2 的 DFA 接口，符号从 nginx 本体解析。
        # nginx 静态链 pcre2 时只抽入自己用到的对象，模块加载会缺
        # pcre2_dfa_match_8（lua-nginx-module issue #715 的结论：有 dynamic
        # 模块用到 PCRE 时，nginx 必须动态链接 PCRE）。static 模式编进本体，
        # 不需要这条约束。
        parent_forbid_static = {"dynamic": ["pcre2"]},
        env = {
            "LUAJIT_INC": "{dep:luajit}/include/luajit-2.1",
            "LUAJIT_LIB": "{dep:luajit}/lib",
        },
        desc = "OpenResty lua-nginx-module，支持 static 与 dynamic；依赖 LuaJIT",
    )


TARGET = target
