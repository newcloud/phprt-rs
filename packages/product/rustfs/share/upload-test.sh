#!/usr/bin/env bash
# RustFS 浏览器直传、presigned URL、CORS、生命周期和无效上传清理联动测试。
#
# 只使用安装树外的临时目录和临时端口，不修改安装树；退出时停止 RustFS、删除临时目录，
# 并比较安装树清单。需要 PHP_BIN 带 curl/hash/json 扩展。
#
# 环境变量：
#   RUSTFS_TREE   RustFS 安装树，默认 <repo>/.phprt/rustfs-1.1.0
#   PHP_BIN       带 curl/hash/json 扩展的 PHP，默认 PATH 里的 php
#   WORK          临时目录，默认 /tmp/opencode/rustfs-upload-test
#   S3_PORT       S3 API 端口，默认 19400
#   CONSOLE_PORT  Console 端口，默认 19401
#   S3_BUCKET     测试桶名，默认本次随机生成
#   CORS_ORIGIN   允许的 Web 来源，默认 http://web.test:3100
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${RUSTFS_TREE:-$REPO/.phprt/rustfs-1.1.0}"
PHP_BIN="${PHP_BIN:-php}"
WORK="${WORK:-/tmp/opencode/rustfs-upload-test}"
S3_PORT="${S3_PORT:-19400}"
CONSOLE_PORT="${CONSOLE_PORT:-19401}"
BUCKET="${S3_BUCKET:-rustfs-upload-$(date +%s)-$RANDOM}"
CORS_ORIGIN="${CORS_ORIGIN:-http://web.test:3100}"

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
command -v curl >/dev/null 2>&1 || { echo "缺少 curl" >&2; exit 1; }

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
for port in "$S3_PORT" "$CONSOLE_PORT"; do
    if port_in_use "$port"; then
        echo "127.0.0.1:$port 已被占用，换一个端口再测" >&2
        exit 1
    fi
done

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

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
RUSTFS_CONSOLE_ENABLE=false \
RUSTFS_ACCESS_KEY="$ACCESS_KEY" \
RUSTFS_SECRET_KEY="$SECRET_KEY" \
RUSTFS_OBS_LOG_DIRECTORY="$WORK/logs/" \
RUSTFS_OBS_LOGGER_LEVEL=info \
RUSTFS_CORS_ALLOWED_ORIGINS="$CORS_ORIGIN" \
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
[ "$READY" = 1 ] || {
    echo "rustfs 未在 60 秒内就绪；日志：" >&2
    tail -60 "$WORK/server.log" >&2 || true
    exit 1
}

export S3_ENDPOINT="http://127.0.0.1:$S3_PORT"
export S3_ACCESS_KEY="$ACCESS_KEY"
export S3_SECRET_KEY="$SECRET_KEY"
export S3_REGION=us-east-1
export S3_BUCKET="$BUCKET"
export UPLOAD_STATE_FILE="$WORK/state.json"

FLOW="$HERE/upload-flow.php"
PRESIGN="$HERE/s3-presign.php"
flow() { "$PHP_BIN" "$FLOW" "$@"; }
json_get() {
    "$PHP_BIN" -r '
$j = json_decode(stream_get_contents(STDIN), true);
if (!is_array($j) || !array_key_exists($argv[1], $j)) exit(2);
$v = $j[$argv[1]];
if (is_array($v)) echo json_encode($v);
elseif (is_bool($v)) echo $v ? "true" : "false";
else echo $v;
' "$1"
}
http_code() {
    curl -sS -o /dev/null -w '%{http_code}' "$@"
}
presigned_get_url() {
    "$PHP_BIN" "$PRESIGN" GET "$BUCKET" "$1" 60
}
object_code() {
    http_code "$(presigned_get_url "$1")"
}
put_url() {
    local url="$1" ctype="$2" body="$3"
    curl -sS -o "$WORK/put_body" -w '%{http_code}' -X PUT "$url" \
        -H "Content-Type: $ctype" --data-binary "$body"
}
header_matches() {
    tr -d '\r' < "$1" | grep -qiF "$2"
}
setup_bucket() {
    local out
    out="$(flow setup)"
    [ "$out" = "UPLOAD_SETUP_OK bucket=$BUCKET" ] || fail "setup 输出异常: $out"
}

# 1. 创建 bucket + 生命周期配置（setup 内部读回确认 staging/ 规则）。
setup_bucket

# 2. CORS：允许来源预检有 allow-origin，禁止来源没有。
http_code -X OPTIONS "$S3_ENDPOINT/$BUCKET/staging/probe" \
    -D "$WORK/preflight_allowed.headers" \
    -H "Origin: $CORS_ORIGIN" \
    -H 'Access-Control-Request-Method: PUT' \
    -H 'Access-Control-Request-Headers: content-type' >/dev/null
