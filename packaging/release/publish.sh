#!/bin/sh
# Copyright (C) 2026 yrmuq
# SPDX-License-Identifier: GPL-3.0-or-later
# Publish a verified stable AppImage and Flatpak installer for one annotated version tag.
set -eu

TAG="${1:?tag}"
ROOT="$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)"
cd "${2:-$ROOT}"
mode=${3:-publish}

VER="${TAG#v}"
printf '%s\n' "$VER" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || {
    echo "tag ${TAG} is not a version" >&2
    exit 1
}
git tag -l --format='%(contents)' "$TAG" > notes.md
if ! grep -q '[^[:space:]]' notes.md; then
    echo "the annotated tag message is the release notes, and it is empty" >&2
    exit 1
fi
if grep -E 'Test build|chmod |\./yoin' notes.md; then
    echo "release notes must not include run commands or a test-build banner" >&2
    exit 1
fi

IMAGE="dist/yoin-x86_64.AppImage"
SUM="${IMAGE}.sha256"
ZSYNC="${IMAGE}.zsync"
FLATPAK="dist/io.github.yrmuq.yoin.flatpakref"
test -s "$IMAGE"
test -s "$SUM"
test -s "$ZSYNC"
test -s "$FLATPAK"
grep -Fx 'Branch=stable' "$FLATPAK"
grep -Fx 'Url=https://yrmuq.github.io/yoin/flatpak/repo/' "$FLATPAK"
update="gh-releases-zsync|yrmuq|yoin|latest|yoin-x86_64.AppImage.zsync"
test "$(sha256sum "$IMAGE" "$ZSYNC" | sed 's@  dist/@  @')" = "$(cat "$SUM")"
test "$(readelf --string-dump=.upd_info "$IMAGE" | sed -n 's/^ *\[ *0\]  //p')" = "$update"
header="$(LC_ALL=C sed '/^$/q' "$ZSYNC")"
printf '%s\n' "$header" | grep -Fx "Filename: $(basename "$IMAGE")"
printf '%s\n' "$header" | grep -Fx "Length: $(wc -c < "$IMAGE" | tr -d ' ')"
printf '%s\n' "$header" | grep -Fx "SHA-1: $(sha1sum "$IMAGE" | cut -d ' ' -f 1)"
[ "$mode" != verify ] || exit 0
repo="${GITHUB_REPOSITORY:?repository}"
if existing=$(gh release view "$TAG" --repo "$repo" --json isDraft,isPrerelease,assets 2>/dev/null); then
    printf '%s\n' "$existing" | jq -e --arg image "$(basename "$IMAGE")" --arg flatpak "$(basename "$FLATPAK")" \
        '(.isPrerelease | not) and all(.assets[]; .name == $image or .name == ($image + ".sha256") or .name == ($image + ".zsync") or .name == $flatpak)' >/dev/null
    if [ "$(printf '%s\n' "$existing" | jq -r .isDraft)" = false ]; then
        printf '%s\n' "$existing" | jq -e '.assets | length == 4' >/dev/null
        exit 0
    fi
else
    gh release create "$TAG" --repo "$repo" --verify-tag --draft --latest=false \
        --title "yoin ${VER}" --notes-file notes.md
fi
gh release upload "$TAG" "$IMAGE" "$SUM" "$ZSYNC" "$FLATPAK" --repo "$repo" --clobber
gh release edit "$TAG" --repo "$repo" --draft=false --latest
