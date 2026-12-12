# rapidjson：纯头文件库，MySQL 的 JSON schema 和 JSON 函数需要它。
#
# 版本跟 MySQL 源码包里的快照对齐（1.1.0 之后的 master）；正式 1.1.0 缺少
# std::regex 修复，CMake 的 HAVE_RAPIDJSON_WITH_STD_REGEX 检查会失败。
# 上游没有构建系统，也不需要变体；只把头文件和许可证放进前缀。
def target(ctx):
    self = ctx["self"]

    return dep(
        name = "rapidjson",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = script(
            make = [
                "install -d {prefix}/include",
                "cp -r include/rapidjson {prefix}/include/",
                "install -m 644 license.txt {prefix}/LICENSE.rapidjson",
            ],
            clean = [],
        ),
        desc = "RapidJSON 头文件库，供 MySQL 的 JSON schema 使用",
    )


TARGET = target
