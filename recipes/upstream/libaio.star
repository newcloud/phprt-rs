# libaio 的上游查询规则：Debian pool 目录索引。
#
# Pagure 的发布页随 pagure.io 下线，Debian 打包目录保留了同一份原始源码，
# 文件名是 libaio_<版本>.orig.tar.gz，地址是相对当前目录的 href。
UPSTREAM = {
    "url": "https://deb.debian.org/debian/pool/main/liba/libaio/",
    "link": r'href="(?P<link>libaio_[0-9][0-9.]*\.orig\.tar\.gz)"',
    "version": r'^libaio_(?P<version>[0-9]+(?:\.[0-9]+)*)\.orig\.tar\.gz$',
    "join": "https://deb.debian.org/debian/pool/main/liba/libaio/{link}",
}
