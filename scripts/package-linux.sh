#!/usr/bin/env bash
# Build the one-file Linux package: dist/lan-mouse-linux-x86_64.tar.gz
# The tarball holds the release binaries and install-linux.sh.
# Usage: scripts/package-linux.sh [--dist DIR] [--out FILE]
set -eu

dist_dir="dist"
out="dist/lan-mouse-linux-x86_64.tar.gz"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dist)
      [ "$#" -ge 2 ] || { echo "package-linux: --dist needs a folder" >&2; exit 2; }
      shift
      dist_dir="$1"
      ;;
    --out)
      [ "$#" -ge 2 ] || { echo "package-linux: --out needs a file" >&2; exit 2; }
      shift
      out="$1"
      ;;
    -h|--help)
      echo "Usage: package-linux.sh [--dist DIR] [--out FILE]"
      exit 0
      ;;
    *) echo "package-linux: unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

[ -f "$dist_dir/lan-mouse-linux-x86_64" ] || {
  echo "package-linux: missing $dist_dir/lan-mouse-linux-x86_64" >&2
  exit 1
}
[ -f "$dist_dir/install-linux.sh" ] || {
  echo "package-linux: missing $dist_dir/install-linux.sh" >&2
  exit 1
}

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

cp "$dist_dir/lan-mouse-linux-x86_64" "$dist_dir/install-linux.sh" "$stage/"
chmod 0755 "$stage/lan-mouse-linux-x86_64" "$stage/install-linux.sh"
for name in lan-mouse-ui lan-mouse-command-center; do
  if [ -f "$dist_dir/$name" ]; then
    cp "$dist_dir/$name" "$stage/"
    chmod 0755 "$stage/$name"
  fi
done

mkdir -p "$(dirname "$out")"
tar -C "$stage" -czf "$out" .
echo "built $out"
