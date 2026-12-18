# jbigkit 的上游查询规则：cl.cam.ac.uk 下载目录索引。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# 目录里同时有 0.5 ~ 2.2 全部历史包，文件名是 jbigkit-<主>.<次>.tar.gz；
# 上游 2014 年后长期停在 2.1，2026-10 才发 2.2，更新频率很低。
UPSTREAM = {
    "url": "https://www.cl.cam.ac.uk/~mgk25/jbigkit/download/",
    "link": r'href="(?P<link>jbigkit-[^"]+\.tar\.gz)"',
    "version": r'^jbigkit-(?P<version>[0-9]+(?:\.[0-9]+)*)\.tar\.gz$',
    "join": "https://www.cl.cam.ac.uk/~mgk25/jbigkit/download/{link}",
}
