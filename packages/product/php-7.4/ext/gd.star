def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["gd"],
        modes = ["static", "shared"],
        needs = ["libpng"],
        tools = [tool("autoconf", min = "2.68")],
        # jpeg / libtiff 由 format feature 条件引入；这里只打开依赖 feature 的转发。
        dep_configure = {"jpeg": [], "libtiff": []},
        features = {
            "jpeg": feature(
                needs = ["jpeg"],
                configure = ["--with-jpeg"],
            ),
            "webp": feature(
                needs = ["webp"],
                configure = ["--with-webp"],
            ),
            "freetype": feature(
                needs = ["freetype"],
                configure = ["--with-freetype"],
            ),
            "avif": feature(
                needs = ["aom", "avif"],
                configure = ["--with-avif"],
                requires = {"product": ["8.1", "8.2", "8.3", "8.4", "8.5", "8.6"]},
            ),
            # 下面四个开关是 PHP 8.6 新增的（8.5 的 gd config.m4 里没有）。
            "tiff": feature(
                needs = ["libtiff"],
                configure = ["--with-tiff"],
                requires = {"product": ["8.6"]},
            ),
            "heif": feature(
                needs = ["libheif"],
                configure = ["--with-heif"],
                requires = {"product": ["8.6"]},
            ),
            "imagequant": feature(
                needs = ["libimagequant"],
                configure = ["--with-imagequant"],
                requires = {"product": ["8.6"]},
            ),
            "uhdr": feature(
                needs = ["libultrahdr"],
                configure = ["--with-uhdr"],
                requires = {"product": ["8.6"]},
            ),
        },
        ignored = {
            "--with-external-gd": "少用：改用系统 libgd，版本和功能不可控",
            "--with-xpm": "少用：XPM 是旧 X11 图标格式，需要额外 libXpm",
            "--enable-gd-jis-conv": "少用：只影响 JIS 日文字体映射",
        },
        configure = ["--enable-gd"],
        source_path = "ext/gd",
        ini = "20-gd.ini",
        desc = "PHP gd 扩展；PNG 固定由 libpng 提供，JPEG/WebP/AVIF/FreeType 可选，PHP 8.6 起可选 TIFF/HEIF/ImageQuant/UltraHDR",
    )


TARGET = target
