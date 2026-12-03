#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Preserve pending dependency changes and only take the application version from main.
set -eu
ref="${1:?ref}"
name="${ref#origin/}"
if git merge-base --is-ancestor "$ref" HEAD; then exit 0; fi
if git merge-base --is-ancestor HEAD "$ref"; then
    git merge --ff-only "$ref"
    exit
fi
if ! git merge --no-ff --no-commit "$ref"; then
    git rev-parse --verify MERGE_HEAD >/dev/null
fi
python3 "$(dirname "$0")/merge-version.py" "$ref"
git commit -m "Merge branch '${name}'"
