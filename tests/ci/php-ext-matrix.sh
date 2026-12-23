#!/usr/bin/env bash
# 统一多 PHP 版本扩展测试脚本。
#
# 自动根据仓库里的 recipe / compat 推导每个组件支持哪些 PHP 系列，然后：
#   1. 对每个系列跑一次 plan（该系列支持的全部组件一起）；PLAN_ONLY=1 时到此为止；
#   2. 每个系列只安装一次 PHP，一次编译该系列支持的全部组件；
#   3. 检查 php -m，执行内嵌最小烟测，并运行存在的 tests/php-ext/<组件>.php；
#      可用 SMOKE_PHP 追加检查。
#
# 用法：
#   tests/ci/php-ext-matrix.sh simplexml xml xmlreader xmlwriter zstd brotli
#   tests/ci/php-ext-matrix.sh --series "7.4 8.6" simplexml
#   tests/ci/php-ext-matrix.sh --plan-only simplexml zstd
#   tests/ci/php-ext-matrix.sh --matrix "7.4:ast,mailparse;8.6:ast"
#   COMPONENTS="simplexml zstd" tests/ci/php-ext-matrix.sh
#   MODE=shared tests/ci/php-ext-matrix.sh --series 8.6 simplexml
#   STATIC=1 tests/ci/php-ext-matrix.sh --series 8.6 simplexml
#   JOBS=4 tests/ci/php-ext-matrix.sh --isolate --series "7.4 8.6" apcu
#
# 环境变量：
#   SERIES        默认 "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6"
#   COMPONENTS    没有位置参数时使用的组件列表（空格分隔）
#   MATRIX        显式矩阵，格式 "系列:组件1,组件2;系列:组件1"，覆盖自动推导
#   MODE          传给组件 spec 的模式：static 或 shared（可选）
#   STATIC        设为 1 时给 plan / install 传 --static（非变体 php bundle 静态路径）
#   ISOLATE       设为 1（或 --isolate）时加 --disable-default-component all 只装目标组件
#   JOBS          并发测试的系列数，默认 1（串行）；建议按核数设置
#   PARALLEL      每次 phprt install 的编译并发数；JOBS>1 且未设置时按核数均分
#   PHPRT         现成 phprt 二进制；默认用仓库的 cargo run --release -q
#   DOWNLOAD_DIR  下载缓存目录；默认取仓库旁边的 downloads（若存在）
#   OPT_DIR       共享依赖安装目录（可选）
#   BUILD_DIR     共享构建目录（可选）
#   OFFLINE=1     给 install 加 --offline
#   NO_REFRESH=0  默认加 --no-refresh；设为 1 不加
#   PLAN_ONLY=1   只跑 plan 矩阵，不安装编译
#   KEEP=1        保留临时根目录和日志
#   ROOT_BASE     临时根目录；默认 ${TMPDIR:-/tmp}/phprt-php-ext-matrix-$$
#   SMOKE_PHP     额外执行的 PHP 检查脚本路径（所有组件加载后运行一次）
#   THREAD_SAFETY 传给 plan / install 的 --thread-safety 值（nts 或 zts；如 parallel 测试用 zts）
#
# 退出码：0 全部通过；1 有系列/组件失败；2 用法或环境错误。

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

SERIES="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"
PLAN_ONLY="${PLAN_ONLY:-0}"
KEEP="${KEEP:-0}"
OFFLINE="${OFFLINE:-0}"
NO_REFRESH="${NO_REFRESH:-0}"
ROOT_BASE="${ROOT_BASE:-${TMPDIR:-/tmp}/phprt-php-ext-matrix-$$}"
MATRIX="${MATRIX:-}"
MODE="${MODE:-}"
STATIC="${STATIC:-0}"
ISOLATE="${ISOLATE:-0}"
JOBS="${JOBS:-1}"
SMOKE_PHP="${SMOKE_PHP:-}"
THREAD_SAFETY="${THREAD_SAFETY:-}"

usage() {
  awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "${BASH_SOURCE[0]}"
}

ARG_COMPONENTS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --series) SERIES="$2"; shift 2 ;;
    --matrix) MATRIX="$2"; shift 2 ;;
    --mode) MODE="$2"; shift 2 ;;
    --static) STATIC=1; shift ;;
    --isolate) ISOLATE=1; shift ;;
    --plan-only) PLAN_ONLY=1; shift ;;
    --offline) OFFLINE=1; shift ;;
    --keep) KEEP=1; shift ;;
    -h|--help) usage; exit 0 ;;
    --*) echo "未知参数：$1" >&2; usage >&2; exit 2 ;;
    *) ARG_COMPONENTS+=("$1"); shift ;;
  esac
