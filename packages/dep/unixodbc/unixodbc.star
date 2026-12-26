# unixODBC 2.3：只构建并安装驱动管理器 / 配置库和 public 头文件。
#
# - 上游 libltdl 以 convenience 库编进 libodbc / libodbcinst，静态库自带 ltdl 符号。
# - configure 生成的 odbc.pc / odbcinst.pc 把 LIBLTDL 写成构建目录里的
#   $(top_build_prefix)libltdl/libltdlc.la，不能用于 pkg-config --static；
#   安装后把 Libs.private 改成实际需要的 -lpthread。
# - 只保留 libodbc / libodbcinst 与头文件、pc；不装 isql、odbcinst 等命令行工具、
#   man、示例 ini 和 cursor library（PHP 两个扩展都不使用 libodbccr）。
# - shared / static 两种形态都装，phprt 会删掉另一形态的文件。
def target(ctx):
    return dep(
        needs = [],
        build = script(
            configure = [
                "./configure",
                "--prefix={prefix}",
                "--enable-shared",
                "--enable-static",
                "--disable-readline",
                "--disable-dependency-tracking",
            ],
            make = [
                "make",
                "make install",
                "rm -rf {prefix}/bin {prefix}/share {prefix}/etc",
                "rm -f {prefix}/lib/libodbccr* {prefix}/lib/pkgconfig/odbccr.pc {prefix}/lib/*.la",
                "sed -i 's|^Libs\\.private:.*|Libs.private: -lpthread|' {prefix}/lib/pkgconfig/odbc.pc {prefix}/lib/pkgconfig/odbcinst.pc",
            ],
            shared = {
                "on": [],
                "artifacts": ["lib/libodbc.so", "lib/libodbcinst.so"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libodbc.a", "lib/libodbcinst.a"],
            },
        ),
        artifacts = [
            "include/sql.h",
            "include/sqlext.h",
            "include/sqltypes.h",
            "include/sqlucode.h",
            "include/odbcinst.h",
            "include/odbcinstext.h",
            "include/unixodbc.h",
            "include/unixODBC/unixodbc_conf.h",
            "lib/pkgconfig/odbc.pc",
            "lib/pkgconfig/odbcinst.pc",
        ],
        desc = "unixODBC 驱动管理器与配置库，供 PHP odbc / pdo_odbc 扩展链接",
    )


TARGET = target
