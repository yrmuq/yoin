#!/bin/sh
set -eu

tools=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
source="$RUNNER_TEMP/release-source"
reservation="refs/tags/weekly-prerelease/${CUTOFF%%T*}"
receipt="weekly-prerelease-published/${CUTOFF%%T*}"
tag="v$VERSION"
gh auth setup-git
git fetch --tags origin
test "$(git rev-parse "$reservation^{commit}")" = "$SOURCE"
test "$(git for-each-ref --format='%(contents)' "$reservation" | jq -r .version)" = "$VERSION"
git worktree add --detach "$source" "$SOURCE"
git -C "$source" apply --index "$RUNNER_TEMP/plan/version.patch"
test "$(git -C "$source" write-tree)" = "$VERSIONED_TREE"
# The same reservation and tested tree must yield the same version commit on retry.
export GIT_AUTHOR_DATE="$CUTOFF" GIT_COMMITTER_DATE="$CUTOFF"
git -C "$source" commit -m "Version $VERSION."
if git rev-parse --verify "refs/tags/$tag^{commit}" >/dev/null 2>&1; then
    test "$(git rev-parse "refs/tags/$tag^{commit}")" = "$(git -C "$source" rev-parse HEAD)"
else
    git -C "$source" -c core.commentChar=% tag -a "$tag" -F "$RUNNER_TEMP/plan/notes.md"
fi
mv "$RUNNER_TEMP/dist" "$source/dist"
sh "$tools/publish.sh" "$tag" "$source" verify
git push origin "refs/tags/$tag:refs/tags/$tag"
sh "$tools/publish.sh" "$tag" "$source" resume
git tag "$receipt" "refs/tags/$tag^{commit}"
git push origin "refs/tags/$receipt:refs/tags/$receipt"
