# GLib 2.86：只构建 libenchant / libvips 需要的 glib / gobject / gmodule / gio（加 gthread，
# gmodule / gio 的 pkg-config 会引用它）和头文件、pkg-config。
#
# - 上游 2.76 起只有 Meson；用 packages/tools/meson 和宿主 ninja。meson.build 第 2518 行
#   要求 Python >= 3.7，所以 python3 也是构建期工具。
# - girepository 和 fuzzing 没有关闭选项（introspection=disabled 只关 .gir 生成，
#   libgirepository、gi-compile-repository 等照样编译和安装），prepare 里从顶层
#   meson.build 删掉这两行 subdir；其余库都不依赖它们。
# - targets 只编五个库；install_tags 只装 devel / runtime，不装 gio、gdbus 等命令。
# - xattr / selinux / libmount / sysprof / 文档 / 测试全部固定关，避免探测宿主额外库；
#   pcre2、libffi、zlib 走树内依赖（glib / gobject / gio 的静态 pc 会带出它们）。
def target(ctx):
    return dep(
        needs = ["pcre2", "libffi", "zlib"],
        tools = ["meson", "ninja", "python3"],
        build = meson(
            build_dir = "{build}/meson-build-{variant}",
            prepare = [
                "sed -i \"/^subdir('girepository')$/d; /^subdir('fuzzing')$/d\" meson.build",
                # glib-mkenums / glib-genmarshal 是 configure_file 生成的 Python 脚本
                # （gobject/meson.build 第 81–97 行），install_tag 是 bin-devel，不在下面的
                # install_tags 里；libvips 的 gnome.mkenums() 按 glib-2.0.pc 的
                # glib_mkenums 变量找它，缺了 configure 直接失败。改成 devel 一起装，
                # 不必放开 bin-devel（那会要求编译 gobject-query 等不在 targets 里的程序）。
                "sed -i \"/^foreach tool: python_tools$/,/^endforeach$/ s/install_tag : 'bin-devel'/install_tag : 'devel'/\" gobject/meson.build",
            ],
            configure = [
                "-Dtests=false",
                "-Ddocumentation=false",
                "-Dman-pages=disabled",
                "-Dnls=disabled",
                "-Dselinux=disabled",
                "-Dlibmount=disabled",
                "-Dxattr=false",
                "-Dintrospection=disabled",
                "-Ddtrace=disabled",
                "-Dsystemtap=disabled",
                "-Dsysprof=disabled",
                "-Dlibelf=disabled",
                "-Dglib_debug=disabled",
            ],
            targets = ["glib-2.0", "gobject-2.0", "gmodule-2.0", "gthread-2.0", "gio-2.0"],
            install_tags = ["devel", "runtime"],
            shared = {
                "on": ["--default-library=shared"],
                "artifacts": [
                    "lib/libglib-2.0.so*",
                    "lib/libgobject-2.0.so*",
                    "lib/libgmodule-2.0.so*",
                    "lib/libgthread-2.0.so*",
                    "lib/libgio-2.0.so*",
                ],
            },
            static = {
                "on": ["--default-library=static"],
                "artifacts": [
                    "lib/libglib-2.0.a",
                    "lib/libgobject-2.0.a",
                    "lib/libgmodule-2.0.a",
                    "lib/libgthread-2.0.a",
                    "lib/libgio-2.0.a",
                ],
            },
        ),
        artifacts = [
            "include/glib-2.0/glib.h",
            "include/glib-2.0/gobject/gobject.h",
            "include/glib-2.0/gmodule.h",
            "include/glib-2.0/gio/gio.h",
            "lib/glib-2.0/include/glibconfig.h",
            "lib/pkgconfig/glib-2.0.pc",
            "lib/pkgconfig/gobject-2.0.pc",
            "lib/pkgconfig/gmodule-2.0.pc",
            "lib/pkgconfig/gmodule-no-export-2.0.pc",
            "lib/pkgconfig/gthread-2.0.pc",
            "lib/pkgconfig/gio-2.0.pc",
        ],
        desc = "GLib / GObject / GModule / GIO 库，供 libenchant / libvips 使用",
    )


TARGET = target
