def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # libvips 只用双精度 fftw3（meson.build 查 pkg-config fftw3）。
                "--disable-fortran",
                "--disable-doc",
                "--enable-threads",
            ],
            shared = {
                "on": ["--enable-shared"],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libfftw3.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libfftw3.a"],
            },
        ),
        artifacts = ["lib/pkgconfig/fftw3.pc"],
        desc = "FFTW 3 双精度快速傅里叶变换库，供 libvips 频域运算使用",
    )


TARGET = target
