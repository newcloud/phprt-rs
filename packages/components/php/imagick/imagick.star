def target(ctx):
    self = ctx["self"]

    # 上游 imagemagick.m4 直接把 PKG_CONFIG_PATH 覆盖成 ImageMagick 自己的目录，
    # static in-tree configure 会连带影响后面的扩展（如 mbstring 找不到 oniguruma）；
    # 改成把 ImageMagick 路径追加到现有搜索路径前面。
    prepare = [
        "sed -i 's|^  export PKG_CONFIG_PATH=.*|  export PKG_CONFIG_PATH=\"$PKG_CONFIG_PATH:$IM_IMAGEMAGICK_PREFIX/$PHP_LIBDIR/pkgconfig\"|' imagemagick.m4",
        # ImageMagick 的 .la 依赖里只有 -lwebp；webp 1.6 的静态 libwebp.a 还需要 libsharpyuv。
        "grep -q sharpyuv config.m4 || sed -i 's|PHP_EVAL_LIBLINE($IM_IMAGEMAGICK_LIBS, IMAGICK_SHARED_LIBADD)|PHP_EVAL_LIBLINE($IM_IMAGEMAGICK_LIBS, IMAGICK_SHARED_LIBADD)\\n  PHP_EVAL_LIBLINE([-lsharpyuv], IMAGICK_SHARED_LIBADD)|' config.m4",
    ]

    return component(
        modules = ["imagick"],
        modes = ["static", "shared"],
        needs = ["imagemagick"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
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
