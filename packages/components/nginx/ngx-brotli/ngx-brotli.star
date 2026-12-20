def target(ctx):
    # v1.0.0rc 的 config 只认源码树里的 deps/brotli/c，不读 BROTLI_INC /
    # BROTLI_LIB；用已装好的 brotli 前缀建出 include 目录，让上游检查通过。
    # 链接参数仍是 config 里的 -lbrotlienc，LIBRARY_PATH 指向同一个前缀。
    prepare = [
        "mkdir -p deps/brotli/c",
        "ln -sfn {dep:libbrotli}/include deps/brotli/c/include",
    ]

    return component(
        modes = ["static", "dynamic"],
        artifacts = [
            "modules/ngx_http_brotli_filter_module.so",
            "modules/ngx_http_brotli_static_module.so",
        ],
        needs = ["libbrotli"],
        prepare = prepare,
        env = {
            "LIBRARY_PATH": "{dep:libbrotli}/lib",
        },
        desc = "ngx_brotli：ngx_http_brotli_filter_module 与 ngx_http_brotli_static_module",
    )


TARGET = target
