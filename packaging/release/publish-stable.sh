#!/bin/sh
set -eu
tag="v${VERSION:?version}"
source="${SOURCE:?source}"
test -n "${VERSIONED_TREE:?tested tree}"
gh auth setup-git
git fetch --tags origin refs/heads/main:refs/remotes/origin/main
live=$(git rev-parse origin/main)
git merge-base --is-ancestor "$source" "$live"
current=$(sh packaging/release/latest-stable.sh)
if [ "$current" != "$PREVIOUS" ] && [ "$current" != "$tag" ]; then
    echo "The latest stable release changed while building $tag." >&2
    exit 1
fi

workspace="$RUNNER_TEMP/release-source"
git worktree add --detach "$workspace" "$source"
git -C "$workspace" apply --index "$RUNNER_TEMP/plan/version.patch"
test "$(git -C "$workspace" write-tree)" = "$VERSIONED_TREE"
if git rev-parse --verify "refs/tags/$tag^{commit}" >/dev/null 2>&1; then
    versioned=$(git rev-parse "refs/tags/$tag^{commit}")
    test "$(git rev-parse "$versioned^")" = "$source"
    test "$(git rev-parse "$versioned^{tree}")" = "$VERSIONED_TREE"
else
    git -C "$workspace" commit -m "Version $VERSION."
    versioned=$(git -C "$workspace" rev-parse HEAD)
    git -C "$workspace" -c core.commentChar=% tag -a "$tag" -F "$RUNNER_TEMP/plan/notes.md"
fi

mv "$RUNNER_TEMP/dist" "$workspace/dist"
sh packaging/release/publish.sh "$tag" "$workspace" verify
if [ "$live" = "$source" ]; then
    main="$versioned"
elif [ "$(git show "$live:VERSION")" = "$VERSION" ]; then
    main="$live"
else
    test "$(git show "$live:VERSION")" = "$(git show "$source:VERSION")"
    git switch --detach "$live"
    sh packaging/release/version-files.sh "$VERSION"
    git add VERSION Cargo.toml Cargo.lock packaging/flatpak/io.github.yrmuq.yoin.metainfo.xml
    git commit -m "Version $VERSION."
    main=$(git rev-parse HEAD)
fi
git push --atomic origin "$main:refs/heads/main" "refs/tags/$tag:refs/tags/$tag"
sh packaging/release/publish.sh "$tag" "$workspace"
gh workflow run sync-dev.yml --repo "$GITHUB_REPOSITORY" --ref main
