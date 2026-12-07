# rpcgen 的上游查询规则：GitHub Releases API。
#
# rpcgen 在 rpcsvc-proto 仓库发布；tag 是 v1.4.4，资产名不带 v。
# GitHub 的 git info/refs 在当前网络不可达，这里和 openssl 一样查 API。
UPSTREAM = {
    "url": "https://api.github.com/repos/thkukuk/rpcsvc-proto/releases?per_page=100",
    "link": r'"tag_name":\s*"v(?P<link>[0-9][0-9.]*)"',
    "version": r'^(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/thkukuk/rpcsvc-proto/releases/download/v{link}/rpcsvc-proto-{link}.tar.xz",
}
