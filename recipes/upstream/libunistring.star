# libunistring 的上游查询规则：GNU FTP 目录索引。
#
# 目录里还有 .tar.gz 和 .tar.gz.sig；link 只认 .tar.xz 主包，
# version 再锚定一次，避免把签名文件当成候选。
UPSTREAM = {
    "url": "https://ftp.gnu.org/gnu/libunistring/",
    "link": r'href="(?P<link>libunistring-[0-9.]+\.tar\.xz)"',
    "version": r'^libunistring-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.xz$',
    "join": "https://ftp.gnu.org/gnu/libunistring/{link}",
}
