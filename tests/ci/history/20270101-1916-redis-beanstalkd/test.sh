#!/usr/bin/env bash
# Redis 7.4 / 8.12 与 Beanstalkd 1.13 产品构建、feature 开关和运行烟测。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
RUN=/tmp/opencode/redis-beanstalk-smoke

cd "$ROOT"

mkdir -p /tmp/opencode

"$P" install beanstalkd@1.13 --log-batch redis-beanstalkd >/tmp/opencode/install-beanstalkd.log 2>&1
"$P" install redis@7.4 --log-batch redis-beanstalkd >/tmp/opencode/install-redis74.log 2>&1
"$P" install redis@8.12 --log-batch redis-beanstalkd >/tmp/opencode/install-redis812.log 2>&1

rm -rf "$RUN"
mkdir -p "$RUN/binlog"

# --- Beanstalkd ---
BT="$ROOT/.phprt/beanstalkd-1.13/bin/beanstalkd"
"$BT" -v | grep -q 'beanstalkd 1.13'
"$BT" -l 127.0.0.1 -p 11333 -b "$RUN/binlog" >"$RUN/beanstalkd.log" 2>&1 &
bpid=$!
python3 - <<'PY'
import socket, time
for _ in range(50):
    try:
        s = socket.create_connection(("127.0.0.1", 11333), timeout=1)
        break
    except OSError:
        time.sleep(0.1)
else:
    raise SystemExit("beanstalkd did not start")
f = s.makefile("rwb", buffering=0)
f.write(b"put 0 0 10 5\r\nhello\r\n")
line = f.readline().decode()
assert line.startswith("INSERTED "), line
jid = line.split()[1]
f.write(b"reserve-with-timeout 1\r\n")
line = f.readline().decode()
assert line == f"RESERVED {jid} 5\r\n", line
body = f.read(7)
assert body == b"hello\r\n", body
f.write(f"delete {jid}\r\n".encode())
assert f.readline() == b"DELETED\r\n"
f.write(b"quit\r\n")
s.close()
PY
kill "$bpid"; wait "$bpid" 2>/dev/null || true
# 带 binlog 重启
"$BT" -l 127.0.0.1 -p 11333 -b "$RUN/binlog" >"$RUN/beanstalkd2.log" 2>&1 &
bpid=$!
python3 - <<'PY'
import socket, time
for _ in range(50):
    try:
        s = socket.create_connection(("127.0.0.1", 11333), timeout=1)
        break
    except OSError:
        time.sleep(0.1)
else:
    raise SystemExit("beanstalkd did not restart")
s.sendall(b"stats\r\n")
assert s.recv(4096).startswith(b"OK ")
s.close()
PY
kill "$bpid"; wait "$bpid" 2>/dev/null || true
echo "beanstalkd OK"

# --- Redis TLS 证书（宿主没有 openssl 命令，用 certtool 生成自签证书） ---
cat >"$RUN/cert.tpl" <<'EOF'
cn = "localhost"
dns_name = "localhost"
ip_address = "127.0.0.1"
expiration_days = 1
signing_key
encryption_key
tls_www_server
EOF
certtool --generate-privkey --outfile "$RUN/server.key" >/dev/null 2>&1
certtool --generate-self-signed --load-privkey "$RUN/server.key" \
    --outfile "$RUN/server.crt" --template "$RUN/cert.tpl" >/dev/null 2>&1

# --- Redis 7.4 / 8.12 ---
for pair in "7.4.12 16379" "8.12.2 16380"; do
    set -- $pair
    ver=$1
    port=$2
    T="$ROOT/.phprt/redis-$ver"
    "$T/bin/redis-server" --version | grep -q "v=$ver .*malloc=jemalloc"
    ldd "$T/bin/redis-server" | grep -q "libssl.so.3 => $T/bin/../lib/phprt/libssl.so.3"
    ldd "$T/bin/redis-server" | grep -q "libcrypto.so.3 => $T/bin/../lib/phprt/libcrypto.so.3"

    "$T/bin/redis-server" --port "$port" --bind 127.0.0.1 --save "" --appendonly no \
        --dir "$RUN" >"$RUN/redis-$ver.log" 2>&1 &
    rpid=$!
    for _ in $(seq 1 50); do
        "$T/bin/redis-cli" -p "$port" ping 2>/dev/null | grep -x PONG >/dev/null && break
        sleep 0.1
    done
    "$T/bin/redis-cli" -p "$port" ping | grep -x PONG
    "$T/bin/redis-cli" -p "$port" set smoke hello | grep -x OK
    "$T/bin/redis-cli" -p "$port" get smoke | grep -x hello
    "$T/bin/redis-cli" -p "$port" info server | grep -a "redis_version:$ver" >/dev/null
    kill "$rpid"; wait "$rpid" 2>/dev/null || true

    tls_port=$((port + 100))
    "$T/bin/redis-server" --port 0 --tls-port "$tls_port" --bind 127.0.0.1 \
        --save "" --appendonly no --dir "$RUN" \
        --tls-cert-file "$RUN/server.crt" --tls-key-file "$RUN/server.key" \
        --tls-ca-cert-file "$RUN/server.crt" --tls-auth-clients no \
        >"$RUN/redis-$ver-tls.log" 2>&1 &
    rpid=$!
    for _ in $(seq 1 50); do
        "$T/bin/redis-cli" --tls --cacert "$RUN/server.crt" -h 127.0.0.1 -p "$tls_port" ping 2>/dev/null \
            | grep -x PONG >/dev/null && break
        sleep 0.1
    done
    "$T/bin/redis-cli" --tls --cacert "$RUN/server.crt" -h 127.0.0.1 -p "$tls_port" ping | grep -x PONG
    "$T/bin/redis-cli" --tls --cacert "$RUN/server.crt" -h 127.0.0.1 -p "$tls_port" set tls-smoke ok | grep -x OK
    "$T/bin/redis-cli" --tls --cacert "$RUN/server.crt" -h 127.0.0.1 -p "$tls_port" get tls-smoke | grep -x ok
    kill "$rpid"; wait "$rpid" 2>/dev/null || true
    echo "redis $ver OK"
done

# --- feature 关闭：不引入 openssl，参数切到 libc / no-tls ---
PLAN=$("$P" plan redis@8.12 --feature=-tls --feature=-jemalloc)
printf '%s\n' "$PLAN" | grep -q 'configure  libc'
printf '%s\n' "$PLAN" | grep -q 'configure  no-tls'
! printf '%s\n' "$PLAN" | grep -q 'dep:openssl'

echo SMOKE_OK
