#!/bin/sh
# Copyright (C) 2026 yrmuq
# SPDX-License-Identifier: GPL-3.0-or-later
# Publish dist/yoin-x86_64.AppImage for one annotated tag.
# X.Y.0 is a normal release. Any other X.Y.Z is a prerelease.
set -eu

TAG="${1:?tag}"
ROOT="$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)"
cd "${2:-$ROOT}"
mode=${3:-publish}

case "$TAG" in
    *-test)
        echo "leaving the old test tag alone"
        exit 0
        ;;
esac
VER="${TAG#v}"
VER="${VER%-alpha}"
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
test -s "$IMAGE"
test -s "$SUM"
test -s "$ZSYNC"
set -- "$IMAGE" "$SUM" "$ZSYNC"
case "$VER" in
    *.*.0)
        update="gh-releases-zsync|yrmuq|yoin|latest|yoin-x86_64.AppImage.zsync"
        set -- "$@" --latest
        ;;
    *)
        update="zsync|https://yrmuq.github.io/yoin/appimage/prerelease/yoin-x86_64.AppImage.zsync"
        set -- "$@" --prerelease --latest=false
        ;;
esac
test "$(sha256sum "$IMAGE" "$ZSYNC" | sed 's@  dist/@  @')" = "$(cat "$SUM")"
test "$(readelf --string-dump=.upd_info "$IMAGE" | sed -n 's/^ *\[ *0\]  //p')" = "$update"
header="$(LC_ALL=C sed '/^$/q' "$ZSYNC")"
printf '%s\n' "$header" | grep -Fx "Filename: $(basename "$IMAGE")"
printf '%s\n' "$header" | grep -Fx "Length: $(wc -c < "$IMAGE" | tr -d ' ')"
printf '%s\n' "$header" | grep -Fx "SHA-1: $(sha1sum "$IMAGE" | cut -d ' ' -f 1)"
[ "$mode" != verify ] || exit 0
if [ "$mode" = resume ]; then
    test "$update" = "zsync|https://yrmuq.github.io/yoin/appimage/prerelease/yoin-x86_64.AppImage.zsync"
    existing=$(gh release view "$TAG" --repo "$GITHUB_REPOSITORY" --json isDraft,isPrerelease,assets 2>/dev/null || true)
    if [ -n "$existing" ]; then
        printf '%s\n' "$existing" | jq -e --arg image "$(basename "$IMAGE")" \
            '.isDraft and .isPrerelease and all(.assets[]; .name == $image or .name == ($image + ".sha256") or .name == ($image + ".zsync"))' >/dev/null
        gh release upload "$TAG" "$IMAGE" "$SUM" "$ZSYNC" --repo "$GITHUB_REPOSITORY" --clobber
        gh release edit "$TAG" --repo "$GITHUB_REPOSITORY" --draft=false --prerelease --latest=false
        exit 0
    fi
fi
# Create the release only after the workflow has validated all its assets.
gh release create "$TAG" "$@" --repo "$GITHUB_REPOSITORY" --verify-tag \
    --title "yoin ${VER}" --notes-file notes.md
