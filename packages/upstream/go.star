# Go 官方下载页的版本查询规则。
#
# go.dev/dl 的 JSON 里每个稳定版一行 "version": "go1.27.4"；用 link 组抽版本号，
# 再用 join 拼 dl.google.com 的最终地址。catalog 只声明了 linux-amd64，
# 其他平台的 URL 和 sha256 要另外补。
UPSTREAM = {
    "url": "https://go.dev/dl/?mode=json",
    "link": r'"version":\s*"go(?P<link>[0-9]+\.[0-9]+\.[0-9]+)"',
    "version": r"^(?P<version>[0-9]+\.[0-9]+\.[0-9]+)$",
    "join": "https://dl.google.com/go/go{link}.linux-amd64.tar.gz",
}