done

if [ "${#ARG_COMPONENTS[@]}" -gt 0 ]; then
  COMPONENTS_LIST=("${ARG_COMPONENTS[@]}")
elif [ -n "${COMPONENTS:-}" ]; then
  read -r -a COMPONENTS_LIST <<<"$COMPONENTS"
else
  COMPONENTS_LIST=()
fi
if [ "${#COMPONENTS_LIST[@]}" -eq 0 ] && [ -z "$MATRIX" ]; then
  echo "缺少组件名；用法见 --help" >&2
  exit 2
fi

read -r -a SERIES_LIST <<<"$SERIES"
if [ "${#SERIES_LIST[@]}" -eq 0 ]; then
  echo "SERIES 为空" >&2
  exit 2
fi
if [ -n "$MODE" ] && [ "$MODE" != "static" ] && [ "$MODE" != "shared" ]; then
  echo "MODE 只能是 static 或 shared：$MODE" >&2
  exit 2
fi
if [ "$STATIC" != "0" ] && [ "$STATIC" != "1" ]; then
  echo "STATIC 只能是 0 或 1：$STATIC" >&2
  exit 2
fi
if [ "$ISOLATE" != "0" ] && [ "$ISOLATE" != "1" ]; then
  echo "ISOLATE 只能是 0 或 1：$ISOLATE" >&2
  exit 2
fi
if ! [[ "$JOBS" =~ ^[1-9][0-9]*$ ]]; then
  echo "JOBS 必须是正整数：$JOBS" >&2
  exit 2
fi
if [ "$JOBS" -gt 1 ]; then
  NPROC="$(nproc)"
  if [ -z "${PARALLEL:-}" ]; then
    PARALLEL=$(( (NPROC + JOBS - 1) / JOBS ))
    [ "$PARALLEL" -ge 1 ] || PARALLEL=1
  fi
fi
if [ -n "${PARALLEL:-}" ] && ! [[ "$PARALLEL" =~ ^[1-9][0-9]*$ ]]; then
  echo "PARALLEL 必须是正整数：$PARALLEL" >&2
  exit 2
fi
if [ -n "$SMOKE_PHP" ]; then
  if [ ! -f "$SMOKE_PHP" ]; then
    echo "SMOKE_PHP 不存在：$SMOKE_PHP" >&2
    exit 2
  fi
  SMOKE_PHP="$(cd "$(dirname "$SMOKE_PHP")" && pwd)/$(basename "$SMOKE_PHP")"
fi

if [ -n "${PHPRT:-}" ]; then
  [ -x "$PHPRT" ] || { echo "PHPRT 不可执行：$PHPRT" >&2; exit 2; }
fi

if [ -n "${DOWNLOAD_DIR:-}" ]; then
  DOWNLOAD_DIR="$(cd "$DOWNLOAD_DIR" && pwd)"
elif [ -d "$REPO/../downloads" ]; then
  DOWNLOAD_DIR="$(cd "$REPO/../downloads" && pwd)"
fi

phprt() {
  if [ -n "${PHPRT:-}" ]; then
    "$PHPRT" "$@"
  else
    ( cd "$REPO" && cargo run --release -q -- "$@" )
  fi
}

step() { printf '\n== %s\n' "$*"; }
fail() { echo "FAIL[$1]: $2" >&2; exit 1; }

# 查询一个外部扩展 package.toml 的 [compat.*] series 合集，只输出所选系列。
compat_series() {
  local pkg="$1"
  python3 - "$pkg" "${SERIES_LIST[@]}" <<'PY'
import sys
try:
    import tomllib
except ImportError:
    raise SystemExit("需要 Python 3.11+ 的 tomllib")
with open(sys.argv[1], "rb") as f:
    data = tomllib.load(f)
want = set(sys.argv[2:])
seen = set()
for compat in data.get("compat", {}).values():
    for series in compat.get("series", []):
        if series in want and series not in seen:
            seen.add(series)
            print(series)
PY
}

declare -A COMPONENTS_FOR_SERIES=()
declare -A DECLARED=()
for series in "${SERIES_LIST[@]}"; do
  COMPONENTS_FOR_SERIES["$series"]=""
  DECLARED["$series"]=0
done

