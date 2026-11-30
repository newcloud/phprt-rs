LINES = {
    "1.0": {
        "product": ["1.29", "1.30", "1.31"],
        "brotli": ["1.2"],
    },
}


def target(ctx):
    self = ctx["self"]

    # v1.0.0rc 的 config 只认源码树里的 deps/brotli/c，不读 BROTLI_INC /
    # BROTLI_LIB；用已装好的 brotli 前缀建出 include 目录，让上游检查通过。
    # 链接参数仍是 config 里的 -lbrotlienc，LIBRARY_PATH 指向同一个前缀。
    prepare = [
        "mkdir -p deps/brotli/c",
        "ln -sfn {dep:brotli}/include deps/brotli/c/include",
    ]

    return component(
        name = "ngx-brotli",
        product = "nginx",
        source = "external",
        modes = ["builtin", "dynamic"],
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["brotli"],
        prepare = prepare,
        env = {
            "LIBRARY_PATH": "{dep:brotli}/lib",
        },
        desc = "ngx_brotli：ngx_http_brotli_filter_module 与 ngx_http_brotli_static_module",
    )


TARGET = target
