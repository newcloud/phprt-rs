# PROJ 坐标变换库（C++17），供 PostGIS 使用。
#
# - SQLite3 是必需依赖，复用 phprt 现有的 sqlite；sqlite3 CLI 通过 EXE_SQLITE3 指到依赖前缀。
# - 默认关闭 TIFF / CURL（后续按需开 feature）；JSON 用源码包自带的 nlohmann/json。
# - 嵌入 proj.db（EMBED_RESOURCE_FILES=ON），避免 product-local 布局下 share/proj 不在产品树时失去数据库。
# - 现有 sqlite 共享库没有 SONAME，CMake 的 FindSQLite3 会按完整路径链接，生成
#   DT_NEEDED 指向构建期 opt 前缀；用 script flow 把链接项改成 -lsqlite3（配合
#   build_env 注入的 -L），同时显式补 sqlite 头文件路径。
TOOLCHAIN = toolchain(
    gxx = [toolchain_range(min = "7")],
    clang = [toolchain_range(min = "5")],
)

CONFIGURE = (
    "sed -i 's#target_link_libraries(proj PRIVATE SQLite::SQLite3)#target_link_libraries(proj PRIVATE -lsqlite3)#' src/lib_proj.cmake && "
    + "sed -i '/target_link_libraries(proj PRIVATE -lsqlite3)/a target_include_directories(proj PRIVATE {dep:sqlite}/include)' src/lib_proj.cmake && "
    + "exec cmake -S . -B {build}/proj-build "
    + "-DCMAKE_INSTALL_PREFIX={prefix} "
    + "-DCMAKE_INSTALL_LIBDIR=lib "
    + "-DCMAKE_BUILD_TYPE=Release "
    + "-DCMAKE_POSITION_INDEPENDENT_CODE=ON "
    + "-DBUILD_TESTING=OFF "
    + "-DNLOHMANN_JSON_ORIGIN=internal "
    + "-DENABLE_TIFF=OFF "
    + "-DENABLE_CURL=OFF "
    + "-DBUILD_PROJSYNC=OFF "
    + "-DEMBED_RESOURCE_FILES=ON "
    + "-DCMAKE_PREFIX_PATH={dep:sqlite} "
    + "-DEXE_SQLITE3={dep:sqlite}/bin/sqlite3 "
    + "\"$@\""
)

def target(ctx):
    return dep(
        needs = ["sqlite"],
        tools = ["cmake"],
        toolchain = TOOLCHAIN,
        build = script(
            configure = ["sh", "-c", CONFIGURE, "sh"],
            make = [
                "cmake --build {build}/proj-build",
                "cmake --install {build}/proj-build",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libproj.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libproj.a"],
            },
        ),
        desc = "PROJ 坐标变换库，供 PostGIS 使用",
    )


TARGET = target
