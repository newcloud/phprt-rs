#!/usr/bin/env bash
# PHP 8.6 在 phprtv3 下的 Strip 对比：
#   dynamic/static × strip 关闭/开启（Product + Build Environment 同时控制）。
#
# 在 /tmp/opencode/phprt-strip-php86 独立项目根里顺序执行 4 次 --reset 安装，
# 复用仓库 phprt.local.toml 的 download/build 目录；记录耗时、树/二进制/opt 大小、
# state、dep build.json、模块列表、动态链接和 debug section。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TARGET_DIR="$(cd "$REPO" && cargo metadata --format-version 1 --no-deps |
  python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"
PHPRT="${PHPRT:-$TARGET_DIR/release/phprt}"
ROOT="${ROOT:-/tmp/opencode/phprt-strip-php86}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/strip-php86-$(date +%Y%m%d-%H%M%S)}"
PARALLEL="${PARALLEL:-12}"
OFFLINE_FLAG="${OFFLINE_FLAG:---offline}"

[ -x "$PHPRT" ] || { echo "找不到 phprt：$PHPRT" >&2; exit 2; }
mkdir -p "$LOG_DIR"
rm -rf "$ROOT"
mkdir -p "$ROOT"
ln -s "$REPO/packages" "$ROOT/packages"
ln -s "$REPO/bundles" "$ROOT/bundles"
cp "$REPO/phprt.toml" "$ROOT/phprt.toml"
cp "$REPO/phprt.local.toml" "$ROOT/phprt.local.toml"
# 独立构建目录，避免把 /tmp 项目根的 configure 前缀写进共享 build 缓存。
python3 - "$ROOT/phprt.local.toml" "$ROOT/build" <<'PY_LOCAL'
import sys
from pathlib import Path
path = Path(sys.argv[1])
lines = path.read_text().splitlines()
out = []
replaced = False
for line in lines:
    if line.startswith("local_build_dir"):
        out.append(f'local_build_dir = "{sys.argv[2]}"')
        replaced = True
    else:
        out.append(line)
if not replaced:
    out.append(f'local_build_dir = "{sys.argv[2]}"')
path.write_text("\n".join(out) + "\n")
PY_LOCAL

SUMMARY="$LOG_DIR/summary.tsv"
printf 'name\tstatic\tstrip\trc\tseconds\ttree_bytes\tphp_bytes\tlibphp_bytes\topt_bytes\tdep_entries\tmodules\tstatic_modules\tdebug_info\tdep_strip_ok\n' >"$SUMMARY"

