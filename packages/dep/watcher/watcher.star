# e-dant/watcher 的 C 接口，供 FrankenPHP 的文件监听链接。
#
# 上游仓库同时提供 C++ 单头库和 watcher-c 的 C 包装；这里只编 C 接口，
# 不走上游的 cmake 工程，避免为一层包装再装一套构建系统。

# 源码用 -std=c++20（concepts）：GCC 10 / Clang 10 起支持。
TOOLCHAIN = toolchain(
    gxx = [toolchain_range(min = "10")],
    clang = [toolchain_range(min = "10")],
)

def target(ctx):
    return dep(
        toolchain = TOOLCHAIN,
        build = script(
            # 记录本次变体供 make 分支使用；shared / static 各产出一种库。
            configure = [
                "sh", "-c",
                "printf '%s\\n' \"$1\" > .phprt-variant",
                "sh",
            ],
            make = [
            "mkdir -p {prefix}/lib",
            # 显式选择编译器族时用注入的 $CXX（如 clang++），否则用 g++。
            ("CXX=\"$CXX\"; [ -n \"$CXX\" ] || CXX=g++; " +
             "if [ \"$(cat .phprt-variant)\" = static ]; then " +
             "  $CXX -std=c++20 -O2 -fPIC -c watcher-c/src/watcher-c.cpp " +
             "-Iwatcher-c/include -Iinclude -o watcher-c.o && " +
             "  ar rcs {prefix}/lib/libwatcher-c.a watcher-c.o; " +
             "else " +
             "  $CXX -std=c++20 -O2 -fPIC -shared " +
             "-o {prefix}/lib/libwatcher-c.so " +
             "watcher-c/src/watcher-c.cpp -Iwatcher-c/include -Iinclude " +
             "$LDFLAGS -lpthread; " +
             "fi"),
            "install -D -m0644 include/wtr/watcher.hpp {prefix}/include/wtr/watcher.hpp",
            "install -D -m0644 watcher-c/include/wtr/watcher-c.h {prefix}/include/wtr/watcher-c.h",
            ],
            shared = {
                "on": ["shared"],
                "off": [],
                "artifacts": ["lib/libwatcher-c.so"],
            },
            static = {
                "on": ["static"],
                "off": [],
                "artifacts": ["lib/libwatcher-c.a"],
            },
        ),
        artifacts = ["include/wtr/watcher-c.h"],
        desc = "watcher 的 C 接口，供 FrankenPHP 链接文件监听",
    )


TARGET = target
