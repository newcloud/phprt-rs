#!/usr/bin/env bash
# 场景 1/2：GreatSQL 8.4，OCI Debian 13 / Fedora 43。
# 用法：s1.sh debian | s1.sh fedora
set -uo pipefail
WHICH="${1:-debian}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"

if [ "$WHICH" = debian ]; then
    TAG=s1
    IMAGE="docker.m.daocloud.io/library/debian:13"
    INSTANCE="${INSTANCE:-gh-greatsql-debian13}"
else
    TAG=s2
    IMAGE="${IMAGE:-fedora43}"
    INSTANCE="${INSTANCE:-gh-greatsql-fedora43}"
fi
ROOT="$BASE/$TAG"
INTERNAL="${INTERNAL:-/home/z/testphp/ldpath-internal/$TAG}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/$TAG}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/$TAG-install.log"
SAMPLE="$LOG_DIR/$TAG-env-samples.log"
DONE="$LOG_DIR/$TAG.sample.done"

fail=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fail=1; }

rm -rf "$ROOT"
if [[ "${FRESH:-0}" == 1 ]]; then chmod -R u+w "$INTERNAL" "$BUILD" 2>/dev/null || true; rm -rf "$INTERNAL" "$BUILD"; fi
mkdir -p "$ROOT" "$INTERNAL" "$BUILD" "$LOG_DIR"
ln -s "$REPO/packages" "$ROOT/packages"
ln -s "$REPO/bundles" "$ROOT/bundles"
ln -s "$INTERNAL" "$ROOT/.phprt"
cat >"$ROOT/phprt.toml" <<TOML
download_dir = "/home/z/testphp/downloads"
local_internal_dir = "$INTERNAL"
local_build_dir = "$BUILD"
parallel = 8
enable_github_proxy_download = "enable"
dependency_layout = "product-local"
TOML

rm -f "$SAMPLE" "$DONE"
if [ "${SKIP_INSTALL:-0}" = 1 ]; then
    # 复用本次已经构建好的日志和安装树（只重跑验证；避免删除运行实例的当前工作目录）。
    LOG="$LOG_DIR/$TAG-install-build.log"
    [ -f "$LOG" ] || LOG="$LOG_DIR/$TAG-install.log"
    if [ ! -f "$LOG" ]; then
        bad "SKIP_INSTALL 找不到可复用的构建日志（$LOG_DIR/$TAG-install*.log）"
        exit 1
    fi
    ok "跳过 install，复用 $LOG"
else
    (
        while [ ! -f "$DONE" ]; do
            for name in make cmake gcc g++ cc1 cc1plus sh; do
                for p in $(pgrep -x "$name" 2>/dev/null); do
                    line=$( { tr '\0' '\n' < "/proc/$p/environ"; } 2>/dev/null | grep '^LD_LIBRARY_PATH=.' || true)
                    case "$line" in
                        *"$INTERNAL"*) printf '%s %s\n' "$name" "$line" >>"$SAMPLE" ;;
                    esac
                done
            done
            sleep 0.2
        done
    ) &
    sampler=$!

    "$PHPRT" --root "$ROOT" install greatsql@8.4 --image "$IMAGE" --instance "$INSTANCE" \
        --no-refresh --ui plain --parallel 8 >"$LOG" 2>&1
    rc=$?
    touch "$DONE"
    wait "$sampler" 2>/dev/null || true
    if [ $rc -ne 0 ]; then
        bad "install 失败（rc=$rc），见 $LOG"
        tail -60 "$LOG"
        exit 1
    fi
    ok "install 成功"
fi

warn_count=$(grep -c 'no version information available' "$LOG" || true)
if [ "$warn_count" = 0 ]; then
    ok "构建日志无 no version information available"
else
    bad "构建日志出现 $warn_count 次 no version information available"
    grep 'no version information available' "$LOG" | head -10
fi

TREE="$ROOT/.phprt/greatsql-8.4.4-5"
[ -x "$TREE/bin/mysqld" ] || { bad "缺少 mysqld"; exit 1; }

