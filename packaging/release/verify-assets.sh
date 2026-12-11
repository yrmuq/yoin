#!/bin/sh
set -eu

tag="${1:?release tag}"
shift
api_url=$(gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json apiUrl --jq .apiUrl)
remote=$(gh api "$api_url/assets" --paginate | jq -cs 'add | map({name, digest}) | sort_by(.name)')
local=$(
    for artifact do
        digest=$(sha256sum "$artifact")
        jq -n --arg name "${artifact##*/}" --arg digest "sha256:${digest%% *}" '{name: $name, digest: $digest}'
    done | jq -cs 'sort_by(.name)'
)
test "$remote" = "$local" || {
    echo "GitHub release assets do not match the verified CI artifacts." >&2
    exit 1
}
