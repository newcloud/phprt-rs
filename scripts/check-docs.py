#!/usr/bin/env python3
"""检查 Markdown 相对链接。

用法：
    python3 scripts/check-docs.py check
    python3 scripts/check-docs.py check --root dist/staging

第一种检查仓库 docs/ 下的链接。第二种把 --root 当作发行包根目录，检查
<root>/docs 里的链接是否落在发行版白名单内，或指向包根的 packages/、bundles/。
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

RELEASE_DOCS = ("README.md", "GLOSSARY.md")
RELEASE_DIRS = ("manual", "design", "agents")
LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+(?:\s[^)]*)?)\)")


def is_external(target: str) -> bool:
    return target.startswith(("http://", "https://", "mailto:", "#"))


def strip_target(raw: str) -> str:
    target = raw.strip()
    if target.startswith("<") and target.endswith(">"):
        target = target[1:-1]
    return target.split("#", 1)[0]


def strip_fenced(text: str) -> str:
    lines = []
    fence = None
    for line in text.splitlines():
        marker = line.lstrip()[:3]
        if fence is None:
            if marker in ("```", "~~~"):
                fence = marker
                continue
            lines.append(line)
        elif line.lstrip().startswith(fence):
            fence = None
    return "\n".join(lines)


def collect_links(path: Path):
    text = strip_fenced(path.read_text(encoding="utf-8"))
    for match in LINK_RE.finditer(text):
        target = strip_target(match.group(1))
        if not target or is_external(target):
            continue
        yield path, target


def in_release_whitelist(rel: str) -> bool:
    if rel in RELEASE_DOCS:
        return True
    return any(rel == d or rel.startswith(d + "/") for d in RELEASE_DIRS)


def check_repo(docs: Path) -> list[str]:
    errors: list[str] = []
    for path in sorted(docs.rglob("*.md")):
        for source, target in collect_links(path):
            resolved = (source.parent / target).resolve()
            if not resolved.exists():
                errors.append(f"{source}: 链接不存在: {target}")
    return errors


def check_release(root: Path) -> list[str]:
    docs = root / "docs"
    errors: list[str] = []
    if not docs.is_dir():
        return [f"{docs}: 目录不存在"]

    for path in sorted(docs.rglob("*.md")):
        source_rel = path.relative_to(root).as_posix()
        if not in_release_whitelist(path.relative_to(docs).as_posix()):
            continue
        for source, target in collect_links(path):
            resolved = (source.parent / target).resolve()
            if not resolved.exists():
                errors.append(f"{source_rel}: 链接不存在: {target}")
                continue
            try:
                rel = resolved.relative_to(root.resolve()).as_posix()
            except ValueError:
                errors.append(f"{source_rel}: 链接指向发行包外: {target}")
                continue
            if rel.startswith(("packages/", "bundles/")):
                continue
            if rel.startswith("docs/"):
                docs_rel = rel[len("docs/") :]
                if in_release_whitelist(docs_rel):
                    continue
                errors.append(f"{source_rel}: 链接指向白名单外的文档: {target}")
                continue
            errors.append(f"{source_rel}: 链接不在白名单或 packages/ / bundles/ 内: {target}")
    return errors


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=["check"])
    parser.add_argument("--root", help="发行包根目录；省略时检查仓库 docs/")
    args = parser.parse_args()

    if args.root:
        root = Path(args.root)
        errors = check_release(root)
    else:
        root = Path(__file__).resolve().parent.parent
        errors = check_repo(root / "docs")

    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("docs links ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
