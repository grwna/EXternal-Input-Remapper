#!/usr/bin/env bash
# Single entry point for formatting, linting, tests, and build checks.
# Used identically by developers, git hooks (.githooks/), and CI.
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"

mode="${1:-all}"
target="${CHECK_TARGET:-x86_64-pc-windows-gnu}"

run_fmt() {
  echo "==> format check"
  cargo fmt --check
}

run_lint() {
  echo "==> lint ($target)"
  cargo clippy --locked --target "$target" --all-targets -- -D warnings
}

run_test() {
  echo "==> test"
  cargo test --locked
}

run_build() {
  echo "==> build release ($target)"
  cargo build --locked --release --target "$target"
}

case "$mode" in
  fmt)
    run_fmt
    ;;
  all)
    run_fmt
    run_lint
    run_test
    run_build
    ;;
  *)
    printf 'usage: tools/check.sh [fmt|all]\n' >&2
    exit 2
    ;;
esac
