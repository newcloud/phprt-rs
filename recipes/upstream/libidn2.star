# libidn2 的上游查询规则：GNU FTP 的 libidn 目录索引。
#
# libidn 和 libidn2 共用一个目录；link 要求 libidn2- 前缀，
# 不会把旧 libidn-1.x 的包算进来。目录里还有 .sig 文件，version 锚定 .tar.gz。
UPSTREAM = {
    "url": "https://ftp.gnu.org/gnu/libidn/",
    "link": r'href="(?P<link>libidn2-[0-9.]+\.tar\.gz)"',
    "version": r'^libidn2-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.gz$',
    "join": "https://ftp.gnu.org/gnu/libidn/{link}",
}
