# libvips 8.19：图像处理库，供 PHP FFI 在运行时 dlopen（component:vips 的 runtime_libs）。
#
# - 上游只有 Meson（meson.build 第 1 行 project('vips', 'c', 'cpp')）；libvips 本体有
#   .cpp 源文件（libvips/resample/*.cpp 等），即使关掉 C++ 绑定也要 C++ 编译器，
#   default_options 要求 cpp_std=c++14，GCC 5 / Clang 3.4 起支持。
# - 必需依赖只有 glib-2.0 / gio-2.0 / gobject-2.0 / expat（meson.build 第 70–74 行）；
#   gmodule-no-export-2.0 只在 modules 开启时需要（第 73 行），这里关掉 modules。
# - 外部图像库（jpeg / png / webp / tiff / heif ...）全部显式 disabled，只保留
#   不依赖外部库的内置格式（vips、ppm、qoi、analyze、radiance、nsgif）；
#   要哪种格式以后按 feature 加，不靠自动探测宿主库。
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
                "-Dcgif=disabled",
                "-Dexif=disabled",
                "-Dfftw=disabled",
                "-Dfontconfig=disabled",
                "-Darchive=disabled",
                "-Dheif=disabled",
                "-Dheif-module=disabled",
                "-Dimagequant=disabled",
                "-Djpeg=disabled",
                "-Duhdr=disabled",
                "-Djpeg-xl=disabled",
                "-Djpeg-xl-module=disabled",
                "-Dlcms=disabled",
                "-Dmagick=disabled",
                "-Dmagick-module=disabled",
                "-Dmatio=disabled",
                "-Dnifti=disabled",
                "-Dopenexr=disabled",
                "-Dopenjpeg=disabled",
                "-Dopenslide=disabled",
                "-Dopenslide-module=disabled",
                "-Dhighway=disabled",
                "-Dorc=disabled",
                "-Dpangocairo=disabled",
                "-Dpdfium=disabled",
                "-Dpng=disabled",
                "-Dpoppler=disabled",
                "-Dpoppler-module=disabled",
                "-Dquantizr=disabled",
                "-Draw=disabled",
                "-Drsvg=disabled",
                "-Dspng=disabled",
                "-Dtiff=disabled",
                "-Dwebp=disabled",
                "-Dzlib=disabled",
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
        desc = "libvips 图像处理库（只含内置格式），供 PHP FFI 运行时加载",
    )


TARGET = target
