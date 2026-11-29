# icu 的上游查询规则：git info/refs 列 tag + release 资产地址模板。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# 78 及以后的 tag 形如 release-79.1，资产名 icu4c-79.1-sources.tgz，
# 两者版本号一致，用 join 拼；release 页不消耗 GitHub API 额度。
# 77.1 及更早的 tag 是 release-77-1、资产是 icu4c-77_1-src.tgz（连字符 +
# 下划线），版本号没法用同一个正则规范化，所以这里只收点号形式的 tag；
# catalog 也只声明点号形式的线。
UPSTREAM = {
    "url": "https://github.com/unicode-org/icu.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/release-(?P<link>[0-9]+\.[0-9]+)\n',
    "version": r'^(?P<version>[0-9]+\.[0-9]+)$',
    "join": "https://github.com/unicode-org/icu/releases/download/release-{link}/icu4c-{link}-sources.tgz",
}
