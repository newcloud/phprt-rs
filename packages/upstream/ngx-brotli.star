# ngx_brotli 的上游查询规则：git info/refs 列 tag + tag 归档模板。
#
# 契约见 docs/CATALOG-UPDATE.md 4.1：url / link / version / join 四个槽位。
# 上游只有 v1.0.0rc 这类候选版本 tag，没有纯数字 tag；link 正则要求 tag 后
# 直接换行，因此不会产生候选，catalog 里的 rc 归档保持不动。
# info/refs 是 git 协议入口，不消耗 GitHub API 额度。
UPSTREAM = {
    "url": "https://github.com/google/ngx_brotli.git/info/refs?service=git-upload-pack",
    "link": r'refs/tags/(?P<link>v[0-9][0-9.]*)\n',
    "version": r'^v(?P<version>[0-9]+(?:\.[0-9]+)*)$',
    "join": "https://github.com/google/ngx_brotli/archive/refs/tags/{link}.tar.gz",
}
