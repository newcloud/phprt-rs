# lz4 的上游查询规则：git info/refs 列 tag + release 资产地址模板。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 v1.10.0，发布资产是 lz4-<版本>.tar.gz。
UPSTREAM = {
    "url": "https://github.com/lz4/lz4.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/v(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/lz4/lz4/releases/download/v{link}/lz4-{link}.tar.gz",
}
