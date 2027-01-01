#!/bin/bash
# jobserver 实测（JOBSERVER-MATRIX.md 第 2 步）。需要 make 4.4（宿主）、make 4.3（源码编到 $M43）、ninja 1.13。
# 16 个各 sleep 0.5s 的独立任务，3 个令牌 + 1 个隐式令牌：限住时 peak=4、约 2s；没限住 peak=16、约 0.5s。
set -e
H=$(cd "$(dirname "$0")" && pwd)/harness.py; W=${W:-/tmp/opencode/js}; M43=${M43:-$W/make43/bin/make}
mkdir -p $W/proj; cd $W
cat > proj/task.sh <<'T'
#!/bin/sh
echo "$(date +%s.%N) +" >> "$EVLOG"; sleep 0.5; echo "$(date +%s.%N) -" >> "$EVLOG"; touch "$1"
T
chmod +x proj/task.sh
{ echo 'all: '$(seq -f 'o%g' 1 16 | tr '\n' ' '); echo 'o%:'; printf '\t./task.sh $@\n'; } > proj/Makefile
{ echo 'rule t'; echo '  command = ./task.sh $out'; for i in $(seq 1 16); do echo "build n$i: t"; done; } > proj/build.ninja
{ echo 'all:'; printf '\t+ninja -f build.ninja\n'; } > proj/Makefile.sub
run(){ rm -f proj/o* proj/n* proj/.ninja_*; echo "== $*"; python3 $H "$@" || true; }
for m in make $M43; do for f in fifo pipe; do run $f 3 proj $m -f Makefile; run $f 3 proj $m -f Makefile.sub; done; done
for f in fifo pipe; do run $f 3 proj ninja -f build.ninja; done
