# libprotobuf 的上游查询规则：git info/refs 列 tag + release 资产地址模板。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 v24.4；C++ 源码资产按发布号命名：22 起是 protobuf-<版本>.tar.gz，
# 21 及以前多一个 `3.` 前缀（protobuf-cpp-3.21.12.tar.gz）。只声明 24 线，
# join 按 24 的命名写；加 21 那种线时要按版本分支改 join。
UPSTREAM = {
    "url": "https://github.com/protocolbuffers/protobuf.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/v(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/protocolbuffers/protobuf/releases/download/v{link}/protobuf-{link}.tar.gz",
}
