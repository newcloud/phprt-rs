#!/usr/bin/env bash
# ClamAV 1.5 临时 clamd 启动、clamd socket API 和命令行扫描测试。
#
# 只使用安装树外的临时目录和临时端口，不修改安装树；退出时停止 clamd、删除临时目录，
# 并比较安装树清单。测试签名库是本次在临时目录生成的最小 EICAR .ndb，不联网下载 CVD。
#
# 环境变量：
#   CLAMAV_TREE   ClamAV 安装树，默认 <repo>/.phprt/clamav-1.5.5
#   PHP_BIN       带标准 stream socket 的 PHP，默认 PATH 里的 php
#   WORK          临时目录，默认 /tmp/opencode/clamav-share-test
#   CLAMD_PORT    回环 TCP 端口，默认 19460
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${CLAMAV_TREE:-$REPO/.phprt/clamav-1.5.5}"
PHP_BIN="${PHP_BIN:-php}"
WORK="${WORK:-/tmp/opencode/clamav-share-test}"
CLAMD_PORT="${CLAMD_PORT:-19460}"
LOCAL_SOCKET="$WORK/run/clamd.sock"

for f in sbin/clamd bin/clamdscan bin/clamscan bin/freshclam bin/clamconf etc/certs/clamav.crt; do
    if [ ! -x "$TREE/$f" ] && [ ! -f "$TREE/$f" ]; then
        echo "缺少 $TREE/$f（设置 CLAMAV_TREE 或先 phprt install clamav@1.5）" >&2
        exit 1
    fi
done
[ -x "$TREE/sbin/clamd" ] && [ -x "$TREE/bin/clamdscan" ] || {
    echo "安装树缺少可执行文件: $TREE" >&2
    exit 1
}
command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(function_exists("stream_socket_client") ? 0 : 1);' || {
    echo "PHP 缺少 stream_socket_client: $PHP_BIN" >&2
    exit 1
}

case "$WORK" in
    ""|"/"|"."|"..") echo "WORK 不能是空、/、. 或 ..: $WORK" >&2; exit 1 ;;
