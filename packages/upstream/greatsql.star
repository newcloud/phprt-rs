# GreatSQL 的上游查询规则：Gitee Releases API。
#
# 源码包地址写在 release body 的「Source Code Tarball」表格里，
# 指向 product.greatdb.com；同一段 body 还有 GM / 平台二进制包，
# 只有 `greatsql-<版本>.tar.xz` 这一条算源码。
UPSTREAM = {
    "url": "https://gitee.com/api/v5/repos/GreatSQL/GreatSQL/releases?per_page=100",
    "link": r'https://product\.greatdb\.com/(?P<link>GreatSQL-[0-9.]+-[0-9]+/greatsql-[0-9.]+-[0-9]+\.tar\.xz)',
    "version": r'^GreatSQL-(?P<version>[0-9]+\.[0-9]+\.[0-9]+-[0-9]+)/greatsql-[0-9.]+-[0-9]+\.tar\.xz$',
    "join": "https://product.greatdb.com/{link}",
}
