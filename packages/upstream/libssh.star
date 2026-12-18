# libssh 的上游查询规则：官网按小版本分目录的文件索引。
#
# url / join 带 {line}，因为上游按 0.10 / 0.11 分目录；目录里还有 .asc，
# version 锚定 .tar.xz，不会取签名文件。
UPSTREAM = {
    "url": "https://www.libssh.org/files/{line}/",
    "link": r'href="(?P<link>libssh-[0-9.]+\.tar\.xz)"',
    "version": r'^libssh-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.xz$',
    "join": "https://www.libssh.org/files/{line}/{link}",
}
