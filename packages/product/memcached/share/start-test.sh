#!/usr/bin/env bash
# Memcached 服务端启动与文本协议快速测试。
#
# 只使用临时日志目录和临时端口，不修改安装树；退出时停止 memcached 并删除临时目录。
#
# 环境变量：
#   MEMCACHED_TREE  Memcached 安装树，默认 <repo>/.phprt/memcached-1.6.47
#   WORK            临时目录，默认 /tmp/opencode/memcached-share-test
#   LISTEN          监听地址，默认 127.0.0.1
#   PORT            监听端口，默认 11219
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${MEMCACHED_TREE:-$REPO/.phprt/memcached-1.6.47}"
WORK="${WORK:-/tmp/opencode/memcached-share-test}"
LISTEN="${LISTEN:-127.0.0.1}"
PORT="${PORT:-11219}"

BIN="$TREE/bin/memcached"
[ -x "$BIN" ] || {
    echo "缺少 $BIN（设置 MEMCACHED_TREE 或先 phprt install memcached@1.6）" >&2
    exit 1
}

case "$WORK" in
    ""|"/"|"."|"..")
        echo "WORK 不能是空、/、. 或 ..: $WORK" >&2
        exit 1
        ;;
esac

port_in_use() {
    (exec 3<>"/dev/tcp/$LISTEN/$PORT") 2>/dev/null
}
if port_in_use; then
    echo "$LISTEN:$PORT 已有服务响应，换一个 PORT 再测" >&2
    exit 1
fi

if [ -e "$WORK" ]; then
    rm -rf "$WORK"
fi
mkdir -p "$WORK"

PID=""
cleanup() {
    local status=$?
    if [ -n "$PID" ] && kill -0 "$PID" 2>/dev/null; then
        kill "$PID" 2>/dev/null || true
        wait "$PID" 2>/dev/null || true
    fi
    if [ "$status" -ne 0 ] && [ -f "$WORK/server.log" ]; then
        echo "--- memcached 日志（最后 40 行）---" >&2
        tail -40 "$WORK/server.log" >&2 || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

ARGS=(-l "$LISTEN" -p "$PORT" -U 0 -m 64)
if [ "$(id -u)" = 0 ]; then
    ARGS+=(-u root)
fi
"$BIN" "${ARGS[@]}" >"$WORK/server.log" 2>&1 &
PID=$!

READY=0
for _ in $(seq 1 50); do
    if port_in_use; then
        READY=1
        break
    fi
    if ! kill -0 "$PID" 2>/dev/null; then
        echo "memcached 提前退出；日志：" >&2
        tail -40 "$WORK/server.log" >&2 || true
        exit 1
    fi
    sleep 0.1
done
if [ "$READY" != 1 ]; then
    echo "memcached 未在 5 秒内就绪；日志：" >&2
    tail -40 "$WORK/server.log" >&2 || true
    exit 1
fi

strip_cr() {
    local line="$1"
    printf '%s' "${line%$'\r'}"
}

exec {fd}<>"/dev/tcp/$LISTEN/$PORT"

printf 'version\r\n' >&"$fd"
IFS= read -r reply <&"$fd" || true
reply="$(strip_cr "${reply:-}")"
case "$reply" in
    VERSION\ 1.6.*) ;;
    *)
        echo "version 返回不符合预期: $reply" >&2
        exit 1
        ;;
esac

KEY="memcached-share:smoke:$$"
VALUE="hello-memcached"
LEN=${#VALUE}

printf 'set %s 0 60 %d\r\n%s\r\n' "$KEY" "$LEN" "$VALUE" >&"$fd"
IFS= read -r set_reply <&"$fd" || true
set_reply="$(strip_cr "${set_reply:-}")"
[ "$set_reply" = STORED ]

printf 'get %s\r\n' "$KEY" >&"$fd"
IFS= read -r value_header <&"$fd" || true
value_header="$(strip_cr "${value_header:-}")"
IFS= read -r value_body <&"$fd" || true
value_body="$(strip_cr "${value_body:-}")"
IFS= read -r value_end <&"$fd" || true
value_end="$(strip_cr "${value_end:-}")"
[ "$value_header" = "VALUE $KEY 0 $LEN" ]
[ "$value_body" = "$VALUE" ]
[ "$value_end" = END ]

printf 'delete %s\r\n' "$KEY" >&"$fd"
IFS= read -r delete_reply <&"$fd" || true
delete_reply="$(strip_cr "${delete_reply:-}")"
[ "$delete_reply" = DELETED ]

printf 'get %s\r\n' "$KEY" >&"$fd"
IFS= read -r missing_reply <&"$fd" || true
missing_reply="$(strip_cr "${missing_reply:-}")"
[ "$missing_reply" = END ]

printf 'quit\r\n' >&"$fd"
exec {fd}>&-

VERSION="$(strip_cr "$("$BIN" -V)")"
echo "$VERSION"
echo "version=$reply key=$KEY value=$value_body set=$set_reply delete=$delete_reply"
echo "MEMCACHED_SHARE_TEST_OK"
