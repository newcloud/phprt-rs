#!/usr/bin/env bash
# pgsql 18 初步编译烟测：版本、ldd、initdb、pg_ctl、psql 建表读写。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
T="$ROOT/.phprt/pgsql-18.7"
RUN=/tmp/opencode/pgsql-smoke

"$T/bin/postgres" --version | grep -q 'PostgreSQL) 18.7'

ldd "$T/bin/psql" | grep -q "libpq.so.5 => $T/bin/../lib/libpq.so.5"
ldd "$T/bin/postgres" | grep -q "libssl.so.3 => $T/bin/../lib/phprt/libssl.so.3"
ldd "$T/bin/postgres" | grep -q "libz.so.1 => $T/bin/../lib/phprt/libz.so.1"

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p 55432" -w start
"$T/bin/psql" -h "$RUN" -p 55432 -U postgres -d postgres -v ON_ERROR_STOP=1 \
    -c "CREATE TABLE smoke (id int primary key, v text); INSERT INTO smoke VALUES (1, 'hello'); SELECT v FROM smoke WHERE id=1;" \
    | grep -q hello
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop

echo SMOKE_OK
