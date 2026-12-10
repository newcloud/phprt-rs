# ICU 的发布包顶层没有 configure，构建目录在源码包的 source/ 子目录（解压时顶层 icu/ 会被提上来）。
# dep 还没有源码子目录字段，这里用 sh -c 进入 source/（见
# docs/plan/PHP-EXTENSIONS.md 5.4）；{prefix} 由 phprt 在命令里展开。
#
# 数据打进 libicudata.so（--with-data-packaging=library）：运行时不依赖
# icudt*.dat 的安装路径，也不会因为找不到数据目录而失败。不加
# --disable-renaming，ICU 默认的版本化符号由 pkg-config 和头文件处理。
def target(ctx):
    self = ctx["self"]

    return dep(
        name = "icu",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = script(
            configure = [
                "sh", "-c",
                "cd source && exec ./configure " +
                "--prefix={prefix} " +
                "--disable-samples " +
                "--disable-tests " +
                "\"$@\"",
                "sh",
            ],
            make = [
                "cd source && make",
                "cd source && make install",
            ],
            clean = [],
            # 两遍构建：数据打包方式不同（library / static），不能用同一份 configure。
            shared = {
                "on": ["--with-data-packaging=library"],
                "off": ["--disable-shared"],
                "artifacts": [
                    "lib/libicuuc.so",
                    "lib/libicuio.so",
                    "lib/libicui18n.so",
                    "lib/libicudata.so",
                ],
            },
            static = {
                "on": ["--enable-static", "--with-data-packaging=static"],
                "off": ["--disable-static"],
                "artifacts": [
                    "lib/libicuuc.a",
                    "lib/libicuio.a",
                    "lib/libicui18n.a",
                    "lib/libicudata.a",
                ],
            },
        ),
        desc = "ICU 库，供 PHP intl 扩展链接；数据打进 libicudata.so",
    )


TARGET = target