header_matches "$WORK/preflight_allowed.headers" "access-control-allow-origin: $CORS_ORIGIN" \
    || fail "允许来源的预检缺少 access-control-allow-origin"
header_matches "$WORK/preflight_allowed.headers" "access-control-allow-methods:" \
    || fail "允许来源的预检缺少 access-control-allow-methods"

http_code -X OPTIONS "$S3_ENDPOINT/$BUCKET/staging/probe" \
    -D "$WORK/preflight_denied.headers" \
    -H 'Origin: http://evil.test' \
    -H 'Access-Control-Request-Method: PUT' >/dev/null
if header_matches "$WORK/preflight_denied.headers" "access-control-allow-origin:"; then
    fail "不在白名单的 Origin 不应得到 access-control-allow-origin"
fi
echo "CORS_PREFLIGHT_OK"

# 3. 成功路径：init -> 浏览器式直传 PUT -> complete -> commit -> final 可读、staging 404。
FORM_TOKEN="form-token-$RANDOM"
INIT_OUT="$(flow init --user alice --form-token "$FORM_TOKEN" \
    --filename note.txt --content-type text/plain --max-bytes 1024 --ttl 120)" || fail "init 失败"
ID1="$(printf '%s' "$INIT_OUT" | json_get upload_id)"
PUT_URL="$(printf '%s' "$INIT_OUT" | json_get presigned_put)"
STAGING1="$(printf '%s' "$INIT_OUT" | json_get staging_key)"
FINAL1="$(printf '%s' "$INIT_OUT" | json_get final_key)"
PAYLOAD="hello direct upload $RANDOM"

CURL_HEADERS="$WORK/put.headers"
CODE="$(curl -sS -o /dev/null -w '%{http_code}' -X PUT "$PUT_URL" \
    -D "$CURL_HEADERS" -H 'Content-Type: text/plain' -H "Origin: $CORS_ORIGIN" \
    --data-binary "$PAYLOAD")"
[ "$CODE" = 200 ] || fail "presigned 直传 PUT 返回 HTTP $CODE"
header_matches "$CURL_HEADERS" "access-control-allow-origin: $CORS_ORIGIN" \
    || fail "直传响应缺少 access-control-allow-origin"

COMPLETE_OUT="$(flow complete --upload-id "$ID1" --form-token "$FORM_TOKEN")" || fail "complete 失败"
[ "$(printf '%s' "$COMPLETE_OUT" | json_get state)" = uploaded ] || fail "complete 后状态不是 uploaded"

# 错误表单 token 不能操作别人的 upload。
if flow complete --upload-id "$ID1" --form-token wrong-token >/dev/null 2>&1; then
    fail "错误 form-token 竟然通过了 complete"
fi

COMMIT_OUT="$(flow commit --upload-id "$ID1" --form-token "$FORM_TOKEN")" || fail "commit 失败"
[ "$(printf '%s' "$COMMIT_OUT" | json_get state)" = committed ] || fail "commit 后状态不是 committed"
[ "$(object_code "$FINAL1")" = 200 ] || fail "commit 后 final 对象不可读"
[ "$(object_code "$STAGING1")" = 404 ] || fail "commit 后 staging 对象仍存在"
FINAL_BODY="$(curl -sS "$(presigned_get_url "$FINAL1")")"
[ "$FINAL_BODY" = "$PAYLOAD" ] || fail "final 内容与原上传不一致"
if flow cancel --upload-id "$ID1" --form-token "$FORM_TOKEN" >/dev/null 2>&1; then
    fail "committed 的 upload 不应允许 cancel"
fi
echo "PRESIGN_DIRECT_PUT_OK"

# 4. presigned 负向：篡改签名、过期、Content-Type 不一致都被拒绝。
TAMPERED="${PUT_URL}x"
CODE="$(curl -sS -o /dev/null -w '%{http_code}' -X PUT "$TAMPERED" \
    -H 'Content-Type: text/plain' --data-binary 'tampered')"
[ "$CODE" = 400 ] || [ "$CODE" = 403 ] || fail "篡改签名返回 HTTP $CODE（期望 400/403）"

SHORT_URL="$("$PHP_BIN" "$PRESIGN" PUT "$BUCKET" "staging/expired-url/probe.txt" 1 text/plain)"
sleep 2
CODE="$(put_url "$SHORT_URL" text/plain 'expired')"
[ "$CODE" = 403 ] || fail "过期 presigned URL 返回 HTTP $CODE（期望 403）"

