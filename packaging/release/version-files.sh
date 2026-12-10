#!/bin/sh
set -eu
version="${1:?version}"
root="$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)"
sh "$root/packaging/release/tool.sh" bump "$version" "$PWD"
printf '%s\n' "$version" > VERSION
