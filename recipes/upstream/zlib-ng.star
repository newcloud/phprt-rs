# zlib-ng 的上游查询规则：git info/refs 列 tag + tag 归档模板。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# 2.x 的 tag 形如 2.3.3，不带 v；带 -rc 后缀的 tag 后面不是换行，不进候选。
# 旧 1.x 线和 v 前缀 tag 不匹配，catalog 里只有 2.3 线也不会被选中。
# info/refs 是 git 协议入口，不消耗 GitHub API 额度。
UPSTREAM = {
    "url": "https://github.com/zlib-ng/zlib-ng.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/zlib-ng/zlib-ng/archive/refs/tags/{link}.tar.gz",
}
