#!/usr/bin/env bash
# pgsql 19 构建烟测：版本、configure、ldd、initdb、pg_ctl、contrib、ICU。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
T="$ROOT/.phprt/pgsql-19.0"
RUN=/tmp/opencode/pgsql19-smoke

"$T/bin/postgres" --version | grep -q 'PostgreSQL) 19.0'
"$T/bin/pg_config" --configure | grep -q -- '--with-icu'
"$T/bin/pg_config" --configure | grep -q -- '--with-lz4'
"$T/bin/pg_config" --configure | grep -q -- '--with-zstd'
"$T/bin/pg_config" --configure | grep -q -- '--with-libxml'
"$T/bin/pg_config" --configure | grep -q -- '--with-libxslt'
"$T/bin/pg_config" --configure | grep -q -- '--with-libedit-preferred'
"$T/bin/pg_config" --configure | grep -q -- '--with-uuid=e2fs'

ldd "$T/bin/postgres" | grep -q "libicui18n.so.73 => $T/bin/../lib/phprt/libicui18n.so.73"
ldd "$T/bin/postgres" | grep -q "liblz4.so.1 => $T/bin/../lib/phprt/liblz4.so.1"
ldd "$T/bin/postgres" | grep -q "libzstd.so.1 => $T/bin/../lib/phprt/libzstd.so.1"
ldd "$T/bin/postgres" | grep -q "libxml2.so.16 => $T/bin/../lib/phprt/libxml2.so.16"
ldd "$T/bin/psql" | grep -q "libedit.so.0 => $T/bin/../lib/phprt/libedit.so.0"

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql19-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p 55434 -c shared_preload_libraries=pg_stat_statements" -w start
"$T/bin/psql" -h "$RUN" -p 55434 -U postgres -d postgres -v ON_ERROR_STOP=1 <<'SQL' \
    | grep -q 'PG19_SMOKE_OK'
CREATE EXTENSION pgcrypto;
CREATE EXTENSION "uuid-ossp";
CREATE EXTENSION hstore;
CREATE EXTENSION pg_trgm;
CREATE EXTENSION pg_stat_statements;
CREATE COLLATION test_icu (provider = icu, locale = 'und');
SELECT 'PG19_SMOKE_OK' AS result;
SQL
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
