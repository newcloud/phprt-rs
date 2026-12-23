#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 组件间依赖与 feature 转发回归（plan / 单测；未跑完整实机构建矩阵）
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
cd "$ROOT"

cargo test --bin phprt component_
cargo test --test static_plan component_dependenc
python3 scripts/check-docs.py check
python3 scripts/check-bundles.py
