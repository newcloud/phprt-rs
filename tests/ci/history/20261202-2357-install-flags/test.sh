#!/usr/bin/env bash
# 验证 install 的 --reinstall（按已装方案重装）和 --reset（按默认配置重来）。
# 只跑到上游补丁检查的提示就结束，不真正下载或编译。
set -u
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
cd "$REPO" || exit 1
cargo build -q || exit 1

ROOT=$(mktemp -d /tmp/opencode/install-flags.XXXXXX)
mkdir -p "$ROOT/.phprt/nginx-1.31"
cat > "$ROOT/.phprt/nginx-1.31/state.json" <<'JSON'
{
  "version": 3,
  "active": true,
  "product": "nginx",
  "series": "1.31",
  "installed_version": "",
  "bindings": {},
  "sections": { "modules": { "http_ssl": {}, "http_stub_status": {}, "http_v2": {} } },
  "components": {
    "ngx-brotli": { "line": "1.0", "version": "1.0.0rc", "mode": "dynamic", "installed": false, "deps": {}, "features": [] }
  },
  "deps": {
    "brotli": { "line": "1.2", "version": "1.2.1", "features": [] },
    "libxcrypt": { "line": "4.5", "version": "4.5.2", "features": [] },
    "openssl": { "line": "3.5", "version": "3.5.9", "features": [] },
    "pcre2": { "line": "10.49", "version": "10.49", "features": [] },
    "zlib": { "line": "1.3", "version": "1.3.2", "features": [] }
  }
}
JSON

python3 - "$ROOT" "$REPO/recipes" <<'PY'
import os, pty, select, subprocess, sys, time

root, recipes = sys.argv[1], sys.argv[2]
base = ["cargo", "run", "-q", "--", "--root", root, "--recipes", recipes,
        "install", "nginx@1.31"]

def prompt(args, timeout=15):
    master, slave = pty.openpty()
    p = subprocess.Popen(base + args, stdin=slave, stdout=slave, stderr=slave,
                         close_fds=True)
    os.close(slave)
    out = b""
    deadline = time.time() + timeout
    while time.time() < deadline and p.poll() is None:
        r, _, _ = select.select([master], [], [], 0.5)
        if r:
            try:
                chunk = os.read(master, 65536)
            except OSError:
                break
            if not chunk:
                break
            out += chunk
            if "只查上面这些主线".encode() in out:
                break
    p.kill()
    p.wait()
    os.close(master)
    return out.decode("utf-8", "replace")

def fail(msg):
    print("FAIL:", msg)
    sys.exit(1)

reinstall = prompt(["--reinstall"])
if "zlib 1.3" not in reinstall:
    fail("--reinstall 应沿用已装记录的 zlib 1.3\n" + reinstall)
if "zlib-ng" in reinstall:
    fail("--reinstall 不应换到 zlib-ng\n" + reinstall)

reset = prompt(["--reset"])
if "zlib-ng 2.3" not in reset:
    fail("--reset 应按 bundle 默认用 zlib-ng 2.3\n" + reset)

for args, name in ((["--reinstall", "--reset"], "reinstall+reset"),
                   (["--reset", "--lock"], "reset+lock"),
                   (["--force"], "install --force")):
    master, slave = pty.openpty()
    p = subprocess.Popen(base + args, stdin=slave, stdout=slave, stderr=slave,
                         close_fds=True)
    os.close(slave)
    err = b""
    while True:
        try:
            chunk = os.read(master, 65536)
        except OSError:
            break
        if not chunk:
            break
        err += chunk
    p.wait()
    os.close(master)
    if p.returncode == 0:
        fail(f"{name} 应该报错")
    if b"error:" not in err and b"unexpected argument" not in err:
        fail(f"{name} 没有可读的错误\n" + err.decode("utf-8", "replace"))

print("ok")
PY
echo "临时 root: $ROOT"
