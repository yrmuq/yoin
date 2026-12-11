#!/bin/sh
set -eu
version="${1:?version}"
root="$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)"
metadata=packaging/flatpak/io.github.yrmuq.yoin.metainfo.xml
test "$(grep -Ec '^    <release version="[0-9]+\.[0-9]+\.[0-9]+"/>$' "$metadata")" = 1
sh "$root/packaging/release/tool.sh" bump "$version" "$PWD"
sed -i -E 's/^(    <release version=")[0-9]+\.[0-9]+\.[0-9]+("\/>)/\1'"$version"'\2/' "$metadata"
printf '%s\n' "$version" > VERSION
