#!/usr/bin/env bash
# 构建 Linux x86_64 预编译发行包。唯一入口，本地和 CI 共用。
set -Eeuo pipefail

TARGET=x86_64-unknown-linux-gnu
SCRIPT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO_ROOT=$(cd "$SCRIPT_DIR/.." && pwd)
OUTPUT=""
SPLIT_PACKAGES=0

usage() {
    cat <<'EOF'
用法: scripts/package.sh [--split-packages] [--target x86_64-unknown-linux-gnu] [--output <目录>]

  --split-packages  拆成主程序包与 Package 资源包：主包保留共享配置和 bundles/，
                    资源包含 packages/ 下各 Package 目录；默认仍输出单个完整包
  --target          只接受 x86_64-unknown-linux-gnu
  --output          输出目录，相对当前目录解析；默认 <repo>/dist
  -h, --help        显示本帮助
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --split-packages)
            SPLIT_PACKAGES=1
            shift
            ;;
        --target)
            [[ $# -ge 2 ]] || { echo "error: --target 缺少参数" >&2; exit 2; }
            TARGET=$2
            shift 2
            ;;
        --output)
            [[ $# -ge 2 ]] || { echo "error: --output 缺少参数" >&2; exit 2; }
            OUTPUT=$2
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: 未知参数 $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ "$TARGET" != "x86_64-unknown-linux-gnu" ]]; then
    echo "error: 只支持 x86_64-unknown-linux-gnu，不做交叉编译；收到 $TARGET" >&2
    exit 1
fi

for cmd in cargo rustc tar gzip sha256sum python3; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "error: 缺少命令 $cmd" >&2
        exit 1
    fi
done

if [[ "$(uname -s)" != "Linux" || "$(uname -m)" != "x86_64" ]]; then
    echo "error: 需要在 Linux x86_64 上原生构建" >&2
    exit 1
fi
host=$(rustc -vV | sed -n 's/^host: //p')
if [[ "$host" != "$TARGET" ]]; then
    echo "error: rustc host 是 $host，需要在该平台上原生构建" >&2
    exit 1
fi
if ! tar --version | head -n 1 | grep -q 'GNU tar'; then
    echo "error: 需要 GNU tar（用到 --sort=name / --mtime）" >&2
    exit 1
fi
if [[ ! -f "$REPO_ROOT/Cargo.lock" ]]; then
    echo "error: 找不到 Cargo.lock，--locked 无法使用" >&2
    exit 1
fi

if [[ -z "${SOURCE_DATE_EPOCH:-}" ]]; then
    if ! command -v git >/dev/null 2>&1; then
        echo "error: 未设置 SOURCE_DATE_EPOCH，且找不到 git" >&2
        exit 1
    fi
    if ! SOURCE_DATE_EPOCH=$(git -C "$REPO_ROOT" log -1 --format=%ct 2>/dev/null); then
        echo "error: 未设置 SOURCE_DATE_EPOCH，且当前目录不是 git 仓库" >&2
        exit 1
    fi
fi

if [[ -z "$OUTPUT" ]]; then
    OUTPUT="$REPO_ROOT/dist"
fi
mkdir -p "$OUTPUT"
OUTPUT=$(cd "$OUTPUT" && pwd)

pkgid=$(cargo pkgid -p phprt)
version=${pkgid##*@}
if [[ -z "$version" || "$version" == "$pkgid" ]]; then
    echo "error: 无法从 cargo pkgid 解析版本：$pkgid" >&2
    exit 1
fi

target_dir=$(cargo metadata --format-version 1 --no-deps \
    | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')

cargo build --locked --release --target "$TARGET" -p phprt

bin="$target_dir/$TARGET/release/phprt"
if [[ ! -x "$bin" ]]; then
    echo "error: 构建产物不存在或不可执行：$bin" >&2
    exit 1
fi

make_archive() {
    local root_dir="$1"
    local archive_name="$2"
    local parent
    parent=$(dirname "$root_dir")

    find "$root_dir" -type d -exec chmod 0755 {} +
    find "$root_dir" -type f -exec chmod 0644 {} +
    if [[ -f "$root_dir/phprt" ]]; then
        chmod 0755 "$root_dir/phprt"
    fi

    local tmp_tgz
    tmp_tgz=$(mktemp "$OUTPUT/.$archive_name.tar.gz.XXXXXX")
    tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" \
        --owner=0 --group=0 --numeric-owner --format=gnu \
        -C "$parent" -cf - "$(basename "$root_dir")" | gzip -9n > "$tmp_tgz"
    chmod 0644 "$tmp_tgz"
    mv -f "$tmp_tgz" "$OUTPUT/$archive_name.tar.gz"

    local tmp_sha
    tmp_sha=$(mktemp "$OUTPUT/.$archive_name.tar.gz.sha256.XXXXXX")
    (
        cd "$OUTPUT"
        sha256sum "$archive_name.tar.gz" > "$tmp_sha"
    )
    chmod 0644 "$tmp_sha"
    mv -f "$tmp_sha" "$OUTPUT/$archive_name.tar.gz.sha256"

    printf '%s\n' "$OUTPUT/$archive_name.tar.gz" "$OUTPUT/$archive_name.tar.gz.sha256"
}

NAME="phprt-$version-$TARGET"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pkg="$tmp/main/$NAME"
mkdir -p "$pkg"

install -m 0755 "$bin" "$pkg/phprt"
install -m 0644 "$REPO_ROOT/phprt.toml" "$pkg/phprt.toml"
install -m 0644 "$REPO_ROOT/LICENSE" "$pkg/LICENSE"
if [[ "$SPLIT_PACKAGES" -eq 1 ]]; then
    # 共享配置和 bundles/ 归主包；packages/ 下的各 Package 目录进资源包。
    mkdir -p "$pkg/packages"
    install -m 0644 "$REPO_ROOT/packages/defs.star" "$pkg/packages/defs.star"
    install -m 0644 "$REPO_ROOT/packages/toolchain.toml" "$pkg/packages/toolchain.toml"
    install -m 0644 "$REPO_ROOT/packages/buildflow.toml" "$pkg/packages/buildflow.toml"
    install -m 0644 "$REPO_ROOT/packages/images.toml" "$pkg/packages/images.toml"
    install -m 0644 "$REPO_ROOT/packages/install-tools.toml" "$pkg/packages/install-tools.toml"
    cp -a "$REPO_ROOT/bundles" "$pkg/bundles"
else
    cp -a "$REPO_ROOT/packages" "$pkg/packages"
    cp -a "$REPO_ROOT/bundles" "$pkg/bundles"
fi

mkdir -p "$pkg/docs"
install -m 0644 "$REPO_ROOT/docs/README.md" "$pkg/docs/README.md"
install -m 0644 "$REPO_ROOT/docs/GLOSSARY.md" "$pkg/docs/GLOSSARY.md"
cp -a "$REPO_ROOT/docs/manual" "$pkg/docs/manual"
cp -a "$REPO_ROOT/docs/design" "$pkg/docs/design"
cp -a "$REPO_ROOT/docs/agents" "$pkg/docs/agents"

find "$pkg/docs" -name '*.md' -exec sed -i \
    -e 's#](\.\./plan/#](https://github.com/newcloud/phprt-rs/blob/main/docs/plan/#g' \
    -e 's#](\.\./history/#](https://github.com/newcloud/phprt-rs/blob/main/docs/history/#g' \
    -e 's#](plan/#](https://github.com/newcloud/phprt-rs/blob/main/docs/plan/#g' \
    -e 's#](history/#](https://github.com/newcloud/phprt-rs/blob/main/docs/history/#g' \
    {} +

make_archive "$pkg" "$NAME"

if [[ "$SPLIT_PACKAGES" -eq 1 ]]; then
    res="$tmp/resources/$NAME"
    mkdir -p "$res/packages"
    package_count=0
    while IFS= read -r manifest; do
        package_dir=${manifest%/package.toml}
        rel=${package_dir#"$REPO_ROOT/"}
        mkdir -p "$res/$rel"
        cp -a "$package_dir/." "$res/$rel/"
        package_count=$((package_count + 1))
    done < <(find "$REPO_ROOT/packages" -type f -name package.toml | LC_ALL=C sort)
    if [[ "$package_count" -eq 0 ]]; then
        echo "error: packages/ 下没有任何 package.toml，无法生成资源包" >&2
        exit 1
    fi
    make_archive "$res" "phprt-packages-$version-$TARGET"
fi
