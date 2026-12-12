# rapidjson 的上游查询规则：git info/refs 列 tag + archive 地址模板。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 v1.1.0，GitHub 的 archive 包名不是 release 资产，直接用 refs/tags 入口。
UPSTREAM = {
    "url": "https://github.com/Tencent/rapidjson.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/v(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/Tencent/rapidjson/archive/refs/tags/v{link}.tar.gz",
}
