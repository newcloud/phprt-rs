#!/usr/bin/env python3
"""依赖隔离检查：一个实例用到的 opt dep 前缀里的每个 ELF，清空 LD_LIBRARY_PATH 单独 ldd，
凡是由本实例某个 dep 提供的 SONAME，都必须解析到那个 dep 的前缀，不能落到系统同名库。

用法：check-opt-isolation.py <项目根> <产品树相对路径，如 .phprt/php-8.5.14>
读 <产品树>/.phprt-deps.json 得到 dep 前缀（<opt>/<包>-<版本>-<build_id 前 8 位>）。
退出码 0 = 全部通过；1 = 有违规（逐条打印）。
"""
import json
import os
import subprocess
import sys


def is_elf(path):
    try:
        with open(path, "rb") as fh:
            return fh.read(4) == b"\x7fELF"
    except OSError:
        return False


def soname(path):
    out = subprocess.run(["readelf", "-d", path], capture_output=True, text=True).stdout
    for line in out.splitlines():
        if "(SONAME)" in line and "[" in line:
            return line.split("[", 1)[1].split("]", 1)[0]
    return os.path.basename(path)


def ldd(path):
    env = dict(os.environ, LD_LIBRARY_PATH="")
    out = subprocess.run(["ldd", path], capture_output=True, text=True, env=env)
    text = out.stdout + out.stderr
    if "not a dynamic executable" in text or "不是动态可执行文件" in text:
        return None
    resolved = {}
    for line in text.splitlines():
        if "=>" not in line:
            continue
        name, rest = line.split("=>", 1)
        target = rest.strip().split(" (")[0].strip()
        resolved[name.strip()] = target
    return resolved


def main():
    root, tree = sys.argv[1], sys.argv[2]
    tree = os.path.join(root, tree)
    deps = json.load(open(os.path.join(tree, ".phprt-deps.json")))
    opt = os.path.join(root, ".phprt", "opt")
    prefixes = {}
    for slot, variants in deps.items():
        for variant, entry in variants.items():
            name = f"{entry['package']}-{entry['version']}-{entry['build_id'][:8]}"
            prefix = os.path.realpath(os.path.join(opt, name))
            if os.path.isdir(prefix):
                prefixes[(slot, variant)] = prefix
    # SONAME -> 提供它的前缀
    providers = {}
    elves = []
    for (slot, variant), prefix in sorted(prefixes.items()):
        for base, _dirs, files in os.walk(prefix):
            for fname in files:
                path = os.path.join(base, fname)
                if os.path.islink(path) or not is_elf(path):
                    continue
                elves.append(((slot, variant), path))
                if ".so" in fname:
                    providers.setdefault(soname(path), set()).add(prefix)
    errors = []
    checked = 0
    for (slot, variant), path in elves:
        resolved = ldd(path)
        if resolved is None:
            continue
        checked += 1
        for name, target in resolved.items():
            if name not in providers:
                continue
            if target == "not found":
                errors.append(f"{path}: {name} not found")
                continue
            real = os.path.realpath(target)
            if not any(real.startswith(p + "/") for p in providers[name]):
                errors.append(f"{path}: {name} -> {target}（应在 {' / '.join(sorted(providers[name]))}）")
    print(f"dep 前缀 {len(prefixes)} 个，动态 ELF {checked} 个，违规 {len(errors)} 条")
    for line in errors:
        print("  " + line)
    sys.exit(1 if errors else 0)


if __name__ == "__main__":
    main()
