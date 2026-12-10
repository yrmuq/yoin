#!/bin/sh
set -eu

source="$RUNNER_TEMP/merged"
gh auth setup-git
git clone --branch main "https://github.com/$GITHUB_REPOSITORY.git" "$source"
test "$(git -C "$source" rev-parse HEAD)" = "$CHECKED_BASE"
test "$(gh pr view "$PR_NUMBER" --json baseRefName --jq .baseRefName)" = main
git -C "$source" fetch origin "refs/pull/$PR_NUMBER/head"
test "$(git -C "$source" rev-parse FETCH_HEAD)" = "$PR_HEAD"
git -C "$source" merge --no-ff --no-commit "$PR_HEAD"
test "$(git -C "$source" write-tree)" = "$CHECKED_TREE"

test "$(git -C "$source" ls-remote origin refs/heads/main | cut -f1)" = "$CHECKED_BASE"
branch=$(gh pr view "$PR_NUMBER" --json headRefName --jq .headRefName)
gh pr merge "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --merge --match-head-commit "$PR_HEAD"
git -C "$source" fetch origin refs/heads/main:refs/remotes/origin/main
merge="$(gh pr view "$PR_NUMBER" --repo "$GITHUB_REPOSITORY" --json mergeCommit --jq .mergeCommit.oid)"
test "$(git -C "$source" rev-parse "$merge^1")" = "$CHECKED_BASE"
test "$(git -C "$source" rev-parse "$merge^{tree}")" = "$CHECKED_TREE"
case "$branch" in
    dependabot/*|automation/*)
        test "$(git -C "$source" ls-remote origin "refs/heads/$branch" | cut -f1)" != "$PR_HEAD" ||
            git -C "$source" push --force-with-lease="refs/heads/$branch:$PR_HEAD" origin ":refs/heads/$branch"
        ;;
esac
