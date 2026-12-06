# 包名是源码名 libjpeg-turbo，依赖槽仍是 jpeg。
# 默认保持 libjpeg v6b ABI（SONAME libjpeg.so.62），不打开 WITH_JPEG7 / WITH_JPEG8。
PROVIDES = {
    "3.1": {"jpeg": ["3.1"]},
}


def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libjpeg-turbo",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = [],
        features = {
            "simd": feature(
                configure = [
                    "-DWITH_SIMD=ON",
                    "-DREQUIRE_SIMD=ON",
                ],
                disable = ["-DWITH_SIMD=OFF"],
                requires = {"commands": ["nasm"]},
            ),
        },
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_INSTALL_INCLUDEDIR=include",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DWITH_TURBOJPEG=OFF",
            ],
            shared = {
                "on": ["-DENABLE_SHARED=ON"],
                "off": ["-DENABLE_SHARED=OFF"],
                "artifacts": ["lib/libjpeg.so"],
            },
            static = {
                "on": ["-DENABLE_STATIC=ON"],
                "off": ["-DENABLE_STATIC=OFF"],
                "artifacts": ["lib/libjpeg.a"],
            },
        ),
        desc = "libjpeg-turbo 库，供 gd 的 JPEG 支持使用；simd feature 打开 SIMD 加速",
    )


TARGET = target
