#!/usr/bin/env bash
# Bundle 统一选择范围 Options DSL 完整验收：
# 解析/合并/求解、State v12 与 migrated 快照、离选校验、Bundle 迁移与文档同步。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace -- --include-ignored
cargo build --workspace --release
python3 scripts/check-docs.py check
python3 scripts/check-bundles.py
git diff --check
