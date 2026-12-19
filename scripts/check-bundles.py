#!/usr/bin/env python3
"""检查仓库 Product Bundle 的文件名、Header、目录、Package 引用和唯一性。

用法（在仓库根目录执行）：

    python3 scripts/check-bundles.py

只检查元数据，不解析 Bundle 内容，不执行 Starlark Recipe。
"""

from __future__ import annotations

import sys
import tomllib
from pathlib import Path


def validate_name_identifier(value: str) -> bool:
    if not value or value in {".", ".."}:
        return False
    if value.startswith(".") or value.endswith("."):
        return False
    return all(ch.isascii() and (ch.isalnum() or ch in "._-") for ch in value)


def validate_tag(value: str) -> bool:
    if not value:
        return False
    if not all(ch.isascii() and (ch.islower() or ch.isdigit() or ch == "-") for ch in value):
        return False
    if value.startswith("-") or value.endswith("-") or "--" in value:
        return False
    return True


def generate_target(product: str, tag: str) -> str:
    return product if tag == "default" else f"{product}-{tag}"


def expected_filename(product: str, series: str, tag: str) -> str:
    if tag == "default":
        return f"{product}@{series}.toml"
    return f"{product}-{tag}@{series}.toml"


def collect_files(root: Path, name: str | None = None, suffix: str | None = None) -> list[Path]:
    if not root.is_dir():
        return []
    out: list[Path] = []
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        if name is not None and path.name != name:
            continue
        if suffix is not None and path.suffix != suffix:
            continue
        out.append(path)
    return sorted(out)


def load_packages(root: Path) -> tuple[dict[str, dict], list[str]]:
    packages: dict[str, dict] = {}
    errors: list[str] = []
    for path in collect_files(root / "packages", name="package.toml"):
        try:
            table = tomllib.loads(path.read_text(encoding="utf-8"))
        except Exception as err:  # noqa: BLE001
            errors.append(f"{path}: 不是合法的 TOML：{err}")
            continue
        package_id = table.get("id")
        if not isinstance(package_id, str) or not package_id:
            continue
        packages[package_id] = {
            "kind": table.get("kind"),
            "name": table.get("name"),
            "series": table.get("series") if isinstance(table.get("series"), list) else [],
            "path": path,
        }
    return packages, errors


def main() -> int:
    root = Path.cwd()
    packages, package_errors = load_packages(root)
    errors: list[tuple[Path | None, str, list[Path]]] = [
        (None, message, []) for message in package_errors
    ]

    def fail(path: Path, message: str, conflicting: list[Path] | None = None) -> None:
        errors.append((path, message, conflicting or []))

    seen_tags: dict[tuple[str, str, str], Path] = {}
    seen_targets: dict[tuple[str, str], Path] = {}

    for path in collect_files(root / "bundles" / "product", suffix=".toml"):
        rel = path.relative_to(root)
        try:
            table = tomllib.loads(path.read_text(encoding="utf-8"))
        except Exception as err:  # noqa: BLE001
            fail(rel, f"不是合法的 TOML：{err}")
            continue

        for forbidden in ("name", "default", "package"):
            if forbidden in table:
                fail(
                    rel,
                    f"Product Bundle 不能声明旧字段 {forbidden}（固定 Header 为 product / series / package_name / tag）",
                )

        header: dict[str, str] = {}
        for field in ("product", "series", "package_name", "tag"):
            value = table.get(field)
            if field not in table:
                fail(rel, f"缺少固定 Header 字段 {field}")
                continue
            if not isinstance(value, str):
                fail(rel, f"Header 字段 {field} 必须是字符串")
                continue
            if not value.strip():
                fail(rel, f"Header 字段 {field} 不能为空")
                continue
            header[field] = value

        if len(header) != 4:
            continue

        product = header["product"]
        series = header["series"]
        tag = header["tag"]
        package_name = header["package_name"]

        if not validate_name_identifier(product):
            fail(rel, f"product={product!r} 含非法字符")
        if not validate_name_identifier(series):
            fail(rel, f"series={series!r} 含非法字符")
        if not validate_tag(tag):
            fail(rel, f"tag={tag!r} 不合法（只允许小写 ASCII 字母、数字和单个连字符）")

        expected = expected_filename(product, series, tag)
        if path.name != expected:
            if tag == "default" and path.stem.split("@", 1)[0].endswith("-default"):
                fail(
                    rel,
                    f"default tag 的文件名必须省略 tag（实际 {path.name}，期望 {expected}）",
                )
            else:
                fail(rel, f"文件名与 Header 不一致（实际 {path.name}，期望 {expected}）")

        parent = path.parent.name
        if parent != product:
            fail(rel, f"所在目录 {parent!r} 与 Header 的 product={product!r} 不一致")

        package = packages.get(package_name)
        if package is None:
            fail(rel, f"Product Package {package_name!r} 不存在")
        else:
            if package["kind"] != "product":
                fail(rel, f"Package {package_name!r} 的类型不是 product（实际 {package['kind']!r}）")
            if package["name"] != product:
                fail(
                    rel,
                    f"Package {package_name!r} 的逻辑产品 {package['name']!r} 与 Bundle 的 product={product!r} 不一致",
                )
            if series not in package["series"]:
                fail(rel, f"Package {package_name!r} 不支持系列 {series!r}")

        tag_key = (product, series, tag)
        if tag_key in seen_tags:
            fail(
                rel,
                f"tag {tag!r} 在 {product}@{series} 下重复",
                [seen_tags[tag_key], rel],
            )
        else:
            seen_tags[tag_key] = rel

        target_name = generate_target(product, tag)
        target_key = (target_name, series)
        if target_key in seen_targets:
            fail(
                rel,
                f"安装目标 {target_name}@{series} 冲突",
                [seen_targets[target_key], rel],
            )
        else:
            seen_targets[target_key] = rel

    if not errors:
        return 0

    print("Product Bundle validation failed:", file=sys.stderr)
    for path, message, conflicting in errors:
        print("", file=sys.stderr)
        if path is not None:
            print("File:", file=sys.stderr)
            print(f"  {path}", file=sys.stderr)
            print("", file=sys.stderr)
        print("Error:", file=sys.stderr)
        print(f"  {message}", file=sys.stderr)
        if conflicting:
            print("", file=sys.stderr)
            print("Conflicting bundles:", file=sys.stderr)
            for item in conflicting:
                print(f"  {item}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
