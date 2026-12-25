#!/usr/bin/env bash
# 构建期运行时库隔离验收矩阵（方案 docs/plan/构建期运行时库隔离.md §6）。
#
# 用法：
#   test.sh                # 全部场景（很慢）
#   test.sh 3 4 5 6 7 8    # 只跑指定场景
#   test.sh greatsql       # 场景 1 + 2
#
# 每个场景脚本会重建 /tmp/opencode/ldpath/<sN>，共享下载缓存
# /home/z/testphp/downloads、opt /home/z/testphp/ldpath-opt 和各自的构建目录
# /home/z/testphp/ldpath-build/<sN>。
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CASES=("$@")
[ ${#CASES[@]} -eq 0 ] && CASES=(greatsql 3 4 5 6 7 8)

rc=0
for c in "${CASES[@]}"; do
    case "$c" in
        greatsql|1|2) bash "$HERE/s1.sh" debian || rc=1; bash "$HERE/s1.sh" fedora || rc=1 ;;
        3) bash "$HERE/s3.sh" || rc=1 ;;
        4) bash "$HERE/s4.sh" || rc=1 ;;
        5) bash "$HERE/s5.sh" || rc=1 ;;
        6) bash "$HERE/s6.sh" || rc=1 ;;
        7) bash "$HERE/s7.sh" || rc=1 ;;
        8) bash "$HERE/s8.sh" || rc=1 ;;
        *) echo "未知场景: $c" >&2; rc=2 ;;
    esac
done
exit $rc
