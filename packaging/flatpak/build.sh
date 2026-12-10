#!/bin/sh
set -eu
branch="${1:?pass test or stable}"
case "$branch" in
    test) snapshot=HEAD ;;
    stable)
        snapshot="${2:?stable builds require the prepared Git tree}"
        if [ "$(git cat-file -t "$snapshot")" != tree ]; then
            echo "Stable Flatpak requires a Git tree containing the prepared release version." >&2
            exit 2
        fi
        ;;
    *) echo "Unknown Flatpak branch: $branch" >&2; exit 2 ;;
esac
root=$(pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Keep host build outputs and the checkout history out of the Flatpak source.
mkdir -p "$work/src" dist
git archive --format=tar --output="$work/source.tar" "$snapshot"
tar -xf "$work/source.tar" -C "$work/src"
cd "$work/src"
flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse --arch=x86_64 \
    --default-branch="$branch" --repo="$work/repo" "$work/build" packaging/flatpak/io.github.yrmuq.yoin.yml
flatpak build-bundle --arch=x86_64 "$work/repo" "$root/dist/yoin-x86_64.flatpak" io.github.yrmuq.yoin "$branch"
cd "$root/dist"
sha256sum yoin-x86_64.flatpak > yoin-x86_64.flatpak.sha256
