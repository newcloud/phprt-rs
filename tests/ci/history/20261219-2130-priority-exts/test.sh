#!/usr/bin/env bash
# 一次性验证：常用 PIE 扩展优先清单（APCu / Imagick / Memcached / MongoDB /
# AMQP / rdkafka / PCOV / OpenTelemetry）在各自最新可用 PHP 系列上编译并加载。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

phprt() { cargo run --quiet -- "$@"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# 8.5：APCu / Imagick / Memcached / rdkafka / PCOV 的最新可用系列
for ext in apcu imagick memcached rdkafka pcov; do
  echo "==== php@8.5: $ext"
  phprt add php@8.5 "$ext" --no-refresh >/dev/null
done
mods="$(./myphp-8.5 -m)"
for ext in apcu imagick memcached rdkafka pcov; do
  grep -qx "$ext" <<<"$mods" || fail "php@8.5 -m 缺少 $ext"
done
./myphp-8.5 -r '
  function must($name, $ok) { if (!$ok) { fwrite(STDERR, "FAIL: $name\n"); exit(1); } }
  must("apcu", function_exists("apcu_store") && apcu_store("k", "v") && apcu_fetch("k") === "v");
  must("imagick", class_exists("Imagick"));
  must("memcached", class_exists("Memcached"));
  must("rdkafka", class_exists("RdKafka\\Conf"));
  must("pcov", function_exists("pcov\\start") && function_exists("pcov\\stop"));
  echo PHP_VERSION, " OK\n";
'

# 8.6：AMQP / MongoDB / OpenTelemetry
for ext in amqp mongodb opentelemetry; do
  echo "==== php@8.6: $ext"
  phprt add php@8.6 "$ext" --no-refresh >/dev/null
done
mods="$(./myphp-8.6 -m)"
for ext in amqp mongodb opentelemetry; do
  grep -qx "$ext" <<<"$mods" || fail "php@8.6 -m 缺少 $ext"
done
./myphp-8.6 -r '
  function must($name, $ok) { if (!$ok) { fwrite(STDERR, "FAIL: $name\n"); exit(1); } }
  must("amqp", class_exists("AMQPConnection"));
  must("mongodb", class_exists("MongoDB\\Driver\\Manager"));
  must("opentelemetry", extension_loaded("opentelemetry"));
  echo PHP_VERSION, " OK\n";
'
