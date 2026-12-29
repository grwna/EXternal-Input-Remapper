#!/usr/bin/env bash
# Builds and stages Windows release assets with SHA256SUMS.txt, SHA512SUMS.txt,
# and a short verification note for GitHub release notes.
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
usage: tools/package_release.sh [options]

options:
  --tag <tag>                release tag (defaults to $GITHUB_REF_NAME)
  --out-dir <dir>            output directory for release assets (default: dist)
  --verification-md <path>   output path for verification markdown (default: verification.md)
  --no-build                 skip the build step
  -h, --help                 show this help message
EOF
}

warn() {
  if [[ "${GITHUB_ACTIONS:-}" == "true" ]]; then
    echo "::warning::$1"
  else
    printf 'warning: %s\n' "$1" >&2
  fi
}

fail() {
  if [[ "${GITHUB_ACTIONS:-}" == "true" ]]; then
    echo "::error::$1"
  else
    printf 'error: %s\n' "$1" >&2
  fi
  exit 1
}

tag="${GITHUB_REF_NAME:-}"
out_dir="dist"
verification_md="verification.md"
do_build=1
target="${RELEASE_TARGET:-x86_64-pc-windows-gnu}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tag)
      [[ $# -ge 2 ]] || { usage; exit 2; }
      tag="$2"
      shift 2
      ;;
    --out-dir)
      [[ $# -ge 2 ]] || { usage; exit 2; }
      out_dir="$2"
      shift 2
      ;;
    --verification-md)
      [[ $# -ge 2 ]] || { usage; exit 2; }
      verification_md="$2"
      shift 2
      ;;
    --no-build)
      do_build=0
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      printf 'error: unknown option: %s\n' "$1" >&2
      usage
      exit 2
      ;;
  esac
done

if [[ -z "$tag" ]]; then
  printf 'error: --tag or GITHUB_REF_NAME is required\n' >&2
  usage
  exit 2
fi

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd "$repo_root"

version=$(printf '%s' "$tag" | tr --complement 'A-Za-z0-9._-' '-')

if [[ "$do_build" -eq 1 ]]; then
  cargo build --locked --release --target "$target"
fi

exe_src="target/$target/release/input-remapper.exe"
[[ -f "$exe_src" ]] || fail "release binary not found at $exe_src"

rm -rf -- "$out_dir"
mkdir -p -- "$out_dir"

exe_name="input-remapper-${version}-x86_64-windows.exe"
cp -- "$exe_src" "$out_dir/$exe_name"
assets=("$exe_name")

(
  cd -- "$out_dir"
  sha256sum "${assets[@]}" > SHA256SUMS.txt
  sha512sum "${assets[@]}" > SHA512SUMS.txt
  sha256sum --check SHA256SUMS.txt
  sha512sum --check SHA512SUMS.txt
)

mkdir -p -- "$(dirname -- "$verification_md")"
{
  echo '## Verification'
  echo
  echo 'SHA-256 and SHA-512 checksums are published as `SHA256SUMS.txt` and `SHA512SUMS.txt`.'
  echo
  echo '```powershell'
  echo 'Get-FileHash .\input-remapper-'"$version"'-x86_64-windows.exe -Algorithm SHA256'
  echo '```'
} > "$verification_md"

declared=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
if [[ -n "$declared" && "${tag#v}" != "$declared" ]]; then
  warn "The tag $tag does not match Cargo.toml version $declared"
fi
