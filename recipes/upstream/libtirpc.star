# libtirpc 的上游查询规则：SourceForge 的 RSS 目录索引。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1。RSS 的 <link> 就是完整下载地址，
# 路径里同时带版本号和文件名，所以 link 正则直接给 link / version 两个组。
UPSTREAM = {
    "url": "https://sourceforge.net/projects/libtirpc/rss?path=/libtirpc",
    "link": r'<link>(?P<link>https://sourceforge\.net/projects/libtirpc/files/libtirpc/(?P<version>[0-9]+(?:\.[0-9]+)*)/libtirpc-[0-9.]+\.tar\.bz2/download)</link>',
}