if [ -n "$MATRIX" ]; then
  IFS=';' read -ra MATRIX_ENTRIES <<<"$MATRIX"
  for entry in "${MATRIX_ENTRIES[@]}"; do
    [ -n "$entry" ] || continue
    series="${entry%%:*}"
    comps="${entry#*:}"
    [ "$series" != "$entry" ] || { echo "MATRIX 格式错误：$entry" >&2; exit 2; }
    if [ -z "${COMPONENTS_FOR_SERIES[$series]+x}" ]; then
      echo "MATRIX 里的系列不在 SERIES 中：$series" >&2
      exit 2
    fi
    IFS=',' read -ra cs <<<"$comps"
    for comp in "${cs[@]}"; do
      [ -n "$comp" ] || continue
      COMPONENTS_FOR_SERIES["$series"]+="${COMPONENTS_FOR_SERIES[$series]:+ }$comp"
    done
  done
  for series in "${SERIES_LIST[@]}"; do
    [ -n "${COMPONENTS_FOR_SERIES[$series]}" ] && DECLARED["$series"]=1
  done
else
  for comp in "${COMPONENTS_LIST[@]}"; do
    found=0
    for series in "${SERIES_LIST[@]}"; do
      supported=0
      # 内置组件：产品目录已有该组件的 ext recipe。
      if [ -f "$REPO/packages/product/php-$series/ext/$comp.star" ]; then
        supported=1
      else
        pkg="$REPO/packages/components/php/$comp/package.toml"
        if [ -f "$pkg" ]; then
          if compat_series "$pkg" | grep -qx "$series"; then
            supported=1
          fi
        fi
      fi
      if [ "$supported" = "1" ]; then
        COMPONENTS_FOR_SERIES["$series"]+="${COMPONENTS_FOR_SERIES[$series]:+ }$comp"
        found=1
      fi
    done
    if [ "$found" = "0" ]; then
      echo "跳过 $comp：所选系列里没有对应的内置 recipe 或外部 compat" >&2
    fi
  done
  for series in "${SERIES_LIST[@]}"; do
    [ -n "${COMPONENTS_FOR_SERIES[$series]}" ] && DECLARED["$series"]=1
  done
fi

component_spec() {
  local comp="$1"
  if [ -n "$MODE" ]; then
    printf '%s=mode:%s' "$comp" "$MODE"
  else
    printf '%s' "$comp"
  fi
}

