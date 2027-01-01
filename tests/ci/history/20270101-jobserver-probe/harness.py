#!/usr/bin/env python3
# jobserver 实测：建 fifo 或 pipe 形式的令牌池（tokens 个令牌，不含子进程自带的 1 个隐式令牌），
# 设 MAKEFLAGS 后跑一条命令；每个任务开始 / 结束各记一行，算最大同时运行数。
# 用法：harness.py <fifo|pipe> <tokens> <工作目录> <命令...>
import os, subprocess, sys, tempfile, time

mode, tokens, work = sys.argv[1], int(sys.argv[2]), os.path.abspath(sys.argv[3])
cmd = sys.argv[4:]
log = os.path.join(work, "events.log")
if os.path.exists(log):
    os.remove(log)
env = dict(os.environ, EVLOG=log)
pass_fds = ()
if mode == "fifo":
    path = tempfile.mktemp(prefix="js-", dir="/tmp/opencode/js")
    os.mkfifo(path)
    rw = os.open(path, os.O_RDWR)          # 自己保持一端打开，令牌留在 fifo 里
    os.write(rw, b"+" * tokens)
    env["MAKEFLAGS"] = f" -j{tokens + 1} --jobserver-auth=fifo:{path}"
else:
    r, w = os.pipe()
    os.set_inheritable(r, True)
    os.set_inheritable(w, True)
    os.write(w, b"+" * tokens)
    pass_fds = (r, w)
    env["MAKEFLAGS"] = f" -j{tokens + 1} --jobserver-fds={r},{w} --jobserver-auth={r},{w}"
t0 = time.time()
p = subprocess.run(cmd, cwd=work, env=env, pass_fds=pass_fds, capture_output=True, text=True)
wall = time.time() - t0
cur = peak = 0
events = []
if os.path.exists(log):
    for line in open(log):
        t, k = line.split()
        events.append((float(t), 1 if k == "+" else -1))
for _, d in sorted(events, key=lambda e: (e[0], e[1])):
    cur += d
    peak = max(peak, cur)
msgs = [l for l in (p.stdout + p.stderr).splitlines() if "jobserver" in l.lower() or "error" in l.lower() or "warning" in l.lower()]
print(f"rc={p.returncode} peak={peak} tasks={len(events)//2} wall={wall:.1f}s")
for m in sorted(set(msgs))[:4]:
    print("   ", m[:200])
if mode == "fifo":
    os.close(rw)
    os.remove(path)
