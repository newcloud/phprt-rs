# krb5 的上游查询规则：kerberos.org 按小版本分目录的发布索引。
#
# 目录里有 beta 版本（krb5-1.22-beta1.tar.gz），link 只认纯数字版本，
# 不会匹配到 beta。url / join 带 {line}，和上游目录结构一致。
UPSTREAM = {
    "url": "https://kerberos.org/dist/krb5/{line}/",
    "link": r'href="(?P<link>krb5-[0-9.]+\.tar\.gz)"',
    "version": r'^krb5-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.gz$',
    "join": "https://kerberos.org/dist/krb5/{line}/{link}",
}
