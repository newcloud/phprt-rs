# libpsl 的上游查询规则：git info/refs 列 tag + release 资产地址模板。
#
# 0.23 起的 tag 是裸版本号（0.23.3），更早的 tag 带 libpsl- 前缀；
# 这里只收裸版本号，够 0.23 线使用。资产名固定是 libpsl-<版本>.tar.gz。
# info/refs 是 git 协议入口，不消耗 GitHub API 额度。
UPSTREAM = {
    "url": "https://github.com/rockdaboot/libpsl.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/(?P<link>[0-9][0-9.]*)\n',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/rockdaboot/libpsl/releases/download/{link}/libpsl-{link}.tar.gz",
}
