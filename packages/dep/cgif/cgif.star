def target(ctx):
    self = ctx["self"]

    return dep(
        tools = ["meson", "ninja", "python3"],
        needs = [],
        build = meson(
            build_dir = "{build}/meson-build-{variant}",
            configure = [
                "-Dexamples=false",
                "-Dtests=false",
            ],
            shared = {
                "on": ["--default-library=shared"],
                "artifacts": ["lib/libcgif.so"],
            },
            static = {
                "on": ["--default-library=static"],
                "artifacts": ["lib/libcgif.a"],
            },
        ),
        artifacts = ["lib/pkgconfig/cgif.pc"],
        desc = "cgif GIF 编码库，供 libvips 的 gifsave 使用",
    )


TARGET = target
