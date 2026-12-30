def target(ctx):
    prepare = []
    if ctx["product_series"] == "8.6":
        # PHP 8.6 把 ext/json 全局错误码从 error_code 改为
        # error_details.code（新增 line / column 字段）；1.1.0 仍读旧字段，
        # 8.6 下改用新字段。
        prepare += [
            "grep -q 'phprt: php 8.6 error_details' php_json_post.c || sed -i -e 's/JSON_G(error_code)/JSON_G(error_details).code/g' -e '1i /* phprt: php 8.6 error_details */' php_json_post.c",
            # PHP 8.6 删除了 zval_dtor 宏；zval_ptr_dtor_nogc 是旧宏展开后的同一函数。
            "grep -q 'phprt: php 8.6 zval_ptr_dtor_nogc' php_json_post.c || sed -i 's|zval_dtor(arg);|zval_ptr_dtor_nogc(arg); /* phprt: php 8.6 zval_ptr_dtor_nogc */|' php_json_post.c",
        ]

    return component(
        modules = ["json_post"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-json-post"],
        ini = "20-json_post.ini",
        desc = "JSON 请求体 POST 解析扩展（注册 text/json 与 application/json，依赖内置 json）",
    )


TARGET = target
