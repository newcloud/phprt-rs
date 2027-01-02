def target(ctx):
    # 纯 Lua 库：装进自己的前缀；产品安装阶段由 runtime_dirs 复制到产品树的
    # share/lua/5.1，nginx 的默认 package.path 指向那里。
    return dep(
        needs = ["luajit"],
        build = script(
            make = [
                "make install PREFIX={prefix} LUA_LIB_DIR={prefix}/share/lua/5.1",
            ],
        ),
        artifacts = ["share/lua/5.1"],
        runtime_dirs = ["share/lua/5.1"],
        desc = "lua-resty-lrucache，lua-resty-core 的运行时依赖",
    )


TARGET = target
