#!/usr/bin/env bash
set -euo pipefail
# 任务 1 nginx 的临时验证：默认 LTO 安装 + 关闭 LTO 重建 + 结果检查。
cd "$(dirname "$0")/../../../.."
ROOT=/tmp/opencode/phprt-task1-nginx
rm -rf "$ROOT"
mkdir -p "$ROOT"
cargo run --quiet -- --resources "$PWD" --root "$ROOT" \
  install nginx@1.29 --no-strip-build-environment --ui plain
python3 - <<'PY'
import json
p="/tmp/opencode/phprt-task1-nginx/.phprt/nginx-1.29/state.json"
d=json.load(open(p))
assert d["lto"]["enabled"] is True, d.get("lto")
PY
grep -R -q -- "-flto=auto -ffat-lto-objects" "$ROOT/.phprt/build/logs"
"$ROOT/.phprt/nginx-1.29.8/sbin/nginx" -V
# 记录 LTO 日志与 opt 条目；关闭 LTO 后应新增独立 build_id 且新日志不再带 -flto。
find "$ROOT/.phprt/build/logs" -type f -printf '%f\n' | sort > "$ROOT/logs-lto.txt"
ls "$ROOT/.phprt/opt" | sort > "$ROOT/opt-lto.txt"
cargo run --quiet -- --resources "$PWD" --root "$ROOT" \
  install nginx@1.29 --no-lto --no-strip-build-environment --ui plain
python3 - <<'PY'
import json
p="/tmp/opencode/phprt-task1-nginx/.phprt/nginx-1.29/state.json"
d=json.load(open(p))
assert d["lto"]["enabled"] is False, d.get("lto")
PY
find "$ROOT/.phprt/build/logs" -type f -printf '%f\n' | sort > "$ROOT/logs-nolto.txt"
# 新生成的日志（按修改时间晚于标记文件）不能含 -flto；旧 LTO 日志保留作为历史。
comm -13 "$ROOT/logs-lto.txt" "$ROOT/logs-nolto.txt" > "$ROOT/new-logs.txt"
[ -s "$ROOT/new-logs.txt" ] || { echo "没有生成新日志，无法证明重建" >&2; exit 1; }
while IFS= read -r log; do
  ! grep -q -- "-flto" "$ROOT/.phprt/build/logs/$log"
done < "$ROOT/new-logs.txt"
# 新构建的 opt 目录必须增加（LTO 与非 LTO 的 build_id 不同，不复用旧条目）。
ls "$ROOT/.phprt/opt" | sort > "$ROOT/opt-nolto.txt"
comm -13 "$ROOT/opt-lto.txt" "$ROOT/opt-nolto.txt" > "$ROOT/new-opt.txt"
[ -s "$ROOT/new-opt.txt" ] || { echo "未发现新的 opt build_id 目录" >&2; exit 1; }
