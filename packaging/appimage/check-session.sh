#!/bin/sh
# Test first launch with a private bus and empty settings in each native session.
set -eu
if [ "${1:-}" != in-session ]; then
    image="$(realpath "${1:-dist/yoin-x86_64.AppImage}")"
    for backend in x11 wayland; do
        dbus-run-session -- sh "$0" in-session "$backend" "$image"
    done
    exit
fi
backend="$2"
image="$3"
root="$(mktemp -d)"
cleanup() {
    test -z "${app:-}" || kill "$app" 2>/dev/null || true
    test -z "${display_server:-}" || kill "$display_server" 2>/dev/null || true
    test -z "${app:-}" || wait "$app" 2>/dev/null || true
    test -z "${display_server:-}" || wait "$display_server" 2>/dev/null || true
    rm -rf "$root"
}
trap cleanup EXIT
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XAUTHORITY
export XDG_RUNTIME_DIR="$root/runtime" XDG_CONFIG_HOME="$root/config" XDG_STATE_HOME="$root/state" XDG_CACHE_HOME="$root/cache"
export XDG_SESSION_TYPE="$backend" LIBGL_ALWAYS_SOFTWARE=1 APPIMAGE_EXTRACT_AND_RUN=1
mkdir -m 700 "$XDG_RUNTIME_DIR"
case "$backend" in
    x11)
        Xvfb -displayfd 3 -screen 0 1280x800x24 -nolisten tcp 3>"$root/display" >"$root/display.log" 2>&1 &
        display_server=$!
        for i in $(seq 1 60); do test ! -s "$root/display" || break; sleep 0.2; done
        DISPLAY=":$(cat "$root/display")"
        export DISPLAY
        xdpyinfo >/dev/null
        ;;
    wayland)
        export WAYLAND_DISPLAY=yoin-test WAYLAND_DEBUG=client
        weston --backend=headless-backend.so --use-gl --socket="$WAYLAND_DISPLAY" --idle-time=0 >"$root/display.log" 2>&1 &
        display_server=$!
        for i in $(seq 1 60); do test ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" || break; sleep 0.2; done
        test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" || { cat "$root/display.log"; exit 1; }
        ;;
esac
"$image" >"$root/app.log" 2>&1 &
app=$!
for i in $(seq 1 75); do
    kill -0 "$app" 2>/dev/null || break
    if [ "$backend" = x11 ]; then
        ready=$(xwininfo -root -tree 2>/dev/null | grep -c '".*yoin.*"' || true)
    else
        ready=$(grep -c 'wl_surface.*attach(wl_buffer' "$root/app.log" || true)
    fi
    if [ "$ready" -gt 0 ]; then
        # ksni can export the item on a unique bus name when no watcher is present.
        for peer in $(busctl --user --no-pager --no-legend list | awk '$1 ~ /^:/ && $3 == "yoin" {print $1}'); do
            if busctl --user --no-pager tree "$peer" 2>/dev/null | grep -q /StatusNotifierItem; then
                if [ "$backend" = x11 ] && [ -n "${YOIN_SCREENSHOT:-}" ]; then
                    window=$(xwininfo -root -tree | awk '/".*yoin.*"/ {print $1; exit}')
                    sleep 0.5
                    geometry=$(xwininfo -id "$window" | awk '
                        /Absolute upper-left X:/ {x=$NF}
                        /Absolute upper-left Y:/ {y=$NF}
                        /Width:/ {w=$NF}
                        /Height:/ {h=$NF}
                        END {if (w && h) printf "%dx%d%+d%+d", w, h, x, y; else exit 1}
                    ')
                    import -window root -crop "$geometry" +repage "$YOIN_SCREENSHOT"
                fi
                busctl --user call "$peer" /StatusNotifierItem org.kde.StatusNotifierItem Activate ii 0 0
                for tick in $(seq 1 50); do
                    if [ "$backend" = x11 ]; then
                        xwininfo -root -tree 2>/dev/null | grep -q '"yoin-buttons"' && break
                    else
                        grep -q 'xdg_toplevel.*set_title("yoin-buttons")' "$root/app.log" && break
                    fi
                    if [ "$tick" -eq 50 ]; then
                        cat "$root/app.log" >&2
                        exit 1
                    fi
                    sleep 0.2
                done
                echo "AppImage opened native $backend settings and tray panel"
                exit 0
            fi
        done
    fi
    sleep 0.2
done
cat "$root/display.log" "$root/app.log" >&2
exit 1
