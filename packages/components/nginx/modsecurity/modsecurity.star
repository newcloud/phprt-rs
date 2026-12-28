def target(ctx):
    # 连接器 config 认 MODSECURITY_INC / MODSECURITY_LIB 环境变量；不设的话会去
    # 系统路径找 libmodsecurity。NGX_IGNORE_RPATH=YES 阻止 config 把 dep 的绝对
    # 路径写进模块 rpath，rpath 由 phprt 统一写成 $ORIGIN/../lib/phprt。
    # dep_configure 空列表：允许 --component 'modsecurity=dep:libmodsecurity[...]'
    # 把 libmodsecurity 的 feature 转发过来。
    return component(
        modes = ["static", "dynamic"],
        artifacts = ["modules/ngx_http_modsecurity_module.so"],
        needs = ["libmodsecurity"],
        env = {
            "MODSECURITY_INC": "{dep:libmodsecurity}/include",
            "MODSECURITY_LIB": "{dep:libmodsecurity}/lib",
            "NGX_IGNORE_RPATH": "YES",
        },
        dep_configure = {"libmodsecurity": []},
        desc = "ModSecurity v3 nginx 连接器（ngx_http_modsecurity_module）",
    )


TARGET = target