mkdir -p "$ROOT_BASE/logs"
LOG_DIR="$ROOT_BASE/logs"
SMOKE_CHECK="$ROOT_BASE/smoke-check.php"
cat >"$SMOKE_CHECK" <<'PHP'
<?php
function matrix_fail($name, $reason = '') {
    fwrite(STDERR, "FAIL: $name" . ($reason !== '' ? " ($reason)" : '') . "\n");
    exit(1);
}
$components = preg_split('/\s+/', trim((string) getenv('PHPRT_MATRIX_COMPONENTS')));
$components = array_values(array_filter($components, 'strlen'));
$loaded = array_map('strtolower', get_loaded_extensions());
foreach ($components as $comp) {
    if (!in_array(strtolower($comp), $loaded, true)) {
        matrix_fail($comp, 'extension_loaded');
    }
}
$smoke = [
    'simplexml' => function () {
        return function_exists('simplexml_load_string') && simplexml_load_string('<root/>') !== false;
    },
    'xml' => function () { return function_exists('xml_parser_create'); },
    'xmlreader' => function () { return class_exists('XMLReader'); },
    'xmlwriter' => function () { return class_exists('XMLWriter'); },
    'zstd' => function () {
        return function_exists('zstd_compress') && function_exists('zstd_uncompress')
            && zstd_uncompress(zstd_compress('hello')) === 'hello';
    },
    'brotli' => function () {
        return function_exists('brotli_compress') && function_exists('brotli_uncompress')
            && brotli_uncompress(brotli_compress('hello')) === 'hello';
    },
    'inotify' => function () { return function_exists('inotify_init'); },
    'xattr' => function () { return function_exists('xattr_set') && function_exists('xattr_get'); },
    'lzf' => function () {
        return function_exists('lzf_compress') && function_exists('lzf_decompress')
            && lzf_decompress(lzf_compress('hello')) === 'hello';
    },
    'timezonedb' => function () { return function_exists('timezone_version_get'); },
    'uuid' => function () {
        return function_exists('uuid_create') && strlen((string) uuid_create()) === 36;
    },
    'dio' => function () {
        return function_exists('dio_open') && function_exists('dio_write');
    },
    'ev' => function () {
        return class_exists('EvLoop');
    },
    'excimer' => function () {
        return class_exists('ExcimerTimer');
    },
    'deepclone' => function () {
        return function_exists('deepclone_to_array') && function_exists('deepclone_from_array');
    },
    'spx' => function () {
        return function_exists('spx_profiler_start');
    },
    'xhprof' => function () {
        return function_exists('xhprof_enable') && function_exists('xhprof_disable');
    },
    'amqp' => function () { return class_exists('AMQPConnection'); },
    'apcu' => function () { return function_exists('apcu_store') && function_exists('apcu_fetch'); },
    'ast' => function () { return function_exists('ast\\parse_code'); },
    'ds' => function () { return class_exists('Ds\\Seq') && class_exists('Ds\\Map'); },
    'igbinary' => function () {
        return function_exists('igbinary_serialize')
            && igbinary_unserialize(igbinary_serialize('hello')) === 'hello';
    },
    'imagick' => function () { return class_exists('Imagick'); },
    'mailparse' => function () { return function_exists('mailparse_msg_create'); },
    'memcached' => function () { return class_exists('Memcached'); },
    'mongodb' => function () { return class_exists('MongoDB\\Driver\\Manager'); },
    'msgpack' => function () {
        return function_exists('msgpack_pack')
            && msgpack_unpack(msgpack_pack('hello')) === 'hello';
    },
    'opentelemetry' => function () { return function_exists('OpenTelemetry\\Instrumentation\\hook'); },
    'parallel' => function () { return class_exists('parallel\\Runtime'); },
    'pcov' => function () { return function_exists('pcov\\start'); },
    'rdkafka' => function () { return class_exists('RdKafka\\Conf'); },
    'redis' => function () { return class_exists('Redis'); },
    'ssh2' => function () { return function_exists('ssh2_connect'); },
    'swoole' => function () { return class_exists('Swoole\\Server'); },
    'xdebug' => function () { return function_exists('xdebug_info'); },
    'yaml' => function () {
        $parsed = function_exists('yaml_parse') ? yaml_parse('a: 1') : false;
        return is_array($parsed) && ($parsed['a'] ?? null) === 1;
    },
    'dom' => function () { return class_exists('DOMDocument'); },
    'xsl' => function () { return class_exists('XSLTProcessor'); },
    'bz2' => function () {
        return function_exists('bzcompress') && bzdecompress(bzcompress('hello')) === 'hello';
    },
];
foreach ($components as $comp) {
    $key = strtolower($comp);
    if (isset($smoke[$key]) && !$smoke[$key]()) {
        matrix_fail($comp, 'functional');
    }
}
$extra = getenv('PHPRT_MATRIX_SMOKE_PHP');
if ($extra !== false && $extra !== '') {
    $result = require $extra;
    if ($result === false) {
        matrix_fail('SMOKE_PHP');
    }
}
echo PHP_VERSION, ' smoke OK', PHP_EOL;
PHP

