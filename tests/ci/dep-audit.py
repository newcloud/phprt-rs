#!/usr/bin/env python3
"""dep 全量审核：每个 dep 的每条版本线、shared / static，wrapper 和环境变量两条路径各编一次。

用法：
  tests/ci/dep-audit.py --out <目录> [--phprt <二进制>] [--only a,b,c] [--variants shared,static]
                        [--paths wrapper,env] [--lines all|default]
                        [--deps-variant shared|static] [--dep-lines openssl=3.5,ncurses=6.6,...]

- 两条路径各用一个根目录（<out>/root-wrapper、<out>/root-env）：同一节点两条路径 build_id 相同，
  共用 opt 会直接复用、等于没测。同一路径里闭包依赖只编一次，后面的包复用。
- 环境变量路径：复制资源目录（packages 软链接、bundles 复制），Platform Bundle 加
  [toolchain.ccwrap] enabled = false。
- 每个 (包, 线, 形态, 路径) 一次 install --type=runtime-lib，失败不停。
- 结果：<out>/results.tsv（一行一次）、<out>/summary.md（按包汇总，两条路径对比）。
"""
import argparse, hashlib, json, os, re, shutil, subprocess, sys, time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DL = Path("/home/z/testphp/downloads")
BASE_LIBS = re.compile(r"/(lib64|lib)/(libc|libm|libpthread|libdl|librt|libgcc_s|libstdc\+\+|ld-linux|libresolv|libutil|libcrypt)[.-]")


def lines_of(dep):
    src = REPO / "packages/dep" / dep / "source.toml"
    if not src.is_file():
        return []
    return re.findall(r'^\[versions\."([^"]+)"\]', src.read_text(), re.M)


def env_resources(out):
    res = out / "res-env"
    if res.exists():
        return res
    res.mkdir(parents=True)
    (res / "packages").symlink_to(REPO / "packages")
    shutil.copytree(REPO / "bundles", res / "bundles")
    plat = res / "bundles/platform/fedora43.toml"
    text = plat.read_text()
    # 加在第一个 [toolchain.*] 段前面：Bundle 声明头要留在文件开头。
    i = text.index("\n[toolchain")
    plat.write_text(text[: i + 1] + "[toolchain.ccwrap]\nenabled = false\n" + text[i:])
    return res


def opt_dirs(root):
    opt = root / ".phprt/opt"
    return {p.name for p in opt.iterdir()} if opt.is_dir() else set()


def check_prefix(prefix, root):
    """产物检查：ldd 缺库 / 落到系统非基础库；RPATH 含构建目录。返回 (问题列表, 备注列表)。
    系统库依赖（libc 等基础库以外的宿主库）单独放备注，不算失败。"""
    issues = []
    notes = []
    build = str(root / ".phprt/build")
    for f in prefix.rglob("*"):
        if not f.is_file() or f.is_symlink():
            continue
        try:
            head = f.open("rb").read(4)
        except OSError:
            continue
        if head != b"\x7fELF":
            continue
        d = subprocess.run(["readelf", "-d", str(f)], capture_output=True, text=True).stdout
        if build in d:
            issues.append(f"RPATH 含构建目录: {f.name}")
        if "(NEEDED)" not in d:
            continue
        ldd = subprocess.run(["ldd", str(f)], capture_output=True, text=True, env={"PATH": os.environ["PATH"]}).stdout
        for line in ldd.splitlines():
            if "not found" in line:
                issues.append(f"缺库 {f.name}: {line.strip()}")
            m = re.search(r"=> (/\S+)", line)
            if m and ".phprt/opt" not in m.group(1) and not BASE_LIBS.search(m.group(1)):
                notes.append(f"系统库 {f.name}: {m.group(1)}")
    return sorted(set(issues))[:8], sorted(set(notes))[:20]


def leaks_of(batch, dep):
    f = batch / "ccwrap-leak.log"
    if not f.is_file():
        return []
    out = set()
    for line in f.read_text(errors="ignore").splitlines():
        parts = line.split("\t")
        if len(parts) >= 2 and re.search(rf"\] {re.escape(dep)}[ (]", parts[0]):
            out.add(parts[1])
    return sorted(out)


_NEEDS_CACHE = {}


def needed_deps(dep):
    """从 recipe 的 needs = [...] 里取直接依赖名（含 feature 里的 needs）。"""
    if dep in _NEEDS_CACHE:
        return _NEEDS_CACHE[dep]
    d = REPO / "packages/dep" / dep
    names = set()
    if d.is_dir():
        for f in d.glob("*.star"):
            for m in re.finditer(r"needs\s*=\s*\[([^\]]*)\]", f.read_text()):
                names.update(re.findall(r'"([A-Za-z0-9_.+-]+)"', m.group(1)))
    names.discard(dep)
    _NEEDS_CACHE[dep] = names
    return names


def dep_closure(dep):
    seen, stack = set(), [dep]
    while stack:
        cur = stack.pop()
        for n in needed_deps(cur):
            if n not in seen:
                seen.add(n)
                stack.append(n)
    return seen


