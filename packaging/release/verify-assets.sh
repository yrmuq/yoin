#!/bin/sh
set -eu

tag="${1:?release tag}"
shift
remote=$(gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json assets --jq '.assets | map({name, digest}) | sort_by(.name)' | jq -c .)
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
