# bzip2 的上游查询规则：sourceware 目录索引。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# 同目录还有 bzip2-latest.tar.gz 和 .sig，link 正则只接带数字版本号的 .tar.gz。
UPSTREAM = {
    "url": "https://sourceware.org/pub/bzip2/",
    "link": r'href="(?P<link>bzip2-[0-9.]+\.tar\.gz)"',
    "version": r'^bzip2-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.gz$',
    "join": "https://sourceware.org/pub/bzip2/{link}",
}
