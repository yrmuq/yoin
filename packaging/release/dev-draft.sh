#!/bin/sh
set -eu
if [ "$(git ls-remote origin refs/heads/dev | cut -f1)" != "$GITHUB_SHA" ]; then
    echo "Skipping draft update for a superseded commit."
    exit 0
fi
image=dist/Yoin-x86_64.AppImage
sum="$image.sha256"
test -s "$image"
(cd dist && sha256sum --check "$(basename "$sum")")
set -- "$image"
flatpak=dist/Yoin-x86_64.flatpak
if [ -f "$flatpak" ]; then
    (cd dist && sha256sum --check "$(basename "$flatpak.sha256")")
    set -- "$@" "$flatpak"
fi
printf 'Development build from dev.\n\nSource: %s\n' "$GITHUB_SHA" > notes.md
if draft=$(gh release view dev --repo "$GITHUB_REPOSITORY" --json isDraft --jq .isDraft 2>/dev/null); then
    [ "$draft" = true ] || { echo 'Refusing to overwrite a published release' >&2; exit 1; }
    assets=$(gh release view dev --repo "$GITHUB_REPOSITORY" --json assets --jq '.assets[].name')
    printf '%s\n' "$assets" | while IFS= read -r name; do
        [ -n "$name" ] || continue
        for artifact do
            [ "$name" != "${artifact##*/}" ] || continue 2
        done
        gh release delete-asset dev "$name" --repo "$GITHUB_REPOSITORY" --yes
    done
    gh release upload dev "$@" --repo "$GITHUB_REPOSITORY" --clobber
    gh release edit dev --repo "$GITHUB_REPOSITORY" --draft --target "$GITHUB_SHA" --notes-file notes.md
else
    gh release create dev "$@" --repo "$GITHUB_REPOSITORY" --draft --latest=false \
        --target "$GITHUB_SHA" --title 'yoin dev' --notes-file notes.md
fi

sh packaging/release/verify-assets.sh dev "$@"
test "$(gh release view dev --repo "$GITHUB_REPOSITORY" --json isDraft,targetCommitish \
    --jq 'select(.isDraft) | .targetCommitish')" = "$GITHUB_SHA"
test -z "$(git ls-remote origin refs/tags/dev)"
