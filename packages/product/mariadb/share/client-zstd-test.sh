#!/bin/bash
# 验证 client-zstd feature：
#   - 安装树包含 lib/plugin/zstd.so，且只链接安装树 lib/phprt/ 的 libzstd；
#   - mariadbd 和 libmariadb.so.3 本身不链接 libzstd；
#   - 用安装树头文件和 libmariadb 编译一个小程序，通过
#     mysql_client_find_plugin(..., "zstd", MARIADB_CLIENT_COMPRESSION_PLUGIN)
#     加载插件，初始化上下文并做 compress -> decompress 往返校验。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_ZSTD_TMP:-/tmp/opencode}
cc=${CC:-cc}

plugin="$tree/lib/plugin/zstd.so"
[ -f "$plugin" ] || {
  echo "缺少 $plugin（先用 --feature client-zstd 安装）" >&2
  exit 1
}

# 插件动态链接安装树内的 libzstd，而不是宿主库
needed=$(readelf -d "$plugin")
grep -q 'libzstd\.so' <<<"$needed" || { echo "zstd.so 未链接 libzstd: $needed" >&2; exit 1; }
ldd_out=$(ldd "$plugin")
zstd_line=$(grep 'libzstd\.so' <<<"$ldd_out" || true)
zstd_path=$(sed -n 's/.*libzstd\.so[^ ]* => \([^ ]*\).*/\1/p' <<<"$zstd_line" | head -1)
zstd_real=$(readlink -f "$zstd_path" 2>/dev/null || true)
phprt_lib_real=$(readlink -f "$tree/lib/phprt")
if [ -z "$zstd_real" ] || [ "${zstd_real#"$phprt_lib_real"/}" = "$zstd_real" ]; then
  echo "zstd.so 的 libzstd 未解析到安装树 lib/phprt: $zstd_line" >&2
  exit 1
fi

# 服务端和 libmariadb 本身不直接链接 libzstd
for bin in "$tree/bin/mariadbd" "$tree/lib/libmariadb.so.3"; do
  if readelf -d "$bin" | grep -q 'NEEDED.*libzstd'; then
    echo "$bin 不应直接链接 libzstd" >&2
    exit 1
  fi
done

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-zstd.XXXXXX")
trap 'rm -rf "$work"' EXIT

# 安装树不含 libmariadb 私有头 ma_compress.h，但 client_plugin.h 引用了它；
# 按源码 include/ma_compress.h 的结构补一个最小声明供测试程序编译。
cat > "$work/ma_compress.h" <<'H'
#ifndef __ma_compress_h__
#define __ma_compress_h__
#include <limits.h>
#define COMPRESSION_LEVEL_DEFAULT INT_MAX
typedef struct {
  void *compress_ctx;
  void *decompress_ctx;
  int compression_level;
  void *extra;
} ma_compress_ctx;
#endif
H

cat > "$work/test.c" <<'C'
#include <stdio.h>
#include <string.h>
#include <mysql.h>
#include <mysql/client_plugin.h>

int main(int argc, char **argv)
{
  if (argc < 2)
  {
    fprintf(stderr, "usage: %s plugin-dir\n", argv[0]);
    return 2;
  }
  MYSQL *mysql = mysql_init(NULL);
  if (!mysql)
  {
    fprintf(stderr, "mysql_init failed\n");
    return 1;
  }
  if (mysql_options(mysql, MYSQL_PLUGIN_DIR, argv[1]))
  {
    fprintf(stderr, "设置 MYSQL_PLUGIN_DIR 失败\n");
    return 1;
  }
  MARIADB_COMPRESSION_PLUGIN *plugin =
    (MARIADB_COMPRESSION_PLUGIN *)mysql_client_find_plugin(
      mysql, "zstd", MARIADB_CLIENT_COMPRESSION_PLUGIN);
  if (!plugin)
  {
    fprintf(stderr, "加载 zstd 插件失败: %s\n", mysql_error(mysql));
    mysql_close(mysql);
    return 1;
  }
  ma_compress_ctx *ctx = plugin->init_ctx(COMPRESSION_LEVEL_DEFAULT);
  if (!ctx)
  {
    fprintf(stderr, "init_ctx 失败\n");
    return 1;
  }
  char src[8192], comp[16384], out[8192];
  for (size_t i = 0; i < sizeof(src); i++)
    src[i] = (char)('a' + (i % 7));
  size_t comp_len = sizeof(comp), out_len = sizeof(out);
  int rc = plugin->compress(ctx, comp, &comp_len, src, sizeof(src));
  if (rc || comp_len >= sizeof(src))
  {
    fprintf(stderr, "compress 失败 rc=%d comp_len=%zu\n", rc, comp_len);
    return 1;
  }
  rc = plugin->decompress(ctx, out, &out_len, comp, &comp_len);
  if (rc || out_len != sizeof(src) || memcmp(src, out, sizeof(src)))
  {
    fprintf(stderr, "decompress 不匹配 rc=%d out_len=%zu\n", rc, out_len);
    return 1;
  }
  plugin->free_ctx(ctx);
  mysql_close(mysql);
  printf("zstd plugin loaded: name=%s version=%u.%u.%u compress=%zu->%zu\n",
         plugin->name, plugin->version[0], plugin->version[1], plugin->version[2],
         sizeof(src), comp_len);
  return 0;
}
C

"$cc" -I"$work" -I"$tree/include/mysql" "$work/test.c" \
  -L"$tree/lib" -Wl,-rpath,"$tree/lib" -lmariadb -o "$work/test"
"$work/test" "$tree/lib/plugin"
echo "client zstd OK"
