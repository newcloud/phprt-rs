# Redis 服务端产品，7.4 / 8.12 共用产品入口。
#
# 只构建 Redis 核心（redis-server / redis-cli / redis-benchmark 和几个
# redis-server 的符号链接）。8.x 源码包里的模块（RediSearch / RedisJSON 等）
# 需要额外工具链和子模块源码，不在这个产品的构建范围内。
#
# Upstream 选项处置：
# - BUILD_TLS：常用，暴露为 feature `tls`（默认开，需要 OpenSSL）；
# - MALLOC：默认 jemalloc（源码自带），暴露为 feature `jemalloc`，关掉时用 libc；
# - USE_SYSTEMD：固定 no，避免自动探测宿主 libsystemd 把运行库绑到宿主；
# - 调试 / sanitizer / 覆盖率 / 压缩复制等开关：不暴露，保持上游默认。

REDIS_BUILD = """set -eu
prefix="$1"
shift
tls=0
malloc=jemalloc
openssl=
while [ "$#" -gt 0 ]; do
  case "$1" in
    tls) tls=1 ;;
    no-tls) tls=0 ;;
    jemalloc) malloc=jemalloc ;;
    libc) malloc=libc ;;
    *) openssl="$1" ;;
  esac
  shift
done
if [ "$tls" = 1 ]; then
  if [ -z "$openssl" ]; then
    echo "redis: tls feature 缺少 openssl 路径" >&2
    exit 1
  fi
  make -C src MALLOC="$malloc" USE_SYSTEMD=no BUILD_TLS=yes OPENSSL_PREFIX="$openssl" redis-server redis-cli redis-benchmark
else
  make -C src MALLOC="$malloc" USE_SYSTEMD=no BUILD_TLS=no redis-server redis-cli redis-benchmark
fi
mkdir -p "$prefix/bin"
install -m 0755 src/redis-server src/redis-cli src/redis-benchmark "$prefix/bin/"
ln -sf redis-server "$prefix/bin/redis-sentinel"
ln -sf redis-server "$prefix/bin/redis-check-rdb"
ln -sf redis-server "$prefix/bin/redis-check-aof"
"""


def target(ctx):
    return product(
        features = {
            "tls": feature(
                needs = ["openssl"],
                configure = ["tls", "{dep:openssl}"],
                disable = ["no-tls"],
                desc = "Redis TLS（OpenSSL）",
            ),
            "jemalloc": feature(
                configure = ["jemalloc"],
                disable = ["libc"],
                desc = "使用源码自带的 jemalloc 分配器",
            ),
        },
        build = script(
            configure = ["sh", "-c", REDIS_BUILD, "redis-build", "{prefix}"],
        ),
        artifacts = [
            "bin/redis-server",
            "bin/redis-cli",
            "bin/redis-benchmark",
            "bin/redis-sentinel",
            "bin/redis-check-rdb",
            "bin/redis-check-aof",
        ],
        profile = PROFILE,
        desc = "Redis " + ctx["product_series"] + " 服务端与命令行工具",
    )


TARGET = target
