# libvips 8.19：图像处理库，供 PHP FFI 在运行时 dlopen（--runtime-lib / --type=runtime-lib）。
#
# - 上游只有 Meson（meson.build 第 1 行 project('vips', 'c', 'cpp')）；libvips 本体有
#   .cpp 源文件（libvips/resample/*.cpp 等），即使关掉 C++ 绑定也要 C++ 编译器，
#   default_options 要求 cpp_std=c++14，GCC 5 / Clang 3.4 起支持。
# - 必需依赖只有 glib-2.0 / gio-2.0 / gobject-2.0 / expat（meson.build 第 70–74 行）；
#   gmodule-no-export-2.0 只在 modules 开启时需要（第 73 行），这里关掉 modules，
#   heif / magick 等可选库直接链进 libvips.so，不做成可加载模块。
# - 外部库每个一个 feature，对应 meson 选项（-D<名>=enabled / disabled），不靠自动
#   探测宿主库。默认集合在 Platform Bundle 的 [dep_options.libvips]，和 Fedora 43
#   vips.spec 的 BuildRequires 一致（spec 只关 pdfium，其余选项 auto）。
#   - uhdr 要 jpeg、cgif 要 imagequant 一起开，单独开时上游不报错也不生效；用 constraints 检查。
#   - png 用 libpng；spng 只在 libpng 没找到时才查（第 343～370 行），固定关掉。
# - Fedora 开但这里不做的（科学 / 医学格式、PDF / SVG 渲染，依赖链长）：openexr、matio、
#   cfitsio、nifti、openslide、libraw、rsvg、poppler、pangocairo、jpeg-xl、openjpeg、archive。
# - 不编 C++ 绑定、示例、工具、测试、手册、翻译、文档、introspection、fuzz。
TOOLCHAIN = toolchain(
    gxx = [toolchain_range(min = "5")],
    clang = [toolchain_range(min = "3.4")],
)

def target(ctx):
    return dep(
        needs = ["glib", "expat"],
        tools = ["meson", "ninja", "python3"],
        toolchain = TOOLCHAIN,
        constraints = [
            conflicts(
                id = "libvips-cgif-needs-imagequant",
                when = {"feature": "cgif"},
                fact = {"unit": "self", "feature": "imagequant", "enabled": False},
                reason = "libvips 8.19 meson.build 第 296～306 行：只在找到量化库时才查 cgif，单独开 cgif 不生效",
            ),
            conflicts(
                id = "libvips-uhdr-needs-jpeg",
                when = {"feature": "uhdr"},
                fact = {"unit": "self", "feature": "jpeg", "enabled": False},
                reason = "libvips 8.19 meson.build 第 330～339 行：只在找到 libjpeg 时才查 libuhdr，单独开 uhdr 不生效",
            ),
        ],
        features = {
            "jpeg": feature(
                needs = ["jpeg"],
                configure = ["-Djpeg=enabled"],
                disable = ["-Djpeg=disabled"],
            ),
            "png": feature(
                needs = ["libpng"],
                configure = ["-Dpng=enabled"],
                disable = ["-Dpng=disabled"],
            ),
            "webp": feature(
                needs = ["webp"],
                configure = ["-Dwebp=enabled"],
                disable = ["-Dwebp=disabled"],
            ),
            "tiff": feature(
                needs = ["libtiff"],
                configure = ["-Dtiff=enabled"],
                disable = ["-Dtiff=disabled"],
            ),
            "heif": feature(
                needs = ["libheif"],
                configure = ["-Dheif=enabled"],
                disable = ["-Dheif=disabled"],
            ),
            "imagequant": feature(
                needs = ["libimagequant"],
                configure = ["-Dimagequant=enabled"],
                disable = ["-Dimagequant=disabled"],
            ),
            "zlib": feature(
                needs = ["zlib"],
                configure = ["-Dzlib=enabled"],
                disable = ["-Dzlib=disabled"],
            ),
            "uhdr": feature(
                needs = ["libultrahdr", "jpeg"],
                configure = ["-Duhdr=enabled"],
                disable = ["-Duhdr=disabled"],
            ),
            "magick": feature(
                needs = ["imagemagick"],
                configure = ["-Dmagick=enabled"],
                disable = ["-Dmagick=disabled"],
            ),
            "highway": feature(
                needs = ["highway"],
                configure = ["-Dhighway=enabled"],
                disable = ["-Dhighway=disabled"],
            ),
            "lcms": feature(
                needs = ["lcms2"],
                configure = ["-Dlcms=enabled"],
                disable = ["-Dlcms=disabled"],
            ),
            "exif": feature(
                needs = ["libexif"],
                configure = ["-Dexif=enabled"],
                disable = ["-Dexif=disabled"],
            ),
            # 要和 imagequant 一起开，见 constraints。
            "cgif": feature(
                needs = ["cgif"],
                configure = ["-Dcgif=enabled"],
                disable = ["-Dcgif=disabled"],
            ),
            "fftw": feature(
                needs = ["fftw"],
                configure = ["-Dfftw=enabled"],
                disable = ["-Dfftw=disabled"],
            ),
        },
        build = meson(
            build_dir = "{build}/meson-build-{variant}",
            configure = [
                "-Ddeprecated=false",
                "-Dexamples=false",
                "-Dman=false",
                "-Dpo=false",
                "-Dtests=false",
                "-Dtools=false",
                "-Dcplusplus=false",
                "-Dcpp-docs=false",
                "-Ddocs=false",
                "-Dmodules=disabled",
                "-Dintrospection=disabled",
                "-Dvapi=false",
                "-Dfuzz=false",
                "-Dcfitsio=disabled",
                "-Dfontconfig=disabled",
                "-Darchive=disabled",
                "-Dheif-module=disabled",
                "-Djpeg-xl=disabled",
                "-Djpeg-xl-module=disabled",
                "-Dmagick-module=disabled",
                "-Dmatio=disabled",
                "-Dnifti=disabled",
                "-Dopenexr=disabled",
                "-Dopenjpeg=disabled",
                "-Dopenslide=disabled",
                "-Dopenslide-module=disabled",
                "-Dorc=disabled",
                "-Dpangocairo=disabled",
                "-Dpdfium=disabled",
                "-Dpoppler=disabled",
                "-Dpoppler-module=disabled",
                "-Dquantizr=disabled",
                "-Draw=disabled",
                "-Drsvg=disabled",
                "-Dspng=disabled",
            ],
            shared = {
                "on": ["--default-library=shared"],
                "artifacts": ["lib/libvips.so*"],
            },
            static = {
                "on": ["--default-library=static"],
                "artifacts": ["lib/libvips.a"],
            },
        ),
        artifacts = [
            "include/vips/vips.h",
            "lib/pkgconfig/vips.pc",
        ],
        desc = "libvips 图像处理库，供 PHP FFI 运行时加载；外部格式和加速库按 feature 选择",
    )


TARGET = target
