#!/bin/sh
set -eu
session="${1:?session}"
ref="${2:?installed Flatpak ref}"
permissions=$(flatpak info --user --show-permissions "$ref")
printf '%s\n' "$permissions" | grep -Fx 'org.kde.KWin=talk'
printf '%s\n' "$permissions" | grep -Fx 'org.kde.kglobalaccel=talk'
work=$(mktemp -d)
cleanup() {
    for pid in "${app:-}" "${server:-}"; do
        if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi
    done
    find "$work" -depth -delete
}
trap cleanup EXIT
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XAUTHORITY
export XDG_SESSION_TYPE="$session"
export XDG_RUNTIME_DIR="$work/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR"

case "$session" in
    x11)
        Xvfb -displayfd 3 -screen 0 1280x800x24 -nolisten tcp 3>"$work/display" > "$work/server.log" 2>&1 &
        server=$!
        for i in $(seq 1 50); do
            test ! -s "$work/display" || break
            sleep 0.2
        done
        test -s "$work/display"
        export DISPLAY=":$(cat "$work/display")"
        ;;
    wayland)
        export WAYLAND_DISPLAY=yoin-test
        weston --backend=headless-backend.so --use-gl --socket="$WAYLAND_DISPLAY" --idle-time=0 > "$work/server.log" 2>&1 &
        server=$!
        for i in $(seq 1 50); do
            test ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" || break
            sleep 0.2
        done
        test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
        ;;
    *) exit 2 ;;
esac
flatpak run --user --env=LIBGL_ALWAYS_SOFTWARE=1 --env=MESA_SHADER_CACHE_DISABLE=true \
    --env=WAYLAND_DEBUG=client "$ref" > "$work/app.log" 2>&1 &
app=$!
for i in $(seq 1 75); do
    kill -0 "$app" 2>/dev/null || break
    case "$session" in
        x11) xwininfo -root -tree 2>/dev/null | grep -q '"yoin"' && exit 0 ;;
        wayland) grep -q 'wl_surface.*attach(wl_buffer' "$work/app.log" && exit 0 ;;
    esac
    sleep 0.2
done
cat "$work/server.log" "$work/app.log" >&2
exit 1
