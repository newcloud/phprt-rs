#!/usr/bin/env bash
# jemalloc 基础库：GCC / Clang × LTO 构建和 profiling 烟测。
set -euo pipefail

P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
RES=${RESOURCES:-/home/z/testphp/phprtv3}
R=${ROOT:-/tmp/opencode/jemalloc-clang-lto}
rm -rf "$R"
mkdir -p "$R"

run() {
  local name="$1"
  shift
  echo "===== $name"
  "$P" --resources "$RES" --root "$R" install \
    --type=runtime-lib jemalloc@5.4 --feature prof --parallel 4 "$@"
}

run gcc-default
run gcc-lto --lto
run clang-default --toolchain clang
run clang-lto --toolchain clang --lto
run clang-lto-static --toolchain clang --lto --lib-variant static

cat > "$R/jemprof.c" <<'EOF'
#include <stdio.h>
#include <stdbool.h>
#include <stdlib.h>
#include <jemalloc/jemalloc.h>
int main(int argc, char **argv) {
    bool prof = false;
    size_t sz = sizeof(prof);
    int rc = mallctl("opt.prof", &prof, &sz, NULL, 0);
    const char *path = argc > 1 ? argv[1] : "/tmp/jemprof.heap";
    int rc2 = mallctl("prof.dump", NULL, NULL, &path, sizeof(path));
    void *p = malloc(4096);
    free(p);
    printf("opt.prof rc=%d active=%d dump rc=%d path=%s\n", rc, (int)prof, rc2, path);
    return (rc == 0 && prof && rc2 == 0) ? 0 : 1;
}
EOF

for so in $(find "$R/.phprt/opt" -path "*/lib/libjemalloc.so.2" | sort); do
  prefix=$(dirname "$(dirname "$so")")
  echo "===== smoke $prefix"
  gcc "$R/jemprof.c" -I"$prefix/include" -L"$prefix/lib" \
    -Wl,-rpath,"$prefix/lib" -ljemalloc -o "$R/jemprof.$$"
  "$R/jemprof.$$"
  MALLOC_CONF=prof:true "$R/jemprof.$$" "$prefix/jemprof.heap"
  ls -l "$prefix/jemprof.heap"
  rm -f "$R/jemprof.$$" "$prefix/jemprof.heap"
done
