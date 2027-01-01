# PostgreSQL 各系列共用的产品 profile。

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("perl", min = "5.20"),
        tool("pkg-config", min = "0.29"),
        "sh",
    ],
    modes = {
        "standalone": mode(
            strategy = "standalone",
            steps = [
                "./configure {flags}",
                "make",
                "make install",
            ],
            artifacts = [
                "lib/postgis*.so",
                "share/extension/postgis*",
                "share/contrib/postgis*",
            ],
        ),
        # 只有 PGXS Makefile、没有 configure 的扩展（如 pgvector）。
        "pgxs": mode(
            strategy = "standalone",
            steps = [
                "make PG_CONFIG={tree}/bin/pg_config {flags}",
                "make PG_CONFIG={tree}/bin/pg_config install",
            ],
            artifacts = [
                # pgxs 模式当前只用于 pgvector；安装的扩展名是 vector，不是组件名 pgvector。
                "lib/vector.so",
                "share/extension/vector*",
            ],
        ),
    },
    defaults = {"bundled": "standalone", "external": "standalone"},
    runtime = runtime(
        lib_dir = "lib/phprt",
        # PostgreSQL 安装的 ELF 不只在 bin/ 和 lib/*.so*：lib/pgxs 下的回归测试
        # 二进制也需要改写成产品树内的 rpath，否则安装期审计会发现构建期 opt 路径。
        rpath = {
            "bin/*": "$ORIGIN/../lib:$ORIGIN/../lib/phprt",
            "lib/*.so*": "$ORIGIN:$ORIGIN/phprt",
            "lib/pgxs/src/test/*/*": "$ORIGIN/../../../../../lib:$ORIGIN/../../../../../lib/phprt",
        },
    ),
    verify = ["{tree}/bin/postgres", "--version"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
