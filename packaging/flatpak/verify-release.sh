#!/bin/sh
set -eu
bundle=$(realpath "${1:?Flatpak bundle}")
root=$(pwd)
work=$(mktemp -d)
app=io.github.yrmuq.yoin
ref="app/$app/x86_64/stable"
cleanup() {
    if [ -n "${server:-}" ]; then kill "$server" 2>/dev/null || true; fi
    gpgconf --kill gpg-agent
    find "$work" -depth -delete
}
trap cleanup EXIT
export GNUPGHOME="$work/keys"
export HOME="$work/home"
export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$work/data"
app_config="$HOME/.var/app/$app/config/yoin/config.json"
mkdir -m 700 "$GNUPGHOME"
mkdir "$HOME"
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
    "http://127.0.0.1:8123/Yoin.flatpakref" -o "$work/Yoin.flatpakref"
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user --noninteractive --assumeyes --from "$work/Yoin.flatpakref"
test "$(flatpak info --user --show-commit "$ref")" = "$previous"
remote=$(flatpak info --user --show-origin "$ref")
test "$remote" = yoin

mkdir -p "$(dirname "$app_config")"
printf '%s\n' '{"language":"Russian","theme":"dark"}' > "$app_config"
cp "$app_config" "$work/settings.json"

next="$work/next"
PREVIOUS_REPO="$url" sh "$root/packaging/flatpak/repository.sh" "$bundle" "$next" "$url" "$work/public.asc"
mv "$repo" "$work/previous"
mv "$next/flatpak/repo" "$repo"
current=$(ostree --repo="$repo" rev-parse "$ref")
test "$current" != "$previous"
test "$(ostree --repo="$repo" rev-parse "$ref^")" = "$previous"
flatpak update --user --noninteractive --assumeyes "$ref"
test "$(flatpak info --user --show-commit "$ref")" = "$current"
test "$(flatpak info --user --show-origin "$ref")" = "$remote"
cmp "$work/settings.json" "$app_config"
flatpak run --user --command=sh "$ref" -c 'cat "$XDG_CONFIG_HOME/yoin/config.json"' > "$work/sandbox-settings.json"
cmp "$work/settings.json" "$work/sandbox-settings.json"
printf 'Verified signed installation and in-place update %s -> %s\n' "$previous" "$current"

mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME/icons/YoinSmokeTest"
printf '[Icons]\nTheme=YoinSmokeTest\n' > "$XDG_CONFIG_HOME/kdeglobals"
printf '[Icon Theme]\nName=YoinSmokeTest\n' > "$XDG_DATA_HOME/icons/YoinSmokeTest/index.theme"
flatpak run --user --command=sh "$ref" -ec '
    grep -Fx Theme=YoinSmokeTest "$HOST_XDG_CONFIG_HOME/kdeglobals"
    test -r /run/host/user-share/icons/YoinSmokeTest/index.theme
'

for session in x11 wayland; do
    dbus-run-session -- sh "$root/packaging/flatpak/check-session.sh" "$session" "$ref"
done
