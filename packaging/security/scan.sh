#!/bin/sh
set -eu

repo=${1:?repository}
sha=${2:?commit SHA}
source=${3:?isolated source directory}
test "$(git -C "$repo" rev-parse --verify "$sha^{commit}")" = "$sha"
mkdir "$source"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
git -C "$repo" archive -o "$tmp" "$sha"
tar -xf "$tmp" -C "$source"
# Keep development dependencies in the Trivy report as well.
rm "$source/Cargo.toml" "$source/packaging/tools/Cargo.toml"