INIT_BAD="$(flow init --user alice --form-token "$FORM_TOKEN" \
    --filename bad.txt --content-type text/plain --max-bytes 1024 --ttl 120)" || fail "init bad 失败"
ID_BAD="$(printf '%s' "$INIT_BAD" | json_get upload_id)"
URL_BAD="$(printf '%s' "$INIT_BAD" | json_get presigned_put)"
STAGING_BAD="$(printf '%s' "$INIT_BAD" | json_get staging_key)"
CODE="$(put_url "$URL_BAD" application/octet-stream 'wrong-type')"
[ "$CODE" = 400 ] || [ "$CODE" = 403 ] || fail "签名了 Content-Type 但发送不同类型返回 HTTP $CODE"
[ "$(object_code "$STAGING_BAD")" = 404 ] || fail "被拒绝的 PUT 不应创建对象"
flow cancel --upload-id "$ID_BAD" --form-token "$FORM_TOKEN" >/dev/null
echo "PRESIGN_NEGATIVE_OK"

# 5. 元数据校验拒绝：超过 max_bytes 时 complete 返回非零，状态 rejected 且 staging 删除。
INIT_REJ="$(flow init --user bob --form-token "$FORM_TOKEN" \
    --filename big.txt --content-type text/plain --max-bytes 5 --ttl 120)" || fail "init rejected 失败"
ID_REJ="$(printf '%s' "$INIT_REJ" | json_get upload_id)"
URL_REJ="$(printf '%s' "$INIT_REJ" | json_get presigned_put)"
STAGING_REJ="$(printf '%s' "$INIT_REJ" | json_get staging_key)"
CODE="$(put_url "$URL_REJ" text/plain 'this is longer than five bytes')"
[ "$CODE" = 200 ] || fail "超限上传 PUT 本身应成功以进入校验: HTTP $CODE"
REJECT_RC=0
REJECT_OUT="$(flow complete --upload-id "$ID_REJ" --form-token "$FORM_TOKEN")" || REJECT_RC=$?
[ "$REJECT_RC" != 0 ] || fail "超限文件 complete 应失败"
[ "$(printf '%s' "$REJECT_OUT" | json_get state)" = rejected ] || fail "超限文件未标记 rejected"
[ "$(printf '%s' "$REJECT_OUT" | json_get reason)" = too-large ] || fail "超限拒绝原因不对"
[ "$(object_code "$STAGING_REJ")" = 404 ] || fail "rejected 的 staging 对象没有删除"
echo "VALIDATION_REJECT_OK"

# 6. 取消：取消 uploaded 的 staging，重复取消幂等；删除后不可读。
INIT_C="$(flow init --user carol --form-token "$FORM_TOKEN" \
    --filename cancel.txt --content-type text/plain --max-bytes 1024 --ttl 120)" || fail "init cancel 失败"
ID_C="$(printf '%s' "$INIT_C" | json_get upload_id)"
URL_C="$(printf '%s' "$INIT_C" | json_get presigned_put)"
STAGING_C="$(printf '%s' "$INIT_C" | json_get staging_key)"
[ "$(put_url "$URL_C" text/plain 'cancel me')" = 200 ] || fail "cancel 用例 PUT 失败"
flow complete --upload-id "$ID_C" --form-token "$FORM_TOKEN" >/dev/null || fail "cancel 用例 complete 失败"
CANCEL_OUT="$(flow cancel --upload-id "$ID_C" --form-token "$FORM_TOKEN")" || fail "cancel 失败"
[ "$(printf '%s' "$CANCEL_OUT" | json_get state)" = deleted ] || fail "cancel 后状态不是 deleted"
[ "$(object_code "$STAGING_C")" = 404 ] || fail "cancel 后 staging 仍存在"
flow cancel --upload-id "$ID_C" --form-token "$FORM_TOKEN" >/dev/null || fail "重复 cancel 应幂等"
echo "CANCEL_OK"

# 7. 替换：旧文件先 uploaded，新文件 uploaded 后取消旧文件、提交新文件。
INIT_OLD="$(flow init --user dave --form-token "$FORM_TOKEN" \
    --filename old.txt --content-type text/plain --max-bytes 1024 --ttl 120)" || fail "init old 失败"
ID_OLD="$(printf '%s' "$INIT_OLD" | json_get upload_id)"
URL_OLD="$(printf '%s' "$INIT_OLD" | json_get presigned_put)"
STAGING_OLD="$(printf '%s' "$INIT_OLD" | json_get staging_key)"
[ "$(put_url "$URL_OLD" text/plain 'old file')" = 200 ] || fail "old PUT 失败"
flow complete --upload-id "$ID_OLD" --form-token "$FORM_TOKEN" >/dev/null || fail "old complete 失败"

