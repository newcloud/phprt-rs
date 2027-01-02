#!/usr/bin/env bash
# RustFS 直传 staging 对象 -> ClamAV clamd socket API 流式扫描联动测试。
#
# 使用安装树外的临时目录和端口，不修改两个产品的安装树；测试签名库是临时生成的
# EICAR .ndb，不下载官方 CVD。成功输出 RUSTFS_CLAMAV_SCAN_OK。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${ROOT:-/home/z/testphp/phprtv3}"
PHP_BIN="${PHP_BIN:-/usr/bin/php}"
RUSTFS_TREE="${RUSTFS_TREE:-$ROOT/.phprt/rustfs-1.1.0}"
CLAMAV_TREE="${CLAMAV_TREE:-$ROOT/.phprt/clamav-1.5.5}"
WORK="${WORK:-/tmp/opencode/clamav-rustfs-test}"
S3_PORT="${S3_PORT:-19470}"
CONSOLE_PORT="${CONSOLE_PORT:-19471}"
CLAMD_PORT="${CLAMD_PORT:-19472}"
LOCAL_SOCKET="$WORK/run/clamd.sock"
BUCKET="${S3_BUCKET:-rustfs-clamav-$(date +%s)-$RANDOM}"

[ -x "$RUSTFS_TREE/bin/rustfs" ] || { echo "缺少 $RUSTFS_TREE/bin/rustfs" >&2; exit 1; }
[ -x "$CLAMAV_TREE/sbin/clamd" ] || { echo "缺少 $CLAMAV_TREE/sbin/clamd" >&2; exit 1; }
command -v curl >/dev/null 2>&1 || { echo "缺少 curl" >&2; exit 1; }

case "$WORK" in
    ""|"/"|"."|"..") echo "WORK 不合法: $WORK" >&2; exit 1 ;;
