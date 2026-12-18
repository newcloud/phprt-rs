# ncurses 的上游查询规则：GNU FTP 目录索引。
#
# 文件名是 ncurses-<版本>.tar.gz；目录里还有 .tar.gz.sig 和补丁文件，
# 版本正则只认主压缩包。
UPSTREAM = {
    "url": "https://ftp.gnu.org/gnu/ncurses/",
    "link": r'href="(?P<link>ncurses-[0-9.]+\.tar\.gz)"',
    "version": r'^ncurses-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.gz$',
    "join": "https://ftp.gnu.org/gnu/ncurses/{link}",
}
