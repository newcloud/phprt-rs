#!/bin/sh
# geoip2 数据库更新模板
#
# phprt 只负责编译模块，不管理运行时数据。把这份脚本抄到服务器上，
# 配好 License Key 和数据库目录，再用 cron / systemd timer 定期执行。
# nginx 不需要重启：geoip2 指令的 auto_reload 会在文件 mtime 变化时重载库。
# 没有开 auto_reload 时改用 `nginx -s reload`。

set -eu

ACCOUNT_ID=1234567
LICENSE_KEY="<你的LICENSEKEY>"
EDITIONS="GeoLite2-Country GeoLite2-City GeoLite2-ASN"
DB_DIR=/var/lib/GeoIP

mkdir -p "$DB_DIR"

# 方式 A：装了 geoipupdate 就直接用它（配置见 geoipupdate.conf.example）
if command -v geoipupdate >/dev/null 2>&1; then
    geoipupdate -f /etc/GeoIP.conf
    exit 0
fi

# 方式 B：curl 逐个下载。MaxMind 的下载包是 tar.gz，解出来才有 .mmdb。
for edition in $EDITIONS; do
    tmp="$(mktemp -d)"
    curl -fsSL -o "$tmp/db.tar.gz" \
        "https://download.maxmind.com/app/geoip_download?edition_id=${edition}&license_key=${LICENSE_KEY}&suffix=tar.gz"
    tar xzf "$tmp/db.tar.gz" -C "$tmp"
    mmdb="$(find "$tmp" -maxdepth 2 -name '*.mmdb' | head -1)"
    [ -n "$mmdb" ] || { echo "no mmdb in ${edition} package" >&2; exit 1; }
    # 覆盖式替换：nginx 的 auto_reload 靠 mtime 变化识别，cp 即可
    cp "$mmdb" "$DB_DIR/${edition}.mmdb"
    rm -rf "$tmp"
    echo "updated ${edition}"
done

# 未开 auto_reload 时取消下一行的注释
# nginx -s reload
