#!/bin/sh
set -eu
flatpak run io.github.yrmuq.yoin --help
ostree --repo=flatpak-repo remote delete --if-exists verify
ostree --repo=flatpak-repo remote add --gpg-import=flatpak-repo/yoin.gpg verify "file://$PWD/flatpak-repo"
for ARCH in x86_64; do
    ostree --repo=flatpak-repo show --gpg-verify-remote=verify "app/io.github.yrmuq.yoin/$ARCH/stable"
done
