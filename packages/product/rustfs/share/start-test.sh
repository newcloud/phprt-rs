#!/usr/bin/env bash
# RustFS 1.1 单节点启动与 PHP S3 SigV4 联动测试。
#
# 只使用安装树外的临时目录和临时端口，不修改安装树；退出时停止 RustFS、删除临时目录，
# 并比较安装树清单。需要 PHP_BIN 带 curl/hash/json 扩展。
#
# 环境变量：
#   RUSTFS_TREE   RustFS 安装树，默认 <repo>/.phprt/rustfs-1.1.0
#   PHP_BIN       带 curl/hash/json 扩展的 PHP，默认 PATH 里的 php
#   WORK          临时目录，默认 /tmp/opencode/rustfs-share-test
#   S3_PORT       S3 API 端口，默认 19400
#   CONSOLE_PORT  Console 端口，默认 19401
#   S3_BUCKET_PREFIX  测试桶名前缀，默认 rustfs-share
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${RUSTFS_TREE:-$REPO/.phprt/rustfs-1.1.0}"
PHP_BIN="${PHP_BIN:-php}"
WORK="${WORK:-/tmp/opencode/rustfs-share-test}"
S3_PORT="${S3_PORT:-19400}"
CONSOLE_PORT="${CONSOLE_PORT:-19401}"
S3_BUCKET_PREFIX="${S3_BUCKET_PREFIX:-rustfs-share}"

BIN="$TREE/bin/rustfs"
[ -x "$BIN" ] || {
    echo "缺少 $BIN（设置 RUSTFS_TREE 或先 phprt install rustfs@1.1）" >&2
    exit 1
}

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("curl") && function_exists("hash_hmac") && function_exists("json_encode") ? 0 : 1);' || {
    echo "PHP 需要 curl、hash、json 扩展: $PHP_BIN" >&2
    exit 1
}

case "$WORK" in
    ""|"/"|"."|"..")
        echo "WORK 不能是空、/、. 或 ..: $WORK" >&2
        exit 1
        ;;
