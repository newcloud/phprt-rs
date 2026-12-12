# libedit（editline）的上游查询规则：thrysoee.dk 目录索引。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# 文件名是 libedit-<日期>-<版本>.tar.gz，日期是快照号，不是发布版本。
UPSTREAM = {
    "url": "https://thrysoee.dk/editline/",
    "link": r'href="(?P<link>libedit-[0-9]{8}-[0-9.]+\.tar\.gz)"',
    "version": r'^libedit-(?P<version>[0-9]{8}-[0-9.]+)\.tar\.gz$',
    "join": "https://thrysoee.dk/editline/{link}",
}
