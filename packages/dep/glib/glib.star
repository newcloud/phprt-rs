# GLib 2.86：只构建 glib / gobject / gmodule / gio 库和 pkg-config / 头文件。
# 上游 2.76 起只有 Meson；用宿主 ninja 和 packages/tools/meson。
# xattr/selinux/libmount/sysprof/gtk-doc/测试全部固定关，避免探测宿主额外库；
# pcre2、libffi、zlib 走树内依赖（glib/gobject/gio 的静态 pc 会带出它们）。
def target(ctx):
    setup = [
        "meson", "setup", "--reconfigure", "{build}/glib-build", ".",
        "--prefix={prefix}",
        "--libdir=lib",
        "--default-library=both",
        "-Dbuildtype=release",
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
    ]
    return dep(
        needs = ["pcre2", "libffi", "zlib"],
        tools = ["meson", "ninja", "python3"],
        build = script(
            configure = setup,
            make = [
                "ninja -C {build}/glib-build install",
                # 只保留库、头文件、glibconfig.h 和 pkg-config；去掉命令、文档、
                # girepository / gio 插件和无关 pc。
                "rm -rf {prefix}/bin {prefix}/share {prefix}/lib/girepository-1.0 {prefix}/lib/gio",
                "rm -f {prefix}/lib/libgirepository* {prefix}/lib/pkgconfig/girepository*",
            ],
            shared = {
                "on": [],
                "artifacts": [
                    "lib/libglib-2.0.so",
                    "lib/libgobject-2.0.so",
                    "lib/libgmodule-2.0.so",
                    "lib/libgio-2.0.so",
                ],
            },
            static = {
                "on": [],
                "artifacts": [
                    "lib/libglib-2.0.a",
                    "lib/libgobject-2.0.a",
                    "lib/libgmodule-2.0.a",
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
            "lib/pkgconfig/gio-2.0.pc",
        ],
        desc = "GLib / GObject / GModule / GIO 库，供 libenchant 使用",
    )


TARGET = target
