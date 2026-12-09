# OpenLDAP 的上游查询规则：openldap-release 目录索引。
#
# 目录里有 1.x 到 2.6 的全部历史包和 .md5 校验文件；version 只认纯数字的 .tgz。
UPSTREAM = {
    "url": "https://www.openldap.org/software/download/OpenLDAP/openldap-release/",
    "link": r'href="(?P<link>openldap-[0-9.]+\.tgz)"',
    "version": r'^openldap-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tgz$',
    "join": "https://www.openldap.org/software/download/OpenLDAP/openldap-release/{link}",
}
