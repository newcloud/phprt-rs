def target(ctx):
    # 纯 Lua 库：装进自己的前缀；产品安装阶段由 runtime_dirs 复制到产品树的
    # share/lua/5.1，nginx 的默认 package.path 指向那里（lua-nginx-module 的
    # ngx_http_lua_util.c 在初始化 Lua VM 时按 nginx 安装目录拼路径）。
    return dep(
        needs = ["luajit"],
        build = script(
            make = [
                "make install PREFIX={prefix} LUA_LIB_DIR={prefix}/share/lua/5.1",
            ],
        ),
        artifacts = ["share/lua/5.1"],
        runtime_dirs = ["share/lua/5.1"],
        desc = "lua-resty-core，lua-nginx-module v0.10.16+ 的必需依赖",
    )


TARGET = target
