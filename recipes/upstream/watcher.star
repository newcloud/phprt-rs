# watcher 的上游查询规则：tag 形如 release/0.14.5。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# catalog 里记的是归档里的版本号 0.14.5，tag 前缀 release/ 只出现在 link 里。
UPSTREAM = {
    "url": "https://github.com/e-dant/watcher.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/(?P<link>release/[0-9][0-9.]*)\n',
    "version": r'^release/(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/e-dant/watcher/archive/refs/tags/{link}.tar.gz",
}
