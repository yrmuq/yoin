#!/bin/sh
set -eu

out=${1:?plan directory}
case "$PR_NUMBER" in ''|*[!0-9]*) exit 2 ;; esac
printf '%s\n' "$PR_HEAD" | grep -Eq '^[0-9a-f]{40}$'
gh api "repos/$GITHUB_REPOSITORY/pulls/$PR_NUMBER" |
    jq -e --arg head "$PR_HEAD" --arg repo "$GITHUB_REPOSITORY" '
        .state == "open" and (.draft | not) and .base.ref == "deps" and
        .head.sha == $head and .head.repo.full_name == $repo and
        ((.user.login == "dependabot[bot]" and (.head.ref | startswith("dependabot/"))) or
         (.user.login == "github-actions[bot]" and (.head.ref | startswith("automation/"))))
    ' >/dev/null
mkdir -p "$out"
git clone --branch deps "https://github.com/$GITHUB_REPOSITORY.git" "$RUNNER_TEMP/source"
source="$RUNNER_TEMP/source"
base=$(git -C "$source" rev-parse HEAD)
git -C "$source" fetch origin "refs/pull/$PR_NUMBER/head"
test "$(git -C "$source" rev-parse FETCH_HEAD)" = "$PR_HEAD"
git -C "$source" merge --no-ff "$PR_HEAD" -m "Merge dependency PR #$PR_NUMBER"
tree=$(git -C "$source" rev-parse 'HEAD^{tree}')
version=$(sh packaging/release/prerelease.sh "$source" > "$out/version-log" && tail -n 1 "$out/version-log")
rm "$out/version-log"
git -C "$source" diff HEAD^ HEAD --binary > "$out/version.patch"
cp "$source/notes.md" "$out/notes.md"
git -C "$source" bundle create "$out/candidate.bundle" HEAD
{
    echo "base=$base"
    echo "tree=$tree"
    echo "sha=$(git -C "$source" rev-parse HEAD)"
    echo "version=$version"
    echo "versioned_tree=$(git -C "$source" rev-parse 'HEAD^{tree}')"
} >> "$GITHUB_OUTPUT"
