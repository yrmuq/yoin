#!/bin/sh
set -eu
releases=$(gh api --paginate --slurp "repos/$GITHUB_REPOSITORY/releases?per_page=100")
latest=$(printf '%s\n' "$releases" |
    jq -r '[.[][] | select((.draft or .prerelease) | not) | .tag_name |
        select(test("^v[0-9]+\\.[0-9]+\\.[0-9]+$"))] |
        sort_by(ltrimstr("v") | split(".") | map(tonumber)) | last // "none"')
printf '%s\n' "$latest"
