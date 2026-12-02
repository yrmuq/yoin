#!/bin/sh
set -eu

tools=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
source="$RUNNER_TEMP/merged"
gh auth setup-git
git clone --branch deps "https://github.com/$GITHUB_REPOSITORY.git" "$source"
test "$(git -C "$source" rev-parse HEAD)" = "$CHECKED_BASE"
test "$(gh pr view "$PR_NUMBER" --json baseRefName --jq .baseRefName)" = deps
git -C "$source" fetch origin "refs/pull/$PR_NUMBER/head"
test "$(git -C "$source" rev-parse FETCH_HEAD)" = "$PR_HEAD"
git -C "$source" merge --no-ff "$PR_HEAD" -m "Verify dependency PR #$PR_NUMBER"
test "$(git -C "$source" rev-parse 'HEAD^{tree}')" = "$CHECKED_TREE"
git -C "$source" apply --index "$RUNNER_TEMP/plan/version.patch"
test "$(git -C "$source" write-tree)" = "$VERSIONED_TREE"
git -C "$source" commit -m "Version $VERSION."
version_commit=$(git -C "$source" rev-parse HEAD)
git -C "$source" tag -a "v$VERSION" -F "$RUNNER_TEMP/plan/notes.md"

# Check the package pair before changing the branch or closing the pull request.
mv "$RUNNER_TEMP/dist" "$source/dist"
sh "$tools/publish.sh" "v$VERSION" "$source" verify
test "$(git -C "$source" ls-remote origin refs/heads/deps | cut -f1)" = "$CHECKED_BASE"
branch=$(gh pr view "$PR_NUMBER" --json headRefName --jq .headRefName)
gh pr merge "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --merge --match-head-commit "$PR_HEAD"
git -C "$source" fetch origin deps
test "$(git -C "$source" rev-parse 'origin/deps^{tree}')" = "$CHECKED_TREE"
git -C "$source" switch --detach origin/deps
git -C "$source" cherry-pick "$version_commit"
test "$(git -C "$source" rev-parse 'HEAD^{tree}')" = "$VERSIONED_TREE"
git -C "$source" tag -d "v$VERSION"
git -C "$source" tag -a "v$VERSION" -F "$RUNNER_TEMP/plan/notes.md"
git -C "$source" push --atomic origin HEAD:refs/heads/deps "refs/tags/v$VERSION"
sh "$tools/publish.sh" "v$VERSION" "$source"
gh workflow run appimage-updates.yml --repo "$GITHUB_REPOSITORY" --ref main
case "$branch" in
    dependabot/*|automation/*)
        test "$(git -C "$source" ls-remote origin "refs/heads/$branch" | cut -f1)" != "$PR_HEAD" ||
            git -C "$source" push --force-with-lease="refs/heads/$branch:$PR_HEAD" origin ":refs/heads/$branch"
        ;;
esac