measure() {
  local name="$1" expect_static="$2" expect_strip="$3" elapsed="$4"
  python3 - "$ROOT" "$name" "$expect_static" "$expect_strip" "$elapsed" "$LOG_DIR" <<'PY_MEASURE'
import json, os, subprocess, sys
from pathlib import Path

root = Path(sys.argv[1])
name = sys.argv[2]
expect_static = sys.argv[3] == "true"
expect_strip = sys.argv[4] == "true"
elapsed = int(sys.argv[5])
log_dir = Path(sys.argv[6])

def die(msg):
    raise SystemExit(f"[{name}] {msg}")

def tree_bytes(path):
    if path.is_file():
        return path.stat().st_size
    if not path.exists():
        return 0
    total = 0
    for base, _, files in os.walk(path):
        for file in files:
            try:
                total += os.path.getsize(os.path.join(base, file))
            except FileNotFoundError:
                pass
    return total

state_path = root / ".phprt/php-8.6/state.json"
state = json.loads(state_path.read_text())
if state.get("version") != 13:
    die(f"state version={state.get('version')}")
if bool(state.get("default_static")) != expect_static:
    die(f"default_static={state.get('default_static')} 预期 {expect_static}")
strip = state.get("strip")
if not isinstance(strip, dict):
    die("state 缺少 strip")
for scope in ("product", "build_environment"):
    item = strip.get(scope, {})
    if bool(item.get("enabled")) != expect_strip:
        die(f"state.strip.{scope}.enabled={item.get('enabled')} 预期 {expect_strip}")
    if item.get("tool") != "gnu":
        die(f"state.strip.{scope}.tool={item.get('tool')}")
    gnu = item.get("gnu", {})
    expected = {
        "executable_args": "--strip-unneeded",
        "shared_library_args": "--strip-unneeded",
        "static_library_args": "--strip-debug",
    }
    if gnu != expected:
        die(f"state.strip.{scope}.gnu={gnu} 预期 {expected}")

version = state["installed_version"]
tree = root / ".phprt" / f"php-{version}"
marker = tree / ".phprt-installed"
if not marker.is_file():
    die("缺少完成标记")
php = tree / "bin/php"
libphp = tree / "lib/libphp.so"
if not php.is_file():
    die("缺少 bin/php")

entry = root / "myphp-8.6"
if not entry.is_file():
    die("缺少入口 myphp-8.6")
version_out = subprocess.run([str(entry), "-v"], capture_output=True, text=True)
if version_out.returncode != 0:
    die(f"php -v 失败: {version_out.stderr}")
(log_dir / f"version-{name}.txt").write_text(version_out.stdout + version_out.stderr)
modules = subprocess.run([str(entry), "-m"], capture_output=True, text=True)
if modules.returncode != 0:
    die(f"php -m 失败: {modules.stderr}")
(log_dir / f"modules-{name}.txt").write_text(modules.stdout)
static_modules = subprocess.run([str(entry), "-n", "-m"], capture_output=True, text=True)
if static_modules.returncode != 0:
    die(f"php -n -m 失败: {static_modules.stderr}")
(log_dir / f"static-modules-{name}.txt").write_text(static_modules.stdout)
def module_count(text):
    return sum(1 for line in text.splitlines() if line.strip() and not line.startswith("["))
mod_n = module_count(modules.stdout)
static_mod_n = module_count(static_modules.stdout)
smoke = subprocess.run(
    [
        str(entry), "-r",
        'exit(function_exists("curl_init") && function_exists("openssl_encrypt") '
        '&& class_exists("PDO") && function_exists("json_encode") ? 0 : 1);',
    ],
    capture_output=True, text=True,
)
if smoke.returncode != 0:
    die(f"扩展函数烟测失败: {smoke.stderr}")

ldd = subprocess.run(["ldd", str(php)], capture_output=True, text=True)
ldd_text = ldd.stdout + ldd.stderr
(log_dir / f"ldd-{name}.txt").write_text(ldd_text)
if expect_static:
    for pat in ["libssl.so", "libcrypto.so", "libcurl.so", "libxml2.so",
                "libsqlite3.so", "libsodium.so", "libz.so", "libzip.so"]:
        if pat in ldd_text:
            die(f"static 仍动态链接 {pat}")

sections = subprocess.run(["readelf", "-S", str(php)], capture_output=True, text=True)
if sections.returncode != 0:
    die(f"readelf 失败: {sections.stderr}")
(log_dir / f"sections-{name}.txt").write_text(sections.stdout)
debug_info = ".debug_info" in sections.stdout
if expect_strip and debug_info:
    die("开启 Strip 后 bin/php 仍有 .debug_info")

deps = json.loads((tree / ".phprt-deps.json").read_text())
opt = root / ".phprt/opt"
opt_bytes = 0
dep_entries = 0
for slot, variants in deps.items():
    for variant, info in variants.items():
        dep_entries += 1
        prefix = opt / f"{info['package']}-{info['version']}-{info['build_id'][:8]}"
        record_path = prefix / "build.json"
        if not record_path.is_file():
            die(f"dep {slot}/{variant} 缺少 build.json: {record_path}")
        record = json.loads(record_path.read_text())
        dep_strip = record.get("strip") or {}
        if bool(dep_strip.get("enabled")) != expect_strip:
            die(f"dep {slot}/{variant} strip={dep_strip} 预期 enabled={expect_strip}")
        if expect_strip and dep_strip.get("tool") != "gnu":
            die(f"dep {slot}/{variant} strip.tool={dep_strip.get('tool')}")
        opt_bytes += tree_bytes(prefix)

print(
    f"{name}\t{str(expect_static).lower()}\t{str(expect_strip).lower()}\t0\t{elapsed}\t"
    f"{tree_bytes(tree)}\t{tree_bytes(php)}\t{tree_bytes(libphp)}\t{opt_bytes}\t{dep_entries}\t"
    f"{mod_n}\t{static_mod_n}\t{str(debug_info).lower()}\ttrue"
)
PY_MEASURE
}

run_case() {
  local name="$1" expect_static="$2" expect_strip="$3"
  shift 3
  local log="$LOG_DIR/$name.log"
  local start end rc=0
  echo "== $name: php@8.6 --reset $*"
  start="$(date +%s)"
  if ! "$PHPRT" --root "$ROOT" install php@8.6 --reset --ui plain \
      --parallel "$PARALLEL" $OFFLINE_FLAG --no-refresh "$@" >"$log" 2>&1; then
    rc=$?
  fi
  end="$(date +%s)"
  local elapsed=$((end - start))
  if [ "$rc" -ne 0 ]; then
    printf '%s\t%s\t%s\t%s\t%s\t-\t-\t-\t-\t-\t-\t-\t-\t-\n' \
      "$name" "$expect_static" "$expect_strip" "$rc" "$elapsed" >>"$SUMMARY"
    echo "FAIL $name rc=$rc log=$log" >&2
    return "$rc"
  fi
  measure "$name" "$expect_static" "$expect_strip" "$elapsed" >>"$SUMMARY"
  cat "$SUMMARY" | tail -1
}

run_case dyn-nostrip false false \
  --no-strip --no-strip-build-environment
run_case dyn-strip false true \
  --strip --strip-build-environment
run_case static-nostrip true false \
  --static --no-strip --no-strip-build-environment
run_case static-strip true true \
  --static --strip --strip-build-environment

echo
echo "summary: $SUMMARY"
column -t -s $'\t' "$SUMMARY" 2>/dev/null || cat "$SUMMARY"