def check_prefix_dep_args(args, dep):
    """--dep-lines 里只传本包闭包真正用到的槽，否则 phprt 报“写闭包里没有的库”。"""
    closure = dep_closure(dep)
    out = []
    for slot, line in sorted(args.dep_lines.items()):
        if slot in closure and slot != dep:
            out += ["--dep", f"{slot}={line}"]
    return out


def run_one(args, path, res, root, dep, line, variant):
    tag = f"{dep}@{line}-{variant}"
    dep_args = check_prefix_dep_args(args, dep)
    suffix = ""
    if args.deps_variant != "shared":
        suffix += f"-deps{args.deps_variant}"
    if args.dep_lines:
        suffix += "-" + hashlib.sha1(json.dumps(sorted(args.dep_lines.items())).encode()).hexdigest()[:6]
    batch_name = f"{path}-{tag}{suffix}".replace("/", "_")
    before = opt_dirs(root)
    cmd = [args.phprt, "--resources", str(res), "--download-dir", str(DL), "install",
           "--type=runtime-lib", f"{dep}@{line}", "--lib-variant", variant,
           "--deps-variant", args.deps_variant, *dep_args,
           "--ui", "plain", "--log-batch", batch_name]
    t0 = time.time()
    p = subprocess.run(cmd, cwd=root, capture_output=True, text=True)
    wall = round(time.time() - t0)
    text = p.stdout + p.stderr
    batch = root / ".phprt/build/logs" / batch_name
    (batch / "audit-console.txt").parent.mkdir(parents=True, exist_ok=True)
    (batch / "audit-console.txt").write_text(text)
    row = {"path": path, "dep": dep, "line": line, "variant": variant, "rc": p.returncode, "wall": wall,
           "status": "ok", "detail": "", "build_id": "", "built": 0, "issues": [], "notes": []}
    m = re.search(r"编译完成: (\d+) 个", text)
    row["built"] = int(m.group(1)) if m else 0
    if p.returncode != 0:
        err = next((l for l in text.splitlines() if l.startswith("error:")), text.strip().splitlines()[-1:] or [""])
        err = err if isinstance(err, str) else err[0]
        if re.search(r"不支持 (static|shared)|没有 (static|shared)|只支持|lib-variant", err):
            row["status"] = "不支持"
        elif "--dep" in err and "指定版本" in err:
            row["status"] = "需指定依赖线"
        else:
            row["status"] = "失败"
        row["detail"] = err[:200]
        return row
    prefix = None
    for name in sorted(opt_dirs(root) - before) or sorted(opt_dirs(root)):
        if name.startswith(f"{dep}-") or re.match(rf"[a-z0-9_-]+-", name) and dep in name:
            prefix = root / ".phprt/opt" / name
    # 按输出里真正给的前缀和 build_id 取，不靠名字正则：版本号（如 abseil 的 20230802）也由十六进制数字组成
    # 时，会被误当成哈希后缀。
    m = re.findall(rf"\[deps\] {re.escape(dep)}[^\n]*?编译 → (\S+/opt/\S+)  build_id=([0-9a-f]+)", text)
    if m:
        prefix = Path(m[-1][0])
        row["build_id"] = m[-1][1][:8]
    if prefix and prefix.is_dir():
        issues, notes = check_prefix(prefix, root)
    else:
        issues, notes = ["找不到 opt 前缀"], []
    row["notes"] = notes
    if path == "wrapper":
        issues += [f"泄漏 {x}" for x in leaks_of(batch, dep)]
    if batch.is_dir():
        for log in batch.glob("*.log"):
            if "Ignoring jobserver" in log.read_text(errors="ignore"):
                issues.append(f"Ignoring jobserver: {log.name}")
        st = batch / "steps.tsv"
        if st.is_file():
            sc = subprocess.run([sys.executable, str(REPO / "tests/ci/sched-check.py"), str(st)], capture_output=True, text=True).stdout
            issues += [l.strip() for l in sc.splitlines() if "BAD" in l]
    row["issues"] = issues
    if issues:
        row["status"] = "有问题"
    elif notes:
        row["detail"] = "备注: " + "; ".join(notes)
    return row


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--phprt", default=str(Path.home() / ".cargo/target/debug/phprt"))
    ap.add_argument("--only", default="")
    ap.add_argument("--variants", default="shared,static")
    ap.add_argument("--paths", default="wrapper,env")
    ap.add_argument("--lines", default="all", choices=["all", "default"])
    ap.add_argument("--min-free-gb", type=float, default=5.0)
    ap.add_argument("--deps-variant", default="shared", choices=["shared", "static"])
    ap.add_argument("--dep-lines", default="",
                    help="只对审核命令生效的依赖线默认值，逗号分隔：openssl=3.5,ncurses=6.6")
    args = ap.parse_args()
    raw_dep_lines = args.dep_lines
    args.dep_lines = {}
    for pair in filter(None, (x.strip() for x in raw_dep_lines.split(","))):
        if "=" not in pair:
            ap.error(f"--dep-lines 每项要写 槽=线：{pair}")
        slot, line = pair.split("=", 1)
        args.dep_lines[slot.strip()] = line.strip()
    out = Path(args.out).resolve()
    out.mkdir(parents=True, exist_ok=True)
    meta = {"deps_variant": args.deps_variant, "dep_lines": args.dep_lines}
    meta_path = out / "meta.json"
    if meta_path.is_file():
        old = json.loads(meta_path.read_text())
        if old != meta:
            print(f"错误：{out} 已有不同参数的审核（{old}），请换 --out 目录", file=sys.stderr)
            sys.exit(2)
    else:
        meta_path.write_text(json.dumps(meta, ensure_ascii=False, indent=2) + "\n")
    deps = sorted(p.name for p in (REPO / "packages/dep").iterdir() if p.is_dir())
    if args.only:
        deps = [d for d in deps if d in args.only.split(",")]
    results = out / "results.tsv"
    done = set()
    if results.is_file():
        for l in results.read_text().splitlines()[1:]:
            f = l.split("\t")
            done.add(tuple(f[:4]))
    else:
        results.write_text("path\tdep\tline\tvariant\tstatus\trc\twall_s\tbuilt\tbuild_id\tdetail\n")
    for path in args.paths.split(","):
        res = REPO if path == "wrapper" else env_resources(out)
        root = out / f"root-{path}"
        root.mkdir(exist_ok=True)
        for dep in deps:
            ls = lines_of(dep)
            if args.lines == "default":
                ls = ls[-1:]
            for line in ls:
                for variant in args.variants.split(","):
                    if (path, dep, line, variant) in done:
                        continue
                    free = shutil.disk_usage(out).free / 2**30
                    if free < args.min_free_gb:
                        print(f"停止：{out} 所在磁盘只剩 {free:.1f}G（--min-free-gb {args.min_free_gb}）；"
                              "清理后重跑同一命令会从断点继续", flush=True)
                        summarize(out)
                        sys.exit(3)
                    row = run_one(args, path, res, root, dep, line, variant)
                    detail = row["detail"] or "; ".join(row["issues"])
                    with results.open("a") as f:
                        f.write("\t".join(str(x) for x in [path, dep, line, variant, row["status"], row["rc"],
                                                          row["wall"], row["built"], row["build_id"], detail]) + "\n")
                    print(f"{path:7} {dep}@{line} {variant:6} {row['status']} {row['wall']}s {detail[:120]}", flush=True)
    summarize(out)


