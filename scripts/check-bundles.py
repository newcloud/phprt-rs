#!/usr/bin/env python3
"""检查仓库 Product Bundle 的文件名、Header、目录、Package 引用和唯一性。

用法（在仓库根目录执行）：

    python3 scripts/check-bundles.py

只检查元数据，不解析 Bundle 内容，不执行 Starlark Recipe。
"""

from __future__ import annotations

import re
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


def load_packages(root: Path) -> tuple[list[dict], list[str]]:
    packages: list[dict] = []
    errors: list[str] = []
    for path in collect_files(root / "packages", name="package.toml"):
        try:
            table = tomllib.loads(path.read_text(encoding="utf-8"))
        except Exception as err:  # noqa: BLE001
            errors.append(f"{path}: 不是合法的 TOML：{err}")
            continue
        name = table.get("name")
        kind = table.get("kind")
        if not isinstance(name, str) or not name:
            continue
        if "id" in table:
            errors.append(f"{path}: Package 不再声明手写 id（按作用域自然键定位）")
        raw_series = table.get("series")
        if isinstance(raw_series, str):
            series = [raw_series]
        elif isinstance(raw_series, list):
            series = raw_series
        else:
            series = []
        recipes = table.get("component_recipes")
        core = table.get("core_components")
        logical_product = table.get("product")
        if not isinstance(logical_product, str) or not logical_product:
            logical_product = name
        packages.append(
            {
                "kind": kind,
                "name": name,
                "product": logical_product,
                "series": series,
                "component_recipes": recipes if isinstance(recipes, dict) else {},
                "core_components": core if isinstance(core, list) else [],
                "path": path,
            }
        )
    return packages, errors


# 写进命令 / configure 字符串里的独立编译器命令：不跟随 --toolchain / Platform 的编译器族。
# 前面是行首、空白、引号、括号、; & | `，后面是空白或结尾；--disable-gcc-warnings 这类不算。
HARDCODED_COMPILER = re.compile(r"""(?:^|[\s"'(;&|`])(gcc|g\+\+|clang|clang\+\+|cc|c\+\+)(?=\s|$)""")
STRING_LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')


def check_hardcoded_compilers(root: Path) -> list[str]:
    """recipe 的字符串里不能直接写编译器命令；按 ctx["compiler"] 选的写法放行。"""
    out = []
    for path in collect_files(root / "packages", suffix=".star"):
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            code = line.split("#", 1)[0] if not line.lstrip().startswith("#") else ""
            if not code or 'ctx["compiler"]' in code:
                continue
            for literal in STRING_LITERAL.findall(code):
                # 只查命令 / configure 字符串：字典的 key（"gcc": …）和单独一个词的值
                # （profile env 的 "CC": "gcc"，会被编译器选择覆盖）不算。
                if " " not in literal.strip():
                    continue
                match = HARDCODED_COMPILER.search(literal)
                if match:
                    out.append(
                        f"{path.relative_to(root)}:{number}: 命令里写死了编译器 {match.group(1)}；"
                        f"用 $CC / $CXX，或按 ctx[\"compiler\"] 选"
                    )
    return out


def empty_sha256(root: Path) -> list[str]:
    """source.toml 里没填 sha256 的条目；新加的线可以先空着，回填前不要提交。"""
    out = []
    for path in collect_files(root / "packages", name="source.toml"):
        try:
            table = tomllib.loads(path.read_text(encoding="utf-8"))
        except Exception:  # noqa: BLE001 - load_packages 已报 TOML 错误
            continue
        for line, block in table.get("versions", {}).items():
            for artifact in block.get("artifacts", []):
                if not artifact.get("sha256", "").strip():
                    out.append(f"{path.relative_to(root)}: versions.{line} {artifact.get('version')} 没有 sha256")
    return out


