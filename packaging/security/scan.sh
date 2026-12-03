#!/bin/sh
set -eu

repo=${1:?repository}
sha=${2:?commit SHA}
output=$(realpath -m "${3:?output directory}")
scripts=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
test "$(git -C "$repo" rev-parse --verify "$sha^{commit}")" = "$sha"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
version=0.77.0
digest=c9504e6ff8184b91e8e7266c84ad8538f76347f1e5488e07cb083855883cd9a6
curl -fsSL --retry 3 "https://github.com/aquasecurity/trivy/releases/download/v$version/trivy_${version}_Linux-64bit.tar.gz" -o "$tmp/trivy.tar.gz"
printf '%s  %s\n' "$digest" "$tmp/trivy.tar.gz" | sha256sum --check
tar -xzf "$tmp/trivy.tar.gz" -C "$tmp" trivy
mkdir -p "$output" "$tmp/source"
git -C "$repo" archive -o "$tmp/source.tar" "$sha"
tar -xf "$tmp/source.tar" -C "$tmp/source"
# Rust production and development dependencies both belong in the report.
rm "$tmp/source/Cargo.toml" "$tmp/source/packaging/tools/Cargo.toml"
cd "$tmp"
"$tmp/trivy" fs --cache-dir "$tmp/cache" --scanners vuln --list-all-pkgs \
    --ignorefile /dev/null --no-progress --timeout 12m --format json --output "$output/trivy.json" source
"$tmp/trivy" version --cache-dir "$tmp/cache" --format json > "$output/database.json"
python3 "$scripts/report.py" "$sha" "$output"
