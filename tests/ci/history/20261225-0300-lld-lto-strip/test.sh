#!/usr/bin/env bash
# lld 进 Linker 能力表 + LTO 静态库 strip（保留 LTO 段）：
# Fedora 43 / Debian 13 构建实例里 nginx 用 Clang + lld + 两个作用域 LTO，Fedora 再测 GCC + lld。
# 容器自动装 lld（images.toml 的 ld.lld 映射）；包源走 TUNA 镜像。
set -uo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-/home/z/.cargo/target/release/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/lld-lto}"
rc=0
run_case() {
    local label="$1" image="$2"; shift 2
    local root="$WORK/$label"
    "$BIN" --root "$root" buildimages rm-instance --force "lld-$label" >/dev/null 2>&1 || true
    rm -rf "$root"; mkdir -p "$root"
    ln -s "$REPO/packages" "$root/packages"; ln -s "$REPO/bundles" "$root/bundles"
    printf 'package_mirror_enable = "enable"\n\n[package_mirror]\napt = "https://mirrors.tuna.tsinghua.edu.cn"\ndnf = "https://mirrors.tuna.tsinghua.edu.cn"\n' > "$root/phprt.toml"
    "$BIN" --root "$root" --download-dir "$DOWNLOADS" --build-dir "$root/build" --parallel 8 \
        install nginx@1.31 --image "$image" --instance-name "lld-$label" \
        --linker lld "$@" > "$root/install.log" 2>&1
    local status=$?
    local nginx="$root/.phprt/nginx-1.31.11/sbin/nginx"
    local built=$("$nginx" -V 2>&1 | grep -o 'built by .*' || true)
    local linker=$(readelf -p .comment "$nginx" 2>/dev/null | grep -oE 'Linker: ([A-Za-z]+ )?LLD [0-9.]+' | head -1)
    local lto_a=0 dbg_a=0
    for a in "$root"/.phprt/opt/*/lib/*.a; do
        [ -f "$a" ] || continue
        # 不用 grep -q：pipefail 下提前退出会让 readelf 收到 SIGPIPE，管道判失败。
        local sections; sections=$(readelf -S "$a" 2>/dev/null)
        grep -qE '\.llvm\.lto|\.gnu\.lto_' <<<"$sections" && lto_a=$((lto_a+1))
        grep -q '\.debug_info' <<<"$sections" && dbg_a=$((dbg_a+1))
    done
    if [ $status -eq 0 ] && [ -n "$built" ] && [ -n "$linker" ]; then
        echo "PASS $label $built; $linker; 静态库带 LTO 段 $lto_a 个, 带调试信息 $dbg_a 个"
    else
        echo "FAIL $label status=$status linker='$linker' (log: $root/install.log)"; tail -15 "$root/install.log"; rc=1
    fi
}
CASES="${CASES:-fedora43-clang debian13-clang fedora43-gcc}"
want() { case " $CASES " in *" $1 "*) return 0 ;; esac; return 1; }
want fedora43-clang && run_case fedora43-clang quay.io/fedora/fedora:43 --toolchain clang --lto --lto-build-environment
want debian13-clang && run_case debian13-clang docker.m.daocloud.io/library/debian:13 --toolchain clang --lto --lto-build-environment
# GCC 的 LTO 不能用 lld（lld 不消费 GIMPLE）：GCC + lld 只测非 LTO，并单独验证报错。
want fedora43-gcc && run_case fedora43-gcc quay.io/fedora/fedora:43 --toolchain gcc --no-lto --no-lto-build-environment
gcc_lto_err=$("$BIN" --root "$WORK/fedora43-gcc" plan nginx@1.31 --linker lld --toolchain gcc --lto 2>&1)
if grep -qE "只允许 Linker|没有可用的 Linker" <<<"$gcc_lto_err"; then
    echo "PASS gcc+lld+lto 解析期报错"
else
    echo "FAIL gcc+lld+lto 没有报错"; rc=1
fi
exit $rc
