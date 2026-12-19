# rapidjson：纯头文件库，MySQL 的 JSON schema 和 JSON 函数需要它。
#
# 上游没有构建系统，也不需要变体；只把头文件和许可证放进前缀。
def target(ctx):
    return dep(
        needs = [],
        build = script(
            make = [
                "install -d {prefix}/include",
                "cp -r include/rapidjson {prefix}/include/",
                "install -m 644 license.txt {prefix}/LICENSE.rapidjson",
            ],
        ),
        desc = "RapidJSON 头文件库，供 MySQL 的 JSON schema 使用",
    )


TARGET = target
