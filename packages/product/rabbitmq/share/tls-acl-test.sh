#!/usr/bin/env bash
# RabbitMQ 4.4 TLS 与用户/VHost/队列权限测试。
#
# 用临时 openssl 生成 CA 和服务端证书，启用 TLS-only 监听；验证 PHP amqp 扩展通过 CA
# 校验收发消息、独立用户和 vhost/队列权限放行与拒绝、错误 CA 被拒绝；可选验证 guest
# 从非回环地址被拒绝。退出时停止节点、清理本次 epmd 和临时目录并比对安装树清单。
#
# 环境变量：
#   RABBITMQ_TREE   RabbitMQ 安装树，默认 <repo>/.phprt/rabbitmq-4.4.2
#   PHP_BIN         带 amqp 扩展的 PHP，默认 PATH 里的 php
#   WORK            临时目录，默认 /tmp/opencode/rabbitmq-tls-acl-test
#   TLS_BIND        TLS 监听地址，默认 127.0.0.1；测试远程 guest 时可设 0.0.0.0
#   TLS_PORT        TLS AMQP 端口，默认 16939
#   DIST_PORT       Erlang 分布端口，默认 26939
#   EPMD_PORT       本次测试专用 epmd 端口，默认 14399
#   REMOTE_HOST     可选：TLS_BIND 不是 127.0.0.1 时用于测试 guest 非回环访问的地址
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${RABBITMQ_TREE:-$REPO/.phprt/rabbitmq-4.4.2}"
PHP_BIN="${PHP_BIN:-php}"
WORK="${WORK:-/tmp/opencode/rabbitmq-tls-acl-test}"
TLS_BIND="${TLS_BIND:-127.0.0.1}"
TLS_PORT="${TLS_PORT:-16939}"
DIST_PORT="${DIST_PORT:-26939}"
EPMD_PORT="${EPMD_PORT:-14399}"
REMOTE_HOST="${REMOTE_HOST:-}"

command -v erl >/dev/null 2>&1 || {
    echo "缺少 erl（RabbitMQ 4.4 运行需要 Erlang/OTP 27.0～29.x）" >&2
    exit 1
}
ERL_OTP="$(erl -noshell -eval 'io:format("~s", [erlang:system_info(otp_release)]), halt().' 2>/dev/null)" || {
    echo "运行 erl 查询 Erlang 版本失败" >&2
    exit 1
}
case "$ERL_OTP" in
    27|28|29) ;;
    *)
        echo "Erlang/OTP 版本=$ERL_OTP 不在 RabbitMQ 4.4 支持范围 27～29 内" >&2
        exit 1
        ;;
esac
command -v epmd >/dev/null 2>&1 || { echo "缺少 epmd（随 Erlang/OTP 提供）" >&2; exit 1; }
command -v openssl >/dev/null 2>&1 || { echo "缺少 openssl（用于生成临时测试证书）" >&2; exit 1; }

[ -d "$TREE" ] || {
    echo "缺少安装树 $TREE（设置 RABBITMQ_TREE 或先 phprt install rabbitmq@4.4）" >&2
    exit 1
}
TREE="$(cd "$TREE" && pwd -P)"
for f in sbin/rabbitmq-server sbin/rabbitmqctl; do
    [ -x "$TREE/$f" ] || {
        echo "缺少 $TREE/$f（设置 RABBITMQ_TREE 或先 phprt install rabbitmq@4.4）" >&2
        exit 1
    }
done

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("amqp") ? 0 : 1);' >/dev/null 2>&1 || {
    echo "PHP 缺少 amqp 扩展: $PHP_BIN（用 PHP_BIN 指定已带该扩展的 PHP）" >&2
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
for port in "$TLS_PORT" "$DIST_PORT" "$EPMD_PORT"; do
    if port_in_use "$port"; then
        echo "127.0.0.1:$port 已被占用，换一个端口再测" >&2
        exit 1
    fi
done

rm -rf "$WORK"
mkdir -p \
    "$WORK/home" \
    "$WORK/etc/conf.d" \
    "$WORK/log" \
    "$WORK/mnesia" \
    "$WORK/plugins-expand" \
    "$WORK/tls"

openssl req -x509 -newkey rsa:2048 -nodes \
    -keyout "$WORK/tls/ca.key" -out "$WORK/tls/ca.crt" -days 1 \
    -subj "/CN=phprt-rabbitmq-test-ca" \
    -addext "basicConstraints=critical,CA:TRUE" \
    -addext "keyUsage=critical,keyCertSign,cRLSign" >/dev/null 2>&1
openssl req -x509 -newkey rsa:2048 -nodes \
    -keyout "$WORK/tls/wrong-ca.key" -out "$WORK/tls/wrong-ca.crt" -days 1 \
    -subj "/CN=phprt-rabbitmq-test-wrong-ca" \
    -addext "basicConstraints=critical,CA:TRUE" \
    -addext "keyUsage=critical,keyCertSign,cRLSign" >/dev/null 2>&1
