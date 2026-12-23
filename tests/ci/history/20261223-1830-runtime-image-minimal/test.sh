#!/usr/bin/env bash
# 2026-12-23 最小 OCI 运行镜像验证脚本（一次性记录，不作固定流程）。
set -euo pipefail
ROOT=${ROOT:-/home/z/testphp/phprtv3}
P=${P:-phprt}

cd "$ROOT"

# 1. 仓库内最小 PHP 8.5（核心模块）生成镜像并在 podman 运行
"$P" build php@8.5 --tag php:8.5.13
podman load -i .phprt/images/php-8.5.13/image.tar
podman run --rm php:8.5.13 --version
podman run --rm php:8.5.13 -m
podman run --rm php:8.5.13 -r 'var_dump(PHP_VERSION, ini_get("display_errors"));'

# 2. 同一 tag 字节可复现
cp .phprt/images/php-8.5.13/image.tar /tmp/opencode/php-8.5.13-first.tar
"$P" build php@8.5 --tag php:8.5.13
sha256sum /tmp/opencode/php-8.5.13-first.tar .phprt/images/php-8.5.13/image.tar

# 3. runtime base 校验
if "$P" build php@8.5 --runtime-base scratch; then echo "scratch 应该失败" >&2; exit 1; fi
if "$P" build php@8.5 --runtime-base bfc36aecdece; then echo "Debian 13 glibc 应该比宿主旧" >&2; exit 1; fi
"$P" build php@8.5 --runtime-base fedora43 --tag php:8.5.13-fedora43
podman load -i .phprt/images/php-8.5.13-fedora43/image.tar
podman run --rm php:8.5.13-fedora43 --version

# 4. 带共享扩展的最小 PHP（临时根已经 install ffi）
TEMP_ROOT=${TEMP_ROOT:-/tmp/opencode/php-min-ffi}
"$P" --root "$TEMP_ROOT" --resources "$ROOT" build php@8.5 --tag php:8.5.13-ffi
podman load -i "$TEMP_ROOT/.phprt/images/php-8.5.13-ffi/image.tar"
podman run --rm php:8.5.13-ffi -m | grep -i FFI
podman run --rm php:8.5.13-ffi -r \
  'var_dump(extension_loaded("ffi"), FFI::cdef("int strlen(const char*);", "libc.so.6")->strlen("hello"));'

# 5. 错误路径
if "$P" build php@8.5 --tag 'bad tag'; then echo "非法 tag 应该失败" >&2; exit 1; fi
if "$P" build php@8.6; then echo "php@8.6 没有 image 声明应该失败" >&2; exit 1; fi
