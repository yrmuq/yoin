#!/bin/sh
set -eu
root=$(pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Keep host build outputs and the checkout history out of the Flatpak source.
mkdir -p "$work/src" dist
git archive HEAD | tar -xf - -C "$work/src"
cd "$work/src"
flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse --arch=x86_64 \
    --default-branch=test --repo="$work/repo" "$work/build" packaging/flatpak/io.github.yrmuq.yoin.yml
flatpak build-bundle --arch=x86_64 "$work/repo" "$root/dist/yoin-x86_64.flatpak" io.github.yrmuq.yoin test
cd "$root/dist"
sha256sum yoin-x86_64.flatpak > yoin-x86_64.flatpak.sha256