INIT_NEW="$(flow init --user dave --form-token "$FORM_TOKEN" \
    --filename new.txt --content-type text/plain --max-bytes 1024 --ttl 120)" || fail "init new 失败"
ID_NEW="$(printf '%s' "$INIT_NEW" | json_get upload_id)"
URL_NEW="$(printf '%s' "$INIT_NEW" | json_get presigned_put)"
STAGING_NEW="$(printf '%s' "$INIT_NEW" | json_get staging_key)"
FINAL_NEW="$(printf '%s' "$INIT_NEW" | json_get final_key)"
[ "$(put_url "$URL_NEW" text/plain 'new file')" = 200 ] || fail "new PUT 失败"
flow complete --upload-id "$ID_NEW" --form-token "$FORM_TOKEN" >/dev/null || fail "new complete 失败"
flow cancel --upload-id "$ID_OLD" --form-token "$FORM_TOKEN" >/dev/null || fail "旧文件 cancel 失败"
flow commit --upload-id "$ID_NEW" --form-token "$FORM_TOKEN" >/dev/null || fail "新文件 commit 失败"
[ "$(object_code "$STAGING_OLD")" = 404 ] || fail "替换后旧 staging 仍存在"
[ "$(object_code "$STAGING_NEW")" = 404 ] || fail "新 staging commit 后仍存在"
[ "$(object_code "$FINAL_NEW")" = 200 ] || fail "新 final 不可读"
echo "REPLACE_OK"

# 8. 过期清理：uploaded 但未提交且过期的 staging 被 cleanup 删除，活跃/已提交对象保留。
INIT_EXP="$(flow init --user erin --form-token "$FORM_TOKEN" \
    --filename exp.txt --content-type text/plain --max-bytes 1024 --ttl 1)" || fail "init exp 失败"
ID_EXP="$(printf '%s' "$INIT_EXP" | json_get upload_id)"
URL_EXP="$(printf '%s' "$INIT_EXP" | json_get presigned_put)"
STAGING_EXP="$(printf '%s' "$INIT_EXP" | json_get staging_key)"
[ "$(put_url "$URL_EXP" text/plain 'expire me')" = 200 ] || fail "exp PUT 失败"
flow complete --upload-id "$ID_EXP" --form-token "$FORM_TOKEN" >/dev/null || fail "exp complete 失败"

INIT_ACTIVE="$(flow init --user erin --form-token "$FORM_TOKEN" \
    --filename active.txt --content-type text/plain --max-bytes 1024 --ttl 120)" || fail "init active 失败"
ID_ACTIVE="$(printf '%s' "$INIT_ACTIVE" | json_get upload_id)"
URL_ACTIVE="$(printf '%s' "$INIT_ACTIVE" | json_get presigned_put)"
STAGING_ACTIVE="$(printf '%s' "$INIT_ACTIVE" | json_get staging_key)"
[ "$(put_url "$URL_ACTIVE" text/plain 'keep me')" = 200 ] || fail "active PUT 失败"
flow complete --upload-id "$ID_ACTIVE" --form-token "$FORM_TOKEN" >/dev/null || fail "active complete 失败"

sleep 2
CLEAN_OUT="$(flow cleanup)" || fail "cleanup 失败"
DELETED="$(printf '%s' "$CLEAN_OUT" | json_get deleted)"
[ "$DELETED" -ge 1 ] || fail "cleanup 未删除过期 staging: $CLEAN_OUT"
[ "$(object_code "$STAGING_EXP")" = 404 ] || fail "过期 staging 未被删除"
[ "$(object_code "$STAGING_ACTIVE")" = 200 ] || fail "活跃 staging 被误删"
[ "$(object_code "$FINAL1")" = 200 ] || fail "committed final 被 cleanup 误删"
# 清理活跃对象，保持状态机收尾。
flow cancel --upload-id "$ID_ACTIVE" --form-token "$FORM_TOKEN" >/dev/null
echo "CLEANUP_OK"

kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
PID=""
for _ in $(seq 1 30); do
    port_in_use "$S3_PORT" || break
    sleep 0.2
done
if port_in_use "$S3_PORT"; then
    fail "停止后 S3 端口 $S3_PORT 仍在监听"
fi

AFTER_MANIFEST="$(manifest)"
if [ "$BEFORE_MANIFEST" != "$AFTER_MANIFEST" ]; then
    fail "安装树在启动前后发生变化（运行期文件必须在安装树外）"
fi

echo "s3=$S3_ENDPOINT bucket=$BUCKET cors_origin=$CORS_ORIGIN"
echo "RUSTFS_UPLOAD_TEST_OK"
