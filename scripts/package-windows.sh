#!/usr/bin/env bash
# Build the one-file Windows package: dist/lan-mouse-windows-x86_64.zip
# The zip holds the release exe, install-windows.ps1 and install-windows.cmd.
# Usage: scripts/package-windows.sh [--dist DIR] [--out FILE]
set -eu

dist_dir="dist"
out="dist/lan-mouse-windows-x86_64.zip"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dist)
      [ "$#" -ge 2 ] || { echo "package-windows: --dist needs a folder" >&2; exit 2; }
      shift
      dist_dir="$1"
      ;;
    --out)
      [ "$#" -ge 2 ] || { echo "package-windows: --out needs a file" >&2; exit 2; }
      shift
      out="$1"
      ;;
    -h|--help)
      echo "Usage: package-windows.sh [--dist DIR] [--out FILE]"
      exit 0
      ;;
    *) echo "package-windows: unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

for f in lan-mouse-windows-x86_64.exe install-windows.ps1 install-windows.cmd; do
  [ -f "$dist_dir/$f" ] || {
    echo "package-windows: missing $dist_dir/$f" >&2
    exit 1
  }
done

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cp "$dist_dir/lan-mouse-windows-x86_64.exe" "$dist_dir/install-windows.ps1" "$dist_dir/install-windows.cmd" "$stage/"

mkdir -p "$(dirname "$out")"
rm -f "$out"
zip -q -j "$out" "$stage"/*
echo "built $out"
