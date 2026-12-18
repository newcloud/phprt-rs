# abseil 的上游查询规则：git info/refs 列 tag + tag 归档模板。
#
# 契约见 docs/design/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# tag 形如 20230802.1（日期 + 补丁号）；发布页不附源码资产，源码用 tag 归档，
# 归档会跳到 codeload，这里写稳定的 tag 地址。rc tag（20240116.rc1）不匹配
# 正则，不进候选。info/refs 是 git 协议入口，不消耗 GitHub API 额度。
UPSTREAM = {
    "url": "https://github.com/abseil/abseil-cpp.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/(?P<link>20[0-9]{6}\.[0-9]+)\n',
    "version": r'^(?P<version>20[0-9]{6}\.[0-9]+)$',
    "join": "https://github.com/abseil/abseil-cpp/archive/refs/tags/{link}.tar.gz",
}
