#!/usr/bin/env bash
# A 方案（install-tools.toml + dep/tool toolchain）在干净 OCI 镜像里的验证。
# 每个组合新建实例：镜像里没有 gcc / g++ / patchelf，靠自动装包和自建。
set -u
B=${B:-/home/z/.cargo/target/debug/phprt}
R=${R:-/home/z/testphp/phprtv3}
cd "$(dirname "$0")"
run() {  # 目录 镜像 实例 目标...
    local dir=$1 image=$2 inst=$3; shift 3
    rm -rf "$dir"; mkdir -p "$dir"
    # 容器里只挂载项目根：resources 复制进项目，下载缓存用项目内目录（预先复制已有源码包）。
    cp -a "$R/packages" "$R/bundles" "$dir/"
    mkdir -p "$dir/.phprt" && cp -al /home/z/testphp/downloads "$dir/.phprt/downloads"
    ( cd "$dir" && "$B" --root "$PWD" install "$@" --image "$image" --instance-name "$inst" > install.log 2>&1 )
    echo "$dir exit=$?"
}
run deb-php    bfc36aecdece rpatha-deb-php    php@8.5
run deb-nginx  bfc36aecdece rpatha-deb-nginx  nginx@1.29
run fed-php    fedora43     rpatha-fed-php    php@8.5
run fed-nginx  fedora43     rpatha-fed-nginx  nginx@1.29
run fed-clang-nginx fedora43 rpatha-fed-clang-nginx --platform-bundle fedora43clang nginx@1.29