esac
mkdir -p "$(dirname "$WORK")"
WORK="$(cd "$(dirname "$WORK")" && pwd -P)/$(basename "$WORK")"
case "$WORK" in
    "$TREE"|"$TREE"/*)
        echo "WORK 必须位于安装树外: $WORK 在 $TREE 内" >&2
        exit 1
        ;;
esac

port_in_use() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}
for port in "$S3_PORT" "$CONSOLE_PORT"; do
    if port_in_use "$port"; then
        echo "127.0.0.1:$port 已被占用，换一个端口再测" >&2
        exit 1
    fi
done

rm -rf "$WORK"
mkdir -p "$WORK/data" "$WORK/logs" "$WORK/home"

ACCESS_KEY="rustfs$(date +%s%N)$RANDOM"
SECRET_KEY="$("$PHP_BIN" -r 'echo bin2hex(random_bytes(24));')"

manifest() {
    (
        cd "$TREE"
        find . -printf '%y %p %l\n' | LC_ALL=C sort
        find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    )
}

BEFORE_MANIFEST="$(manifest)"
PID=""
cleanup() {
    local status=$?
    if [ -n "$PID" ] && kill -0 "$PID" 2>/dev/null; then
        kill "$PID" 2>/dev/null || true
        for _ in $(seq 1 30); do
            kill -0 "$PID" 2>/dev/null || break
            sleep 0.2
        done
        if kill -0 "$PID" 2>/dev/null; then
            kill -KILL "$PID" 2>/dev/null || true
        fi
        wait "$PID" 2>/dev/null || true
    fi
    if [ "$status" -ne 0 ] && [ -d "$WORK" ]; then
        echo "--- server.log（最后 60 行）---" >&2
        tail -60 "$WORK/server.log" 2>/dev/null >&2 || true
        if [ -f "$WORK/logs/rustfs.log" ]; then
            echo "--- logs/rustfs.log（最后 60 行）---" >&2
            tail -60 "$WORK/logs/rustfs.log" >&2 || true
        fi
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

cd "$WORK"
RUSTFS_VOLUMES="$WORK/data" \
RUSTFS_ADDRESS="127.0.0.1:$S3_PORT" \
RUSTFS_CONSOLE_ADDRESS="127.0.0.1:$CONSOLE_PORT" \
RUSTFS_CONSOLE_ENABLE=true \
RUSTFS_ACCESS_KEY="$ACCESS_KEY" \
RUSTFS_SECRET_KEY="$SECRET_KEY" \
RUSTFS_OBS_LOG_DIRECTORY="$WORK/logs/" \
RUSTFS_OBS_LOGGER_LEVEL=info \
HOME="$WORK/home" \
    "$BIN" server >"$WORK/server.log" 2>&1 &
PID=$!

READY=0
for _ in $(seq 1 120); do
    if port_in_use "$S3_PORT"; then
        READY=1
        break
    fi
    if ! kill -0 "$PID" 2>/dev/null; then
        echo "rustfs 提前退出；日志：" >&2
        tail -60 "$WORK/server.log" >&2 || true
        [ -f "$WORK/logs/rustfs.log" ] && tail -60 "$WORK/logs/rustfs.log" >&2 || true
        exit 1
    fi
    sleep 0.5
done
if [ "$READY" != 1 ]; then
    echo "rustfs 未在 60 秒内就绪；日志：" >&2
    tail -60 "$WORK/server.log" >&2 || true
    [ -f "$WORK/logs/rustfs.log" ] && tail -60 "$WORK/logs/rustfs.log" >&2 || true
    exit 1
fi

CONSOLE_CODE="$("$PHP_BIN" -r '
$ch = curl_init($argv[1]);
curl_setopt_array($ch, [CURLOPT_RETURNTRANSFER => true, CURLOPT_TIMEOUT => 10]);
curl_exec($ch);
echo curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
curl_close($ch);
' "http://127.0.0.1:$CONSOLE_PORT/rustfs/console/")"
[ "$CONSOLE_CODE" = 200 ] || {
    echo "Console /rustfs/console/ 返回 HTTP $CONSOLE_CODE（期望 200）" >&2
    exit 1
}

S3_OUT="$(
    S3_ENDPOINT="http://127.0.0.1:$S3_PORT" \
    S3_ACCESS_KEY="$ACCESS_KEY" \
    S3_SECRET_KEY="$SECRET_KEY" \
    S3_REGION=us-east-1 \
    S3_BUCKET_PREFIX="$S3_BUCKET_PREFIX" \
    "$PHP_BIN" "$HERE/s3-smoke.php"
)"
printf '%s\n' "$S3_OUT"
printf '%s\n' "$S3_OUT" | grep -q 'PHP_S3_SMOKE_OK'

DENIED_OUT="$(
    S3_ENDPOINT="http://127.0.0.1:$S3_PORT" \
    S3_ACCESS_KEY="$ACCESS_KEY" \
    S3_SECRET_KEY="wrong-${SECRET_KEY}" \
    S3_REGION=us-east-1 \
    S3_EXPECT_AUTH_DENIED=1 \
    "$PHP_BIN" "$HERE/s3-smoke.php"
)"
printf '%s\n' "$DENIED_OUT"
printf '%s\n' "$DENIED_OUT" | grep -q 'PHP_S3_AUTH_DENIED_OK'

kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
PID=""
for _ in $(seq 1 30); do
    port_in_use "$S3_PORT" || break
    sleep 0.2
done
if port_in_use "$S3_PORT"; then
    echo "停止后 S3 端口 $S3_PORT 仍在监听" >&2
    exit 1
fi

AFTER_MANIFEST="$(manifest)"
if [ "$BEFORE_MANIFEST" != "$AFTER_MANIFEST" ]; then
    echo "安装树在启动前后发生变化（运行期文件必须在安装树外）" >&2
    exit 1
fi

echo "s3=http://127.0.0.1:$S3_PORT console=http://127.0.0.1:$CONSOLE_PORT/rustfs/console/"
echo "RUSTFS_SHARE_TEST_OK"
