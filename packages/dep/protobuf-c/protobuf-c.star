# protobuf-c：PostGIS 的 MVT 输出需要 libprotobuf-c 和 protoc-c。
#
# 复用 phprt 现有 protobuf 依赖；protoc-gen-c 需要 C++17（configure.ac 的
# AX_CXX_COMPILE_STDCXX(17, mandatory)）。
TOOLCHAIN = toolchain(
    gxx = [toolchain_range(min = "7")],
    clang = [toolchain_range(min = "5")],
)

# 共享 protobuf 的 protobuf.pc 会把 utf8_range 的静态库写进链接参数，而 phprt 的
# shared 变体清理会删掉前缀里的 .a；protoc-gen-c 只需要 libprotoc + libprotobuf，
# 这里用 shell 去掉 utf8 静态库，保留 pkg-config 带出的 absl 动态库。
CONFIGURE = (
    "./configure --prefix={prefix} "
    + "CXXFLAGS='-O2 -include cstdint' "
    + "PROTOC={dep:protobuf}/bin/protoc "
    + "protobuf_CFLAGS='-I{dep:protobuf}/include' "
    + "protobuf_LIBS=\"$(pkg-config --libs protobuf | "
    + "sed -e 's/ -lutf8_validity//g' -e 's/ -lutf8_range//g')\" "
    + "\"$@\""
)

def target(ctx):
    return dep(
        needs = ["protobuf"],
        tools = [tool("pkg-config", min = "0.29")],
        toolchain = TOOLCHAIN,
        build = script(
            configure = ["sh", "-c", CONFIGURE, "sh"],
            make = [
                "make",
                "make install",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libprotobuf-c.so"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libprotobuf-c.a"],
            },
        ),
        desc = "protobuf-c 库和 protoc-gen-c，供 PostGIS 的 MVT 输出使用",
    )


TARGET = target