def is_meson(dep):
    return any("build = meson(" in f.read_text() for f in (REPO / "packages/dep" / dep).glob("*.star"))


def expected_meson_diff(dep):
    if is_meson(dep):
        return True
    return any(is_meson(n) for n in dep_closure(dep) if (REPO / "packages/dep" / n).is_dir())


def summarize(out):
    rows = [l.split("\t") for l in (out / "results.tsv").read_text().splitlines()[1:]]
    meta = json.loads((out / "meta.json").read_text()) if (out / "meta.json").is_file() else {}
    by = {}
    for r in rows:
        by.setdefault((r[1], r[2], r[3]), {})[r[0]] = r
    lines = ["# dep 审核结果", "", "| 包 | 线 | 形态 | wrapper | env | build_id 一致 | 说明 |", "| --- | --- | --- | --- | --- | --- | --- |"]
    bad = 0
    for (dep, line, variant), p in sorted(by.items()):
        w, e = p.get("wrapper"), p.get("env")
        same = "—"
        if w and e and w[8] and e[8]:
            same = "是" if w[8] == e[8] else f"否 {w[8]}/{e[8]}"
            # meson 节点走 wrapper 用带 keep_rpath 的 meson，meson 签名进节点签名：两条路径本来就不同；
            # 依赖闭包里有 meson 包时 build_id 传递依赖也会不同。
            if same.startswith("否") and expected_meson_diff(dep):
                same = "预期不同（meson 闭包）" if not is_meson(dep) else "预期不同（meson）"
        note = "；".join(x[9] for x in (w, e) if x and x[9])[:300]
        ws, es = (w[4] if w else "—"), (e[4] if e else "—")
        if ws not in ("ok", "不支持", "—") or es not in ("ok", "不支持", "—") or same.startswith("否"):
            bad += 1
        lines.append(f"| {dep} | {line} | {variant} | {ws} | {es} | {same} | {note} |")
    extra = ""
    if meta:
        extra = f"（deps-variant: {meta.get('deps_variant', 'shared')}"
        if meta.get("dep_lines"):
            extra += "；dep-lines: " + ", ".join(f"{k}={v}" for k, v in sorted(meta["dep_lines"].items()))
        extra += "）"
    lines[1:1] = [f"\n共 {len(by)} 组，需要看的 {bad} 组。{extra}\n"]
    (out / "summary.md").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
