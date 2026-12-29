#!/bin/sh
set -eu

version=8.30.1
os=$(uname -s | tr '[:upper:]' '[:lower:]')
arch=$(uname -m)
case "$arch" in
  aarch64|arm64) arch=arm64 ;;
  x86_64|amd64) arch=x64 ;;
  i386|i686) arch=x32 ;;
  *) echo "Unsupported runner architecture: $arch" >&2; exit 2 ;;
esac
case "$os" in
  linux|darwin) ;;
  *) echo "Unsupported runner operating system: $os" >&2; exit 2 ;;
esac

asset="gitleaks_${version}_${os}_${arch}.tar.gz"
base_url="https://github.com/gitleaks/gitleaks/releases/download/v${version}"
tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT HUP INT TERM
curl -fsSLo "$tmp_dir/$asset" "$base_url/$asset"
curl -fsSLo "$tmp_dir/checksums.txt" "$base_url/gitleaks_${version}_checksums.txt"
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp_dir/$asset" | awk '{print $1}')
else
  actual=$(shasum -a 256 "$tmp_dir/$asset" | awk '{print $1}')
fi
expected=$(awk -v asset="$asset" '$2 == asset { print $1 }' "$tmp_dir/checksums.txt")
if [ -z "$expected" ]; then
  echo "No published checksum found for $asset" >&2
  exit 1
fi
if [ "$actual" != "$expected" ]; then
  echo "Checksum mismatch for $asset" >&2
  exit 1
fi
tar -xzf "$tmp_dir/$asset" -C "$tmp_dir" gitleaks
"$tmp_dir/gitleaks" git --redact