def main() -> int:
    root = Path.cwd()
    for message in empty_sha256(root):
        print(f"warning: {message}", file=sys.stderr)
    compiler_errors = check_hardcoded_compilers(root)
    for message in compiler_errors:
        print(f"error: {message}", file=sys.stderr)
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
        for old in ("series", "package_name", "tag", "features"):
            if old in table:
                fail(rel, f"Product Bundle 的 {old} 必须写在 [product] 表里，不再使用顶层裸键")
        for old_table, hint in (
            ("dep_features", "[dep_options.<槽>.\"<包@线>\"]"),
            ("dep_variants", "[dep_options.<槽>.\"<包@线>\"] 的 variant"),
            ("component_presets", "[component_options.<组件>.\"<作用域>\"]"),
        ):
            if old_table in table:
                fail(rel, f"[{old_table}] 已被 {hint} 取代")
        for key, value in table.items():
            if key in {
                "product",
                "components",
                "deps",
                "dep_sources",
                "dep_options",
                "component_options",
                "default_components",
                "target",
            }:
                continue
            if not isinstance(value, dict):
                if key not in ("series", "package_name", "tag", "features"):
                    fail(
                        rel,
                        f"顶层键 {key!r} 不能是标量；组件默认线请写在 [components]，Header / 产品 features 写在 [product]",
                    )
            elif set(value) <= {"version", "pin"} and ("version" in value or "pin" in value):
                fail(
                    rel,
                    f"顶层键 {key!r} 不能写组件默认线表；请移到 [components].{key}",
                )

        product_table = table.get("product")
        if not isinstance(product_table, dict):
            fail(rel, "Product Bundle 缺少 [product] 表")
            continue
        allowed_product = {"product", "series", "package_name", "tag", "features"}
        for key in product_table:
            if key not in allowed_product:
                if key in ("name", "default", "package"):
                    fail(rel, f"Product Bundle 不能声明旧字段 {key}（固定 Header 为 product / series / package_name / tag）")
                else:
                    fail(rel, f"[product] 里未知字段 {key}")
        if "features" in product_table:
            features = product_table["features"]
            if not isinstance(features, list) or any(not isinstance(item, str) or not item for item in features):
                fail(rel, "[product].features 必须是字符串数组")

        header: dict[str, str] = {}
        for field in ("product", "series", "package_name", "tag"):
            value = product_table.get(field)
            if field not in product_table:
                fail(rel, f"缺少固定 Header 字段 {field}")
                continue
            if not isinstance(value, str):
                fail(rel, f"Header 字段 {field} 必须是字符串")
                continue
            if not value.strip():
                fail(rel, f"Header 字段 {field} 不能为空")
                continue
            header[field] = value

        components = table.get("components")
        if "components" in table and not isinstance(components, dict):
            fail(rel, "[components] 必须是表")
        if isinstance(components, dict):
            for name, spec in components.items():
                if not isinstance(spec, str) and not (
                    isinstance(spec, dict)
                    and set(spec) <= {"version", "pin"}
                    and isinstance(spec.get("version"), str)
                ):
                    fail(rel, f"[components].{name} 必须是版本线字符串或 {{ version, pin }} 表")
        default_components = table.get("default_components")
        if isinstance(default_components, dict):
            seen_default = False
            for line in path.read_text(encoding="utf-8").splitlines():
                stripped = line.strip()
                if not stripped.startswith("["):
                    continue
                end = stripped.find("]")
                if end < 0:
                    continue
                rest = stripped[end + 1 :].strip()
                if rest and not rest.startswith("#"):
                    continue
                header = stripped[1:end].strip()
                if seen_default:
                    fail(rel, f"[default_components] 必须是 Bundle 文件最后一个表（后面不能再跟 [{header}]）")
                    break
                if header == "default_components":
                    seen_default = True
            for name, spec in default_components.items():
                if not isinstance(spec, dict) or spec:
                    fail(
                        rel,
                        f"[default_components].{name} 只保留默认安装集合，条目写成 {{}}；Options 移到 [component_options]",
                    )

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

        matches = [package for package in packages if package["name"] == package_name]
        package = next((item for item in matches if series in item["series"]), None)
        if not matches:
            fail(rel, f"Product Package {package_name!r} 不存在")
        elif package is None:
            fail(rel, f"Package {package_name!r} 不支持系列 {series!r}")
        else:
            if package["kind"] != "product":
                fail(rel, f"Package {package_name!r} 的类型不是 product（实际 {package['kind']!r}）")
            if package["product"] != product:
                fail(
                    rel,
                    f"Package {package_name!r} 的逻辑产品 {package['product']!r} 与 Bundle 的 product={product!r} 不一致",
                )
            if isinstance(components, dict):
                bundled = set(package["component_recipes"]) | set(package["core_components"])
                for name in components:
                    if name in bundled:
                        fail(rel, f"[components] 里的 {name} 是 bundled 组件，没有独立版本线")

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
        return 1 if compiler_errors else 0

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
