# xz 的上游查询规则：git info/refs 列 tag + release 资产地址模板。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 v5.8.5；发布资产文件名与 tag 同版本，但用 .tar.xz。
# info/refs 是 git 协议入口，不消耗 GitHub API 额度。
UPSTREAM = {
    "url": "https://github.com/tukaani-project/xz.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/v(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/tukaani-project/xz/releases/download/v{link}/xz-{link}.tar.xz",
}