cat > "$WORK/tls/server.ext" <<'EOF'
subjectAltName=DNS:localhost,IP:127.0.0.1
extendedKeyUsage=serverAuth
keyUsage=digitalSignature,keyEncipherment
EOF
openssl req -newkey rsa:2048 -nodes \
    -keyout "$WORK/tls/server.key" -out "$WORK/tls/server.csr" \
    -subj "/CN=localhost" >/dev/null 2>&1
openssl x509 -req -in "$WORK/tls/server.csr" \
    -CA "$WORK/tls/ca.crt" -CAkey "$WORK/tls/ca.key" -CAcreateserial \
    -out "$WORK/tls/server.crt" -days 1 -extfile "$WORK/tls/server.ext" >/dev/null 2>&1
chmod 600 "$WORK/tls/server.key"

printf '[].\n' > "$WORK/etc/enabled_plugins"
cat > "$WORK/etc/rabbitmq.conf" <<EOF
listeners.tcp = none
listeners.ssl.default = $TLS_BIND:$TLS_PORT
ssl_options.cacertfile = $WORK/tls/ca.crt
ssl_options.certfile = $WORK/tls/server.crt
ssl_options.keyfile = $WORK/tls/server.key
ssl_options.verify = verify_peer
ssl_options.fail_if_no_peer_cert = false
distribution.listener.interface = 127.0.0.1
distribution.listener.port_range.min = $DIST_PORT
distribution.listener.port_range.max = $DIST_PORT
EOF

NODE="rabbit_tls_$$@localhost"
CTL="$TREE/sbin/rabbitmqctl"
unset ERL_LIBS ERL_FLAGS
export HOME="$WORK/home"
export LANG=C.UTF-8
export RABBITMQ_NODENAME="$NODE"
export RABBITMQ_CONF_ENV_FILE="$WORK/etc/rabbitmq-env.conf"
export RABBITMQ_CONFIG_FILE="$WORK/etc/rabbitmq.conf"
export RABBITMQ_CONFIG_FILES="$WORK/etc/conf.d"
export RABBITMQ_ADVANCED_CONFIG_FILE="$WORK/etc/advanced.config"
export RABBITMQ_ENABLED_PLUGINS_FILE="$WORK/etc/enabled_plugins"
export RABBITMQ_LOG_BASE="$WORK/log"
export RABBITMQ_MNESIA_BASE="$WORK/mnesia"
export RABBITMQ_MNESIA_DIR="$WORK/mnesia/$NODE"
export RABBITMQ_FEATURE_FLAGS_FILE="$WORK/mnesia/$NODE-feature_flags"
export RABBITMQ_PID_FILE="$WORK/rabbitmq.pid"
export RABBITMQ_PLUGINS_DIR="$TREE/plugins"
export RABBITMQ_PLUGINS_EXPAND_DIR="$WORK/plugins-expand"
export ERL_EPMD_PORT="$EPMD_PORT"
export ERL_EPMD_ADDRESS=127.0.0.1

manifest() {
    (
        cd "$TREE"
        find . -printf '%y %p %l\n' | LC_ALL=C sort
        find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    )
}

BEFORE_MANIFEST="$(manifest)"
SERVER_PID=""
STARTED=0

stop_node() {
    local rc=0
    if [ "$STARTED" = 1 ]; then
        timeout 20 "$CTL" shutdown >"$WORK/shutdown.log" 2>&1 || true
        for _ in $(seq 1 50); do
            kill -0 "$SERVER_PID" 2>/dev/null || break
            sleep 0.2
        done
        if kill -0 "$SERVER_PID" 2>/dev/null; then
            local node_pid
            node_pid="$(cat "$WORK/rabbitmq.pid" 2>/dev/null || true)"
            if [ -n "$node_pid" ] && kill -0 "$node_pid" 2>/dev/null; then
                kill -TERM "$node_pid" 2>/dev/null || true
            fi
            kill -TERM "$SERVER_PID" 2>/dev/null || true
            sleep 1
            if kill -0 "$SERVER_PID" 2>/dev/null; then
                kill -KILL "$SERVER_PID" 2>/dev/null || true
                rc=1
            fi
        fi
        wait "$SERVER_PID" 2>/dev/null || true
        STARTED=0
    fi
    ERL_EPMD_PORT="$EPMD_PORT" epmd -kill >/dev/null 2>&1 || true
    for _ in $(seq 1 20); do
        port_in_use "$EPMD_PORT" || break
        sleep 0.1
    done
    if port_in_use "$EPMD_PORT"; then
        echo "自定义端口 $EPMD_PORT 的 epmd 未退出" >&2
        rc=1
    fi
    return "$rc"
}

