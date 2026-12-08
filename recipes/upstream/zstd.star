# zstd 的上游查询规则：git info/refs 列 tag + release 资产地址模板。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 v1.6.0，发布资产是 zstd-<版本>.tar.gz；facebook/zstd 已转到 meta/zstd，
# 这里写最终站点。info/refs 是 git 协议入口，不消耗 GitHub API 额度。
UPSTREAM = {
    "url": "https://github.com/meta/zstd.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/v(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/meta/zstd/releases/download/v{link}/zstd-{link}.tar.gz",
}