esac
mkdir -p "$(dirname "$WORK")"
WORK="$(cd "$(dirname "$WORK")" && pwd -P)/$(basename "$WORK")"
case "$WORK" in
    "$TREE"|"$TREE"/*) echo "WORK 必须位于安装树外: $WORK 在 $TREE 内" >&2; exit 1 ;;
esac

port_in_use() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}
if port_in_use "$CLAMD_PORT"; then
    echo "127.0.0.1:$CLAMD_PORT 已被占用，换一个 CLAMD_PORT 再测" >&2
    exit 1
fi

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

rm -rf "$WORK"
mkdir -p "$WORK"/{db,logs,run,tmp,home}

manifest() {
    (
        cd "$TREE"
        find . -printf '%y %p %l\n' | LC_ALL=C sort
        find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    )
}
BEFORE_MANIFEST="$(manifest)"

"$PHP_BIN" -r '
$dir = $argv[1];
$eicar = "X5O!P%@AP[4\\PZX54(P^)7CC)7}\$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!\$H+H*";
file_put_contents($dir . "/eicar.txt", $eicar);
file_put_contents($dir . "/clean.txt", "clean content\n");
file_put_contents($dir . "/db/test.ndb", "Eicar-Test-Signature:0:*:" . bin2hex($eicar) . "\n");
' "$WORK"

sed -e "s|@DB_DIR@|$WORK/db|g" \
    -e "s|@TREE@|$TREE|g" \
    -e "s|@TMP_DIR@|$WORK/tmp|g" \
    -e "s|@LOG_DIR@|$WORK/logs|g" \
    -e "s|@RUN_DIR@|$WORK/run|g" \
    -e "s|@LOCAL_SOCKET@|$LOCAL_SOCKET|g" \
    -e "s|@TCP_PORT@|$CLAMD_PORT|g" \
    "$HERE/clamd.conf.example" > "$WORK/clamd.conf"
chmod 600 "$WORK/clamd.conf"
sed -e "s|@DB_DIR@|$WORK/db|g" \
    -e "s|@TREE@|$TREE|g" \
    -e "s|@LOG_DIR@|$WORK/logs|g" \
    -e "s|@CLAMD_CONF@|$WORK/clamd.conf|g" \
    "$HERE/freshclam.conf.example" > "$WORK/freshclam.conf"
chmod 600 "$WORK/freshclam.conf"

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
        echo "--- clamd stdout（最后 60 行）---" >&2
        tail -60 "$WORK/clamd.out" 2>/dev/null >&2 || true
        if [ -f "$WORK/logs/clamd.log" ]; then
            echo "--- clamd.log（最后 60 行）---" >&2
            tail -60 "$WORK/logs/clamd.log" >&2 || true
        fi
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

cd "$WORK"
HOME="$WORK/home" "$TREE/sbin/clamd" --config-file="$WORK/clamd.conf" >"$WORK/clamd.out" 2>&1 &
PID=$!

READY=0
for _ in $(seq 1 120); do
    if [ -S "$LOCAL_SOCKET" ] && port_in_use "$CLAMD_PORT"; then
        READY=1
        break
    fi
    if ! kill -0 "$PID" 2>/dev/null; then
        echo "clamd 提前退出；输出：" >&2
        tail -60 "$WORK/clamd.out" >&2 || true
        [ -f "$WORK/logs/clamd.log" ] && tail -60 "$WORK/logs/clamd.log" >&2 || true
        exit 1
    fi
    sleep 0.25
done
[ "$READY" = 1 ] || {
    echo "clamd 未在 30 秒内就绪" >&2
    tail -60 "$WORK/clamd.out" >&2 || true
    [ -f "$WORK/logs/clamd.log" ] && tail -60 "$WORK/logs/clamd.log" >&2 || true
    exit 1
}

SCAN="$HERE/clamd-scan.php"
out="$("$PHP_BIN" "$SCAN" --socket "$LOCAL_SOCKET" --ping)" || fail "socket PING 失败"
[ "$out" = PONG ] || fail "socket PING 返回异常: $out"
out="$("$PHP_BIN" "$SCAN" --host 127.0.0.1 --port "$CLAMD_PORT" --version)" || fail "TCP VERSION 失败"
[ "$out" = "ClamAV 1.5.5" ] || fail "TCP VERSION 返回异常: $out"
echo "CLAMD_API_PING_OK"

out="$("$PHP_BIN" "$SCAN" --socket "$LOCAL_SOCKET" "$WORK/clean.txt")" || fail "clean 文件扫描失败"
[ "$out" = CLEAN ] || fail "clean 文件输出异常: $out"
out="$("$PHP_BIN" "$SCAN" --host 127.0.0.1 --port "$CLAMD_PORT" - < "$WORK/clean.txt")" || fail "clean stdin 扫描失败"
[ "$out" = CLEAN ] || fail "clean stdin 输出异常: $out"
echo "CLAMD_API_CLEAN_OK"

rc=0
out="$("$PHP_BIN" "$SCAN" --socket "$LOCAL_SOCKET" "$WORK/eicar.txt")" || rc=$?
[ "$rc" = 1 ] || fail "EICAR 文件退出码=$rc（期望 1）"
[ "$out" = "FOUND Eicar-Test-Signature.UNOFFICIAL" ] || fail "EICAR 文件输出异常: $out"

rc=0
out="$("$PHP_BIN" "$SCAN" --host 127.0.0.1 --port "$CLAMD_PORT" - < "$WORK/eicar.txt")" || rc=$?
[ "$rc" = 1 ] || fail "EICAR stdin 退出码=$rc（期望 1）"
[ "$out" = "FOUND Eicar-Test-Signature.UNOFFICIAL" ] || fail "EICAR stdin 输出异常: $out"

rc=0
out="$("$PHP_BIN" "$SCAN" --socket "$WORK/missing.sock" "$WORK/clean.txt" 2>/dev/null)" || rc=$?
[ "$rc" = 2 ] || fail "连接不存在的 socket 退出码=$rc（期望 2）"
echo "CLAMD_API_FOUND_OK"

rc=0
out="$("$TREE/bin/clamdscan" --config-file="$WORK/clamd.conf" --stream - < "$WORK/eicar.txt" 2>&1)" || rc=$?
[ "$rc" = 1 ] || fail "clamdscan --stream EICAR 退出码=$rc（期望 1）"
printf '%s\n' "$out" | grep -q 'FOUND' || fail "clamdscan --stream 未报告 FOUND"

rc=0
"$TREE/bin/clamscan" --cvdcertsdir="$TREE/etc/certs" --database="$WORK/db" "$WORK/clean.txt" >/dev/null || rc=$?
[ "$rc" = 0 ] || fail "clamscan clean 退出码=$rc"
rc=0
"$TREE/bin/clamscan" --cvdcertsdir="$TREE/etc/certs" --database="$WORK/db" "$WORK/eicar.txt" >/dev/null || rc=$?
[ "$rc" = 1 ] || fail "clamscan EICAR 退出码=$rc（期望 1）"

out="$("$TREE/bin/clamdscan" --config-file="$WORK/clamd.conf" --version)"
[ "$out" = "ClamAV 1.5.5" ] || fail "clamdscan --version 返回异常: $out"
out="$("$TREE/bin/freshclam" --config-file="$WORK/freshclam.conf" --version)"
[ "$out" = "ClamAV 1.5.5" ] || fail "freshclam --version 返回异常: $out"
echo "CLAMD_CLI_OK"

kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
PID=""
for _ in $(seq 1 50); do
    if ! port_in_use "$CLAMD_PORT" && [ ! -S "$LOCAL_SOCKET" ]; then
        break
    fi
    sleep 0.1
done
if port_in_use "$CLAMD_PORT"; then
    fail "停止后 clamd 端口 $CLAMD_PORT 仍在监听"
fi
if [ -S "$LOCAL_SOCKET" ]; then
    fail "停止后 Unix socket 仍存在"
fi

AFTER_MANIFEST="$(manifest)"
if [ "$BEFORE_MANIFEST" != "$AFTER_MANIFEST" ]; then
    fail "安装树在运行前后发生变化（运行期文件必须在安装树外）"
fi

echo "port=$CLAMD_PORT socket=$LOCAL_SOCKET"
echo "CLAMAV_SHARE_TEST_OK"
