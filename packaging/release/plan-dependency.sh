#!/bin/sh
set -eu

out=${1:?plan directory}
case "$PR_NUMBER" in ''|*[!0-9]*) exit 2 ;; esac
printf '%s\n' "$PR_HEAD" | grep -Eq '^[0-9a-f]{40}$'
gh api "repos/$GITHUB_REPOSITORY/pulls/$PR_NUMBER" |
    jq -e --arg head "$PR_HEAD" --arg repo "$GITHUB_REPOSITORY" --arg update "$UPDATE_TYPE" '
        .state == "open" and (.draft | not) and .base.ref == "main" and
        .head.sha == $head and .head.repo.full_name == $repo and
        ((.user.login == "dependabot[bot]" and (.head.ref | startswith("dependabot/")) and
          (.title | test(" in the [a-z0-9-]+-major group$") | not) and
          (.head.ref | test("/[^/]+-major-[0-9a-f]+$") | not) and
          ($update == "version-update:semver-patch" or $update == "version-update:semver-minor")) or
         (.user.login == "github-actions[bot]" and
          (.head.ref | test("^automation/(platform-|trivy-minor-|trivy-waivers-)"))))
    ' >/dev/null
mkdir -p "$out"
git clone --branch main "https://github.com/$GITHUB_REPOSITORY.git" "$RUNNER_TEMP/source"
source="$RUNNER_TEMP/source"
base=$(git -C "$source" rev-parse HEAD)
git -C "$source" fetch origin "refs/pull/$PR_NUMBER/head"
test "$(git -C "$source" rev-parse FETCH_HEAD)" = "$PR_HEAD"
git -C "$source" merge --no-ff "$PR_HEAD" -m "Merge dependency PR #$PR_NUMBER"
git -C "$source" bundle create "$out/candidate.bundle" HEAD
{
    echo "base=$base"
    echo "tree=$(git -C "$source" rev-parse 'HEAD^{tree}')"
    echo "sha=$(git -C "$source" rev-parse HEAD)"
} >> "$GITHUB_OUTPUT"
