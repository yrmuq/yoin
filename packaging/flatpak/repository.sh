#!/bin/sh
set -eu
bundle="$(realpath "${1:?Flatpak bundle}")"
site="${2:?Pages output}"
url="${3:?repository URL}"
public="${4:?public signing key}"
ref="app/io.github.yrmuq.yoin/x86_64/stable"
repo="$site/flatpak/repo"
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT

test -s "$public"
fpr=$(gpg --batch --with-colons --show-keys "$public" | awk -F: '$1 == "fpr" { print $10; exit }')
test -n "$fpr"
gpg --batch --list-secret-keys "$fpr" >/dev/null
if [ ! -f "$repo/config" ]; then
    mkdir -p "$repo"
    ostree --repo="$repo" init --mode=archive
    if [ -n "${PREVIOUS_REPO:-}" ]; then
        ostree --repo="$repo" remote add --gpg-import="$public" --set=gpg-verify-summary=true previous "$PREVIOUS_REPO"
        ostree --repo="$repo" pull --mirror --depth=-1 previous "$ref"
        ostree --repo="$repo" remote delete previous
    fi
fi

mkdir "$work/bundle"
ostree --repo="$work/bundle" init --mode=archive
flatpak build-import-bundle "$work/bundle" "$bundle"
ostree --repo="$work/bundle" checkout "$ref" "$work/app"
if [ "${FLATPAK_UPDATE_FIXTURE:-false}" = true ]; then
    touch "$work/app/files/share/yoin/update-fixture"
fi
flatpak build-export --arch=x86_64 --no-update-summary --gpg-sign="$fpr" --gpg-homedir="$GNUPGHOME" \
    "$repo" "$work/app" stable
flatpak build-update-repo --gpg-sign="$fpr" --gpg-homedir="$GNUPGHOME" --title='yoin' "$repo"
test -s "$repo/summary.sig"

key=$(gpg --batch --export "$fpr" | base64 -w0)
test -n "$key"
cat > "$site/io.github.yrmuq.yoin.flatpakref" <<REF
[Flatpak Ref]
Name=io.github.yrmuq.yoin
Title=yoin
Branch=stable
Url=$url
IsRuntime=false
SuggestRemoteName=yoin
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
GPGKey=$key
REF
: > "$site/.nojekyll"
ostree --repo="$repo" rev-parse "$ref"
