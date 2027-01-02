def target(ctx):
    # LuaJIT 默认 package.path 指向它自己的 opt 前缀；产品树里的 share/lua/5.1 要能
    # 默认被 require 到。nginx 运行时安装目录是 cycle->prefix（--prefix={tree} 写入，
    # 跟 -p 走），在主 VM 初始化时把 <prefix>/share/lua/5.1/?.lua 插到 package.path
    # 最前面。只改这一处；父 VM 的子 state 会继承 package.path。
    lua_util_patch = 'grep -q \'phprt: lua-resty-core 路径\' src/ngx_http_lua_util.c || perl -0pi -e \'s|(    \\x7d else \\x7b\\n)(#ifdef LUA_DEFAULT_PATH)|$1        /* phprt: lua-resty-core 路径：nginx 安装目录下的 share/lua/5.1 */\\n        \\x7b\\n            size_t plen = cycle->prefix.len;\\n            /* 去掉 prefix 末尾斜杠 */\\n            while (plen > 0 && cycle->prefix.data[plen - 1] == 47) \\x7b\\n                plen--;\\n            \\x7d\\n            lua_pushlstring(L, (char *) cycle->prefix.data, plen);\\n            lua_pushliteral(L, \\"/share/lua/5.1/?.lua;\\");\\n            lua_getfield(L, -3, \\"path\\");\\n            lua_concat(L, 3);\\n            lua_setfield(L, -2, \\"path\\");\\n        \\x7d\\n\\n$2|\' src/ngx_http_lua_util.c'
    return component(
        modes = ["static", "dynamic"],
        artifacts = ["modules/ngx_http_lua_module.so"],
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
        prepare = [lua_util_patch],
        desc = "OpenResty lua-nginx-module，支持 static 与 dynamic；依赖 LuaJIT",
    )


TARGET = target
