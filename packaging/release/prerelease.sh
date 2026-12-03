#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Apply only the reserved version to the exact weekly source checkout.
set -eu

tools=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
cd "${1:?source checkout}"
version=${2:?reserved version}
previous=${3:?previous cutoff commit}
git diff "$previous" HEAD -- Cargo.lock packaging/tools/Cargo.lock .github packaging/appimage/build.sh packaging/security/scan.sh \
    | sh "$tools/tool.sh" notes deps > notes.md
sh "$tools/tool.sh" bump "$version" "$(pwd)"
