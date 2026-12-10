#!/bin/sh
set -eu
bundle=$(realpath "${1:?Flatpak bundle}")
root=$(pwd)
work=$(mktemp -d)
app=io.github.yrmuq.yoin
ref="app/$app/x86_64/stable"
app_config="$HOME/.var/app/$app/config/yoin/config.json"
cleanup() {
    if [ -n "${server:-}" ]; then kill "$server" 2>/dev/null || true; fi
    gpgconf --kill gpg-agent
    find "$work" -depth -delete
}
trap cleanup EXIT
export GNUPGHOME="$work/keys"
export XDG_DATA_HOME="$work/data"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key flatpak-verification ed25519 sign 0
gpg --batch --armor --export flatpak-verification > "$work/public.asc"

site="$work/site"
url=http://127.0.0.1:8123/flatpak/repo/
repo="$site/flatpak/repo"
FLATPAK_UPDATE_FIXTURE=true sh "$root/packaging/flatpak/repository.sh" "$bundle" "$site" "$url" "$work/public.asc"
previous=$(ostree --repo="$repo" rev-parse "$ref")
python3 -m http.server 8123 --bind 127.0.0.1 --directory "$site" > "$work/http.log" 2>&1 &
server=$!
curl --silent --show-error --retry 5 --retry-connrefused --fail \
    "http://127.0.0.1:8123/$app.flatpakref" -o "$work/$app.flatpakref"
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user --noninteractive --assumeyes --from "$work/$app.flatpakref"
test "$(flatpak info --user --show-commit "$ref")" = "$previous"
remote=$(flatpak info --user --show-origin "$ref")
test "$remote" = yoin

mkdir -p "$(dirname "$app_config")"
printf '%s\n' '{"language":"Russian","theme":"dark"}' > "$app_config"
cp "$app_config" "$work/settings.json"

sh "$root/packaging/flatpak/repository.sh" "$bundle" "$site" "$url" "$work/public.asc"
current=$(ostree --repo="$repo" rev-parse "$ref")
test "$current" != "$previous"
flatpak update --user --noninteractive --assumeyes "$ref"
test "$(flatpak info --user --show-commit "$ref")" = "$current"
test "$(flatpak info --user --show-origin "$ref")" = "$remote"
cmp "$work/settings.json" "$app_config"
printf 'Verified signed installation and in-place update %s -> %s\n' "$previous" "$current"

for session in x11 wayland; do
    dbus-run-session -- sh "$root/packaging/flatpak/check-session.sh" "$session" "$ref"
done
