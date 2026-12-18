# libdeflate 的上游查询规则：git info/refs 列 tag + release 资产模板。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 v1.27，资产名是 libdeflate-1.27.tar.gz（不带 v），所以 link 只取
# 版本数字，join 里自己补 tag 的 v 前缀。
UPSTREAM = {
    "url": "https://github.com/ebiggers/libdeflate.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/v(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/ebiggers/libdeflate/releases/download/v{link}/libdeflate-{link}.tar.gz",
}