# 产品树不得残留指向 opt 的绝对 rpath（含 lib/private、lib/plugin）。
abs_rpath="$LOG_DIR/$TAG-opt-rpath.txt"
: >"$abs_rpath"
while IFS= read -r -d '' file; do
    [ -L "$file" ] && continue
    magic=$(head -c 4 "$file" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    [ "$magic" = "7f454c46" ] || continue
    line=$(readelf -d "$file" 2>/dev/null | grep -E 'RPATH|RUNPATH' | grep -F "$INTERNAL" || true)
    [ -n "$line" ] && printf '%s: %s\n' "$file" "$line" >>"$abs_rpath"
done < <(find "$INTERNAL/greatsql-8.4.4-5" -type f -print0)
if [ -s "$abs_rpath" ]; then bad "安装树残留指向 opt 的 rpath，见 $abs_rpath"; else ok "安装树无 opt 绝对 rpath"; fi

# GreatSQL 运行时验证：版本、初始化、启动、建库建表读写、正常关闭。
run_verify() {
    local tree="$INTERNAL/greatsql-8.4.4-5"
    local bin="$tree/bin"
    local run="$BASE/greatsql-run-$TAG"
    local sock="$run/mysql.sock"
    local ver libs out pid ready
    ver=$("$bin/mysqld" --version) || return 1
    echo "$ver"
    grep -q 'Ver 8.4.4-5' <<<"$ver" || return 1
    grep -q 'GreatSQL' <<<"$ver" || return 1
    libs=$(ldd "$bin/mysqld") || return 1
    grep -qF "libssl.so.3 => $bin/../lib/private/libssl.so.3" <<<"$libs" || return 1
    grep -qF "libaio.so.1 => $bin/../lib/phprt/libaio.so.1" <<<"$libs" || return 1
    libs=$(ldd "$bin/mysql") || return 1
    grep -qF "libncurses.so.6 => $bin/../lib/phprt/libncurses.so.6" <<<"$libs" || return 1
    rm -rf "$run"
    mkdir -p "$run/data"
    "$bin/mysqld" --no-defaults --basedir="$tree" --datadir="$run/data" \
        --initialize-insecure --log-error="$run/init.err" || return 1
    "$bin/mysqld" --no-defaults --basedir="$tree" --datadir="$run/data" \
        --socket="$sock" --pid-file="$run/mysqld.pid" --log-error="$run/run.err" \
        --skip-networking --mysqlx=OFF &
    pid=$!
    ready=0
    for _ in $(seq 120); do
        if [ -S "$sock" ]; then ready=1; break; fi
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.5
    done
    if [ "$ready" != 1 ]; then kill "$pid" 2>/dev/null || true; return 1; fi
    out=$("$bin/mysql" --no-defaults -uroot --socket="$sock" -N -e "
        SELECT VERSION(), @@version_comment;
        CREATE DATABASE greatsql_test;
        CREATE TABLE greatsql_test.t (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB;
        INSERT INTO greatsql_test.t VALUES (1, 'hello');
        SELECT v FROM greatsql_test.t WHERE id = 1;
        SELECT ENGINE FROM information_schema.ENGINES
          WHERE ENGINE = 'InnoDB' AND SUPPORT IN ('DEFAULT', 'YES');
    ") || { kill "$pid" 2>/dev/null || true; return 1; }
    echo "$out"
    grep -q '^8.4.4-5' <<<"$out" || return 1
    grep -q 'GreatSQL' <<<"$out" || return 1
    grep -qx hello <<<"$out" || return 1
    grep -qx InnoDB <<<"$out" || return 1
    "$bin/mysqladmin" --no-defaults -uroot --socket="$sock" shutdown || return 1
    wait "$pid" || true
    return 0
}
if run_verify >"$LOG_DIR/$TAG-runtime.log" 2>&1; then
    ok "GreatSQL 运行时验证通过（见 $TAG-runtime.log）"
else
    bad "GreatSQL 运行时验证失败（见 $TAG-runtime.log）"
    tail -30 "$LOG_DIR/$TAG-runtime.log"
fi

if grep -qF "$INTERNAL" "$SAMPLE" 2>/dev/null; then
    bad "构建子进程的 LD_LIBRARY_PATH 含本次构建 opt/树路径，见 $SAMPLE"
    cat "$SAMPLE"
else
    ok "构建子进程的 LD_LIBRARY_PATH 未出现本次构建路径"
fi

[ $fail -eq 0 ] && echo "PASS $TAG" || echo "FAIL $TAG"
exit $fail
