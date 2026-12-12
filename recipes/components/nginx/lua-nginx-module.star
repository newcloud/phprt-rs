LINES = {
    "0.10": {
        "product": ["1.29", "1.30", "1.31"],
        "luajit": ["2.1"],
        # resty.core 在运行期用相等判断校验 ngx_lua 版本：lua-resty-core 0.1.32
        # 只接受 lua-nginx-module 0.10.29。两条线一起升，不要只动一边。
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
        constraints = [
            conflicts(
                id = "pcre2-dynamic-module",
                when = {"mode": "dynamic"},
                fact = {"unit": "parent", "dep": "pcre2", "variant": "static"},
                reason = "Nginx 使用 --static 时会将 PCRE2 静态链接到主程序，可能导致动态 lua_nginx_module 缺少所需符号。请移除 --static，或单独将 PCRE2 配置为 shared。",
            ),
        ],
        env = {
            "LUAJIT_INC": "{dep:luajit}/include/luajit-2.1",
            "LUAJIT_LIB": "{dep:luajit}/lib",
        },
        desc = "OpenResty lua-nginx-module，支持 static 与 dynamic；依赖 LuaJIT",
    )


TARGET = target