esac
mkdir -p "$(dirname "$WORK")"
WORK="$(cd "$(dirname "$WORK")" && pwd -P)/$(basename "$WORK")"
case "$WORK" in
    "$RUSTFS_TREE"|"$RUSTFS_TREE"/*|"$CLAMAV_TREE"|"$CLAMAV_TREE"/*)
        echo "WORK 必须位于两个安装树外: $WORK" >&2
        exit 1
        ;;
esac

port_in_use() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}
for port in "$S3_PORT" "$CONSOLE_PORT" "$CLAMD_PORT"; do
    if port_in_use "$port"; then
        echo "127.0.0.1:$port 已被占用" >&2
        exit 1
    fi
done

rm -rf "$WORK"
mkdir -p "$WORK"/{data,logs,home,run,tmp,db,clamlogs,clamhome}

manifest() {
    (
        cd "$1"
        find . -printf '%y %p %l\n' | LC_ALL=C sort
        find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    )
}
BEFORE_RUSTFS="$(manifest "$RUSTFS_TREE")"
BEFORE_CLAMAV="$(manifest "$CLAMAV_TREE")"

"$PHP_BIN" -r '
$dir = $argv[1];
$eicar = "X5O!P%@AP[4\\PZX54(P^)7CC)7}\$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!\$H+H*";
file_put_contents($dir . "/eicar.txt", $eicar);
file_put_contents($dir . "/db/test.ndb", "Eicar-Test-Signature:0:*:" . bin2hex($eicar) . "\n");
' "$WORK"

ACCESS_KEY="rustfs$(date +%s%N)$RANDOM"
SECRET_KEY="$("$PHP_BIN" -r 'echo bin2hex(random_bytes(24));')"

sed -e "s|@DB_DIR@|$WORK/db|g" \
    -e "s|@TREE@|$CLAMAV_TREE|g" \
    -e "s|@TMP_DIR@|$WORK/tmp|g" \
    -e "s|@LOG_DIR@|$WORK/clamlogs|g" \
    -e "s|@RUN_DIR@|$WORK/run|g" \
    -e "s|@LOCAL_SOCKET@|$LOCAL_SOCKET|g" \
    -e "s|@TCP_PORT@|$CLAMD_PORT|g" \
    "$ROOT/packages/product/clamav/share/clamd.conf.example" > "$WORK/clamd.conf"
chmod 600 "$WORK/clamd.conf"

RUSTFS_PID=""
CLAMD_PID=""
cleanup() {
    local status=$?
    for pair in "CLAMD_PID" "RUSTFS_PID"; do
        local pid="${!pair}"
        if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
            kill "$pid" 2>/dev/null || true
            for _ in $(seq 1 30); do
                kill -0 "$pid" 2>/dev/null || break
                sleep 0.2
            done
            if kill -0 "$pid" 2>/dev/null; then
                kill -KILL "$pid" 2>/dev/null || true
            fi
            wait "$pid" 2>/dev/null || true
        fi
    done
    if [ "$status" -ne 0 ] && [ -d "$WORK" ]; then
        echo "--- rustfs.log（最后 40 行）---" >&2
        tail -40 "$WORK/server.log" 2>/dev/null >&2 || true
        echo "--- clamd.out（最后 40 行）---" >&2
        tail -40 "$WORK/clamd.out" 2>/dev/null >&2 || true
        echo "--- clamd.log（最后 40 行）---" >&2
        tail -40 "$WORK/clamlogs/clamd.log" 2>/dev/null >&2 || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

cd "$WORK"
RUSTFS_VOLUMES="$WORK/data" \
RUSTFS_ADDRESS="127.0.0.1:$S3_PORT" \
RUSTFS_CONSOLE_ADDRESS="127.0.0.1:$CONSOLE_PORT" \
RUSTFS_CONSOLE_ENABLE=false \
RUSTFS_ACCESS_KEY="$ACCESS_KEY" \
RUSTFS_SECRET_KEY="$SECRET_KEY" \
RUSTFS_OBS_LOG_DIRECTORY="$WORK/logs/" \
RUSTFS_OBS_LOGGER_LEVEL=info \
HOME="$WORK/home" \
    "$RUSTFS_TREE/bin/rustfs" server >"$WORK/server.log" 2>&1 &
RUSTFS_PID=$!

HOME="$WORK/clamhome" "$CLAMAV_TREE/sbin/clamd" --config-file="$WORK/clamd.conf" >"$WORK/clamd.out" 2>&1 &
CLAMD_PID=$!

for _ in $(seq 1 120); do
    if port_in_use "$S3_PORT" && [ -S "$LOCAL_SOCKET" ] && port_in_use "$CLAMD_PORT"; then
        break
    fi
    kill -0 "$RUSTFS_PID" 2>/dev/null || { echo "rustfs 提前退出" >&2; exit 1; }
    kill -0 "$CLAMD_PID" 2>/dev/null || { echo "clamd 提前退出" >&2; exit 1; }
    sleep 0.25
done
if ! port_in_use "$S3_PORT" || [ ! -S "$LOCAL_SOCKET" ] || ! port_in_use "$CLAMD_PORT"; then
    echo "rustfs 或 clamd 未就绪" >&2
    exit 1
fi

export S3_ENDPOINT="http://127.0.0.1:$S3_PORT"
export S3_ACCESS_KEY="$ACCESS_KEY"
export S3_SECRET_KEY="$SECRET_KEY"
export S3_REGION=us-east-1
export S3_BUCKET="$BUCKET"
export UPLOAD_STATE_FILE="$WORK/state.json"

FLOW="$ROOT/packages/product/rustfs/share/upload-flow.php"
PRESIGN="$ROOT/packages/product/rustfs/share/s3-presign.php"
SCAN="$ROOT/packages/product/clamav/share/clamd-scan.php"

json_get() {
    "$PHP_BIN" -r '
$j = json_decode(stream_get_contents(STDIN), true);
if (!is_array($j) || !array_key_exists($argv[1], $j)) exit(2);
echo $j[$argv[1]];
' "$1"
}
object_code() {
    local url
    url="$("$PHP_BIN" "$PRESIGN" GET "$BUCKET" "$1" 60)"
    curl -sS -o /dev/null -w '%{http_code}' "$url"
}
presigned_get_url() {
    "$PHP_BIN" "$PRESIGN" GET "$BUCKET" "$1" 60
}

out="$("$PHP_BIN" "$FLOW" setup)"
[ "$out" = "UPLOAD_SETUP_OK bucket=$BUCKET" ] || { echo "setup 失败: $out" >&2; exit 1; }

FORM_TOKEN="clamav-form-$RANDOM"

# 1) 干净文件：直传 -> complete -> clamd INSTREAM CLEAN -> commit。
INIT_CLEAN="$("$PHP_BIN" "$FLOW" init --user alice --form-token "$FORM_TOKEN" \
    --filename clean.txt --content-type text/plain --max-bytes 1024 --ttl 120)"
ID_CLEAN="$(printf '%s' "$INIT_CLEAN" | json_get upload_id)"
URL_CLEAN="$(printf '%s' "$INIT_CLEAN" | json_get presigned_put)"
STAGING_CLEAN="$(printf '%s' "$INIT_CLEAN" | json_get staging_key)"
FINAL_CLEAN="$(printf '%s' "$INIT_CLEAN" | json_get final_key)"
code="$(curl -sS -o /dev/null -w '%{http_code}' -X PUT "$URL_CLEAN" \
    -H 'Content-Type: text/plain' --data-binary 'clean upload content')"
[ "$code" = 200 ] || { echo "clean 直传失败: HTTP $code" >&2; exit 1; }
"$PHP_BIN" "$FLOW" complete --upload-id "$ID_CLEAN" --form-token "$FORM_TOKEN" >/dev/null

out="$(curl -fsS "$(presigned_get_url "$STAGING_CLEAN")" | \
    "$PHP_BIN" "$SCAN" --socket "$LOCAL_SOCKET" -)"
[ "$out" = CLEAN ] || { echo "clean 扫描输出异常: $out" >&2; exit 1; }
"$PHP_BIN" "$FLOW" commit --upload-id "$ID_CLEAN" --form-token "$FORM_TOKEN" >/dev/null
[ "$(object_code "$STAGING_CLEAN")" = 404 ] || { echo "clean staging 未删除" >&2; exit 1; }
[ "$(object_code "$FINAL_CLEAN")" = 200 ] || { echo "clean final 不可读" >&2; exit 1; }
echo "RUSTFS_CLAMAV_CLEAN_OK"

# 2) EICAR 文件：元数据合法但 clamd INSTREAM 返回 FOUND，随后 cancel 删除 staging。
INIT_BAD="$("$PHP_BIN" "$FLOW" init --user bob --form-token "$FORM_TOKEN" \
    --filename bad.txt --content-type text/plain --max-bytes 1024 --ttl 120)"
ID_BAD="$(printf '%s' "$INIT_BAD" | json_get upload_id)"
URL_BAD="$(printf '%s' "$INIT_BAD" | json_get presigned_put)"
STAGING_BAD="$(printf '%s' "$INIT_BAD" | json_get staging_key)"
FINAL_BAD="$(printf '%s' "$INIT_BAD" | json_get final_key)"
code="$(curl -sS -o /dev/null -w '%{http_code}' -X PUT "$URL_BAD" \
    -H 'Content-Type: text/plain' --data-binary @"$WORK/eicar.txt")"
[ "$code" = 200 ] || { echo "EICAR 直传失败: HTTP $code" >&2; exit 1; }
"$PHP_BIN" "$FLOW" complete --upload-id "$ID_BAD" --form-token "$FORM_TOKEN" >/dev/null

rc=0
out="$(curl -fsS "$(presigned_get_url "$STAGING_BAD")" | \
    "$PHP_BIN" "$SCAN" --socket "$LOCAL_SOCKET" -)" || rc=$?
[ "$rc" = 1 ] || { echo "EICAR 扫描退出码=$rc（期望 1）" >&2; exit 1; }
[ "$out" = "FOUND Eicar-Test-Signature.UNOFFICIAL" ] || { echo "EICAR 扫描输出异常: $out" >&2; exit 1; }
"$PHP_BIN" "$FLOW" cancel --upload-id "$ID_BAD" --form-token "$FORM_TOKEN" >/dev/null
[ "$(object_code "$STAGING_BAD")" = 404 ] || { echo "EICAR staging 未删除" >&2; exit 1; }
[ "$(object_code "$FINAL_BAD")" = 404 ] || { echo "EICAR 不应转正" >&2; exit 1; }
echo "RUSTFS_CLAMAV_FOUND_OK"

kill "$CLAMD_PID" "$RUSTFS_PID" 2>/dev/null || true
wait "$CLAMD_PID" 2>/dev/null || true
wait "$RUSTFS_PID" 2>/dev/null || true
CLAMD_PID=""
RUSTFS_PID=""
for _ in $(seq 1 50); do
    if ! port_in_use "$S3_PORT" && ! port_in_use "$CLAMD_PORT" && [ ! -S "$LOCAL_SOCKET" ]; then
        break
    fi
    sleep 0.1
done
if port_in_use "$S3_PORT" || port_in_use "$CLAMD_PORT" || [ -S "$LOCAL_SOCKET" ]; then
    echo "停止后端口或 socket 仍存在" >&2
    exit 1
fi
AFTER_RUSTFS="$(manifest "$RUSTFS_TREE")"
AFTER_CLAMAV="$(manifest "$CLAMAV_TREE")"
[ "$BEFORE_RUSTFS" = "$AFTER_RUSTFS" ] || { echo "RustFS 安装树发生变化" >&2; exit 1; }
[ "$BEFORE_CLAMAV" = "$AFTER_CLAMAV" ] || { echo "ClamAV 安装树发生变化" >&2; exit 1; }

echo "RUSTFS_CLAMAV_SCAN_OK"