cleanup() {
    local status=$?
    set +e
    stop_node
    if [ "$status" -ne 0 ] && [ -d "$WORK" ]; then
        echo "--- server.log（最后 80 行）---" >&2
        tail -80 "$WORK/server.log" 2>/dev/null >&2
        if [ -f "$WORK/log/$NODE.log" ]; then
            echo "--- $WORK/log/$NODE.log（最后 80 行）---" >&2
            tail -80 "$WORK/log/$NODE.log" >&2
        fi
    fi
    rm -rf "$WORK"
    exit "$status"
}
trap cleanup EXIT

"$TREE/sbin/rabbitmq-server" >"$WORK/server.log" 2>&1 &
SERVER_PID=$!
STARTED=1

READY=0
DEADLINE=$((SECONDS + 60))
while [ "$SECONDS" -lt "$DEADLINE" ]; do
    if timeout 5 "$CTL" status >"$WORK/status.log" 2>&1; then
        READY=1
        break
    fi
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then
        echo "rabbitmq-server 提前退出；日志：" >&2
        tail -80 "$WORK/server.log" >&2
        exit 1
    fi
    sleep 0.5
done
if [ "$READY" != 1 ]; then
    echo "RabbitMQ 未在 60 秒内就绪；日志：" >&2
    tail -80 "$WORK/server.log" >&2
    exit 1
fi

"$CTL" add_user phprt_tls s3cret >/dev/null
"$CTL" add_vhost /phprt-test >/dev/null
"$CTL" set_permissions -p /phprt-test phprt_tls '^phprt_amqp_' '.*' '.*' >/dev/null

run_php_env() {
    local host="$1" user="$2" password="$3" vhost="$4" queue="$5" ca="$6" verify="$7"
    AMQP_HOST="$host" \
    AMQP_PORT="$TLS_PORT" \
    AMQP_USER="$user" \
    AMQP_PASSWORD="$password" \
    AMQP_VHOST="$vhost" \
    AMQP_QUEUE="$queue" \
    AMQP_CA_CERT="$ca" \
    AMQP_VERIFY="$verify" \
        "$PHP_BIN" "$HERE/amqp-smoke.php"
}

smoke_ok() {
    local label="$1"
    shift
    local out
    if ! out="$("$@" 2>&1)"; then
        echo "$label 失败：" >&2
        echo "$out" >&2
        exit 1
    fi
    echo "$label: $out"
}

smoke_fail() {
    local label="$1"
    shift
    local out
    if out="$("$@" 2>&1)"; then
        echo "$label 预期失败但成功：" >&2
        echo "$out" >&2
        exit 1
    fi
    echo "$label=denied"
}

Q_GUEST="phprt_amqp_tls_guest_${$}_${RANDOM}"
Q_USER="phprt_amqp_tls_user_${$}_${RANDOM}"
Q_DENY="phprt_denied_${$}_${RANDOM}"

smoke_ok tls_guest_localhost \
    run_php_env localhost guest guest / "$Q_GUEST" "$WORK/tls/ca.crt" 1
smoke_ok tls_acl_allowed \
    run_php_env localhost phprt_tls s3cret /phprt-test "$Q_USER" "$WORK/tls/ca.crt" 1
smoke_fail acl_denied_vhost \
    run_php_env localhost phprt_tls s3cret / "$Q_USER" "$WORK/tls/ca.crt" 1
smoke_fail acl_denied_queue \
    run_php_env localhost phprt_tls s3cret /phprt-test "$Q_DENY" "$WORK/tls/ca.crt" 1
smoke_fail tls_wrong_ca \
    run_php_env localhost phprt_tls s3cret /phprt-test "$Q_USER" "$WORK/tls/wrong-ca.crt" 1

if [ "$TLS_BIND" != "127.0.0.1" ]; then
    if [ -z "$REMOTE_HOST" ]; then
        REMOTE_HOST="$("$PHP_BIN" -r 'echo gethostbyname(gethostname());' 2>/dev/null || true)"
    fi
    if [ -n "$REMOTE_HOST" ] && [ "$REMOTE_HOST" != "localhost" ]; then
        smoke_fail guest_remote_denied \
            run_php_env "$REMOTE_HOST" guest guest / "phprt_amqp_tls_remote_${$}_${RANDOM}" \
            "$WORK/tls/ca.crt" 0
    fi
fi

stop_node

AFTER_MANIFEST="$(manifest)"
if [ "$BEFORE_MANIFEST" != "$AFTER_MANIFEST" ]; then
    echo "安装树在 TLS/ACL 测试前后发生变化（运行期文件必须在安装树外）" >&2
    exit 1
fi

echo "tls_port=$TLS_PORT bind=$TLS_BIND user=phprt_tls vhost=/phprt-test"
echo "RABBITMQ_TLS_ACL_TEST_OK"