run_series() {
  local series="$1"
  local comps="${COMPONENTS_FOR_SERIES[$series]}"
  local ROOT="$ROOT_BASE/php-$series"
  read -r -a comp_array <<<"$comps"

  rm -rf "$ROOT"
  mkdir -p "$ROOT"
  ln -s "$REPO/packages" "$ROOT/packages"
  ln -s "$REPO/bundles" "$ROOT/bundles"

  local GLOBAL_ARGS=(--root "$ROOT")
  [ -n "${DOWNLOAD_DIR:-}" ] && GLOBAL_ARGS+=(--download-dir "$DOWNLOAD_DIR")
  [ -n "${OPT_DIR:-}" ] && GLOBAL_ARGS+=(--opt-dir "$OPT_DIR")
  [ -n "${BUILD_DIR:-}" ] && GLOBAL_ARGS+=(--build-dir "$BUILD_DIR")
  [ -n "${PARALLEL:-}" ] && GLOBAL_ARGS+=(--parallel "$PARALLEL")
  local DOMAIN_ARGS=()
  [ -n "$THREAD_SAFETY" ] && DOMAIN_ARGS+=(--thread-safety "$THREAD_SAFETY")
  local STATIC_ARGS=()
  [ "$STATIC" = "1" ] && STATIC_ARGS+=(--static)
  local ISOLATE_ARGS=()
  [ "$ISOLATE" = "1" ] && ISOLATE_ARGS+=(--disable-default-component all)
  local DOWNLOAD_ARGS=()
  [ "$NO_REFRESH" = "1" ] || DOWNLOAD_ARGS+=(--no-refresh)
  [ "$OFFLINE" = "1" ] && DOWNLOAD_ARGS+=(--offline)

  local PLAN_SPECS=()
  for comp in "${comp_array[@]}"; do
    PLAN_SPECS+=(--component "$(component_spec "$comp")")
  done

  step "php@$series：plan ${comp_array[*]}"
  phprt "${GLOBAL_ARGS[@]}" plan "php@$series" "${PLAN_SPECS[@]}" "${ISOLATE_ARGS[@]}" \
    "${STATIC_ARGS[@]}" "${DOMAIN_ARGS[@]}" >"$LOG_DIR/plan-$series.log"
  echo "PASS: php@$series plan"

  if [ "$PLAN_ONLY" = "1" ]; then
    return 0
  fi

  step "php@$series：install ${comp_array[*]}"
  phprt "${GLOBAL_ARGS[@]}" install "php@$series" "${PLAN_SPECS[@]}" "${ISOLATE_ARGS[@]}" \
    "${STATIC_ARGS[@]}" "${DOWNLOAD_ARGS[@]}" "${DOMAIN_ARGS[@]}" \
    >"$LOG_DIR/install-$series.log" 2>&1

  local ENTRY="$ROOT/myphp-$series"
  [ -x "$ENTRY" ] || fail "$series" "入口不存在：$ENTRY"
  PHPRT_MATRIX_COMPONENTS="$comps" \
    PHPRT_MATRIX_SMOKE_PHP="$SMOKE_PHP" \
    "$ENTRY" "$SMOKE_CHECK" >"$LOG_DIR/smoke-$series.log" 2>&1 \
    || fail "$series" "功能烟测失败，日志：$LOG_DIR/smoke-$series.log"
  local comp test_file
  for comp in "${comp_array[@]}"; do
    test_file="$REPO/tests/php-ext/$comp.php"
    if [ -f "$test_file" ]; then
      "$ENTRY" "$test_file" >>"$LOG_DIR/smoke-$series.log" 2>&1 \
        || fail "$series" "扩展测试失败：$test_file，日志：$LOG_DIR/smoke-$series.log"
    fi
  done
  echo "PASS: php@$series install + smoke (${comp_array[*]})"

  if [ "$KEEP" != "1" ]; then
    rm -rf "$ROOT"
  else
    echo "保留安装树：$ROOT" >&2
  fi
}

wait_for_slot() {
  while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do
    wait -n || true
  done
}

start_series_job() {
  local series="$1"
  local log="$LOG_DIR/run-$series.log"
  local rc
  if ( set -euo pipefail; run_series "$series" ) >"$log" 2>&1; then
    rc=0
    echo "PASS: php@$series (${COMPONENTS_FOR_SERIES[$series]})"
  else
    rc=$?
    echo "FAIL: php@$series rc=$rc ($log)" >&2
  fi
  echo "$rc" >"$LOG_DIR/$series.rc"
}

PENDING=()
for series in "${SERIES_LIST[@]}"; do
  if [ "${DECLARED[$series]}" = "1" ] && [ -n "${COMPONENTS_FOR_SERIES[$series]}" ]; then
    PENDING+=("$series")
  fi
done
if [ "${#PENDING[@]}" -eq 0 ]; then
  echo "没有可测试的系列/组件" >&2
  exit 1
fi

for series in "${PENDING[@]}"; do
  wait_for_slot
  start_series_job "$series" &
done
wait || true

FAILED=()
for series in "${PENDING[@]}"; do
  rc="$(cat "$LOG_DIR/$series.rc" 2>/dev/null || echo 1)"
  if [ "$rc" != "0" ]; then
    FAILED+=("$series")
  fi
done

if [ "${#FAILED[@]}" -gt 0 ]; then
  echo "FAILED 系列：${FAILED[*]}" >&2
  echo "日志目录：$LOG_DIR" >&2
  exit 1
fi

if [ "$PLAN_ONLY" = "1" ]; then
  echo "ALL PLAN PASS: ${PENDING[*]}"
else
  echo "ALL PASS: ${PENDING[*]}"
fi
if [ "$KEEP" != "1" ] && [ "$PLAN_ONLY" = "1" ]; then
  rm -rf "$ROOT_BASE"
fi
