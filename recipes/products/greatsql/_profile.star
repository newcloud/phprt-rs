# GreatSQL 各系列共用的产品 profile。
#
# 安装布局用 MySQL 的 STANDALONE（默认）：客户端库在 lib/，私有库
# （bundled protobuf / absl 等）在 lib/private/，插件在 lib/plugin/。
# runtime.rpath 覆盖 MySQL 自己写进二进制的 lib/private，再补上 phprt 收集
# 依赖库的 lib/phprt，否则会丢掉 lib/private 里的 bundled 库。

PROFILE = product_profile(
    tools = [
        tool("make", min = "4.0"),
        "ar",
        "ranlib",
        tool("cmake", min = "3.19"),
        tool("perl", min = "5.20"),
        tool("patchelf", min = "0.13"),
        tool("rpcgen", min = "1.4"),
        "diff",
        "sh",
    ],
    runtime = runtime(
        lib_dir = "lib/phprt",
        # OpenSSL 由 MySQL 按 INSTALL_LAYOUT=STANDALONE 自己装进 lib/private，
        # 入口 rpath 已覆盖；phprt 不再复制一份到 lib/phprt。
        self_managed = ["openssl"],
        rpath = {
            "bin/*": "$ORIGIN/../lib/private:$ORIGIN/../lib/phprt",
            "lib/*.so*": "$ORIGIN/private:$ORIGIN/phprt",
            "lib/private/*.so*": "$ORIGIN:$ORIGIN/../phprt",
            "lib/plugin/*.so": "$ORIGIN/../private:$ORIGIN/../phprt",
        },
    ),
    verify = ["{tree}/bin/mysqld", "--version"],
    entry = "",
    env = {
        "CC": "gcc",
        "CXX": "g++",
    },
    audit = "none",
)
