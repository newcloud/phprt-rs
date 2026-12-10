# lerc 的上游查询规则：git info/refs 列 tag + tag 归档模板。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# GitHub release 只附 Windows 二进制，源码用 tag 归档；归档会跳到 codeload，
# 这里写稳定的 tag 地址。tag 形如 v4.3.1。
UPSTREAM = {
    "url": "https://github.com/Esri/lerc.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/(?P<link>v[0-9][0-9.]*)\n',
    "version": r'^v(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/Esri/lerc/archive/refs/tags/{link}.tar.gz",
}
