def target(ctx):
    # coraza-nginx 的 config 没有 CORAZA_INC / MODSECURITY_INC 一类环境变量；
    # 用 CPATH 把 libcoraza 的头文件路径喂给 auto/feature 探测和后续模块编译。
    # 不追加 --with-cc-opt：nginx 产品已经用这个单值选项写自己的 -I。
    #
    # coraza.h 的 cgo static 回调 shim 在 nginx 的 -Werror 下会触发
    # -Wunused-function；上游 README 要求在 configure 的 cc-opt 里加
    # -Wno-unused-function。这里改 connector 的 config：同时追加到 CFLAGS
    #（模块编译）和 CC_TEST_FLAGS（auto/feature 的头文件探测）。
    #
    # 连接器不链接 libcoraza：worker 在 init_process 里 dlopen("libcoraza.so")。
    # libcoraza 只声明 shared 变体，因此即使 nginx 以 --static 编入 Coraza 模块，
    # libcoraza.so 仍会被构建并复制到安装树。
    return component(
        modes = ["static", "dynamic"],
        artifacts = ["modules/ngx_http_coraza_module.so"],
        needs = ["libcoraza"],
        env = {
            "CPATH": "{dep:libcoraza}/include",
        },
        prepare = [
            ("grep -q 'NGX_CORAZA_WNO_UNUSED' config || "
             + "(sed -i '1i CFLAGS=\"$CFLAGS -Wno-unused-function -DNGX_CORAZA_WNO_UNUSED\"' config && "
             + "sed -i '1i CC_TEST_FLAGS=\"$CC_TEST_FLAGS -Wno-unused-function\"' config)"),
        ],
        desc = "coraza-nginx：OWASP Coraza WAF 的 nginx 连接器（运行期 dlopen libcoraza.so）",
    )


TARGET = target
