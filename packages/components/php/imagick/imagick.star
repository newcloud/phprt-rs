def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["imagick"],
        modes = ["shared"],
        needs = ["imagemagick"],
        tools = [tool("autoconf", min = "2.68")],
        # ImageMagick 关掉了 OpenMP，这里也不链接 libgomp；把上游的
        # omp_pause_resource_all 探测固定为 no，避免链接不存在的符号。
        configure = [
            "ac_cv_func_omp_pause_resource_all=no",
            "--with-imagick={dep:imagemagick}",
        ],
        ini = "20-imagick.ini",
        desc = "ImageMagick 绑定扩展，依赖树内 ImageMagick",
    )


TARGET = target
