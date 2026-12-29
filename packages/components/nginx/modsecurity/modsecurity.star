def target(ctx):
    # 连接器 config 认 MODSECURITY_INC / MODSECURITY_LIB 环境变量；不设的话会去
    # 系统路径找 libmodsecurity。NGX_IGNORE_RPATH=YES 阻止 config 把 dep 的绝对
    # 路径写进模块 rpath，rpath 由 phprt 统一写成 $ORIGIN/../lib/phprt。
    # dep_configure 空列表：允许 --component 'modsecurity=dep:libmodsecurity[...]'
    # 把 libmodsecurity 的 feature 转发过来。
    #
    # static 模式（--add-module）下 libmodsecurity 是 C++ 静态库，连接器的
    # configure 探测和最终链接只写了 -lmodsecurity：需要补上 C++ 运行时和
    # libmodsecurity.pc 的 Libs.private（随启用的 feature 变化：yajl / pcre2 /
    # curl / xml2 / lmdb / maxminddb / ssdeep 及传递依赖）以及这些库的 -L 路径
    # （构建环境 LDFLAGS 含全部 dep 前缀的 -L）。只在 ngx_module_link=ADDON
    #（静态编进本体）时补，dynamic 模块不引入多余依赖。
    # needs 里显式写 yajl：YAJL_LIB 的 {dep:yajl} 占位符要求它在本节点依赖里。
    return component(
        modes = ["static", "dynamic"],
        artifacts = ["modules/ngx_http_modsecurity_module.so"],
        needs = ["libmodsecurity", "yajl"],
        env = {
            "MODSECURITY_INC": "{dep:libmodsecurity}/include",
            "MODSECURITY_LIB": "{dep:libmodsecurity}/lib",
            "YAJL_LIB": "{dep:yajl}/lib",
            "NGX_IGNORE_RPATH": "YES",
        },
        prepare = [
            "if grep -q 'pkg-config --static --libs modsecurity' config; then :; else sed -i '/^    \\. auto\\/feature$/i\\    if [ \"$ngx_module_link\" = \"ADDON\" ]; then ngx_feature_libs=\"$ngx_feature_libs $LDFLAGS -lstdc++ -lpcre2-8 -lm $(pkg-config --static --libs modsecurity)\"; fi' config; fi; grep -q 'pkg-config --static --libs modsecurity' config",
        ],
        dep_configure = {"libmodsecurity": []},
        desc = "ModSecurity v3 nginx 连接器（ngx_http_modsecurity_module）",
    )


TARGET = target
