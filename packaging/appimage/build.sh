#!/bin/sh
# Copyright (C) 2026 yrmuq
# SPDX-License-Identifier: GPL-3.0-or-later
# Build the Rust AppImage. Not a 1.0 release. x86_64 only.
set -eu

channel="${1:-test}"
case "$channel" in stable|prerelease|test) ;; *) echo "Unknown AppImage channel: $channel" >&2; exit 2 ;; esac

ROOT="$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)"
PACK="$(CDPATH= cd -- "$(dirname "$0")" && pwd)"
WORK="$PACK/build"
CACHE="$WORK/cache"
APPDIR="$WORK/AppDir"
DIST="$ROOT/dist"
mkdir -p "$CACHE" "$DIST"

TOOL="$CACHE/appimagetool-x86_64.AppImage"
TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
TOOL_SHA="e8c1169c4af66c3184d7ee110713d4be04befe671fa358e2c1591ee840553b03"

if [ ! -s "$TOOL" ] || ! echo "$TOOL_SHA  $TOOL" | sha256sum -c - >/dev/null 2>&1; then
    echo "fetch $TOOL_URL"
    curl -fL --retry 3 -o "$TOOL.part" "$TOOL_URL"
    mv "$TOOL.part" "$TOOL"
    echo "$TOOL_SHA  $TOOL" | sha256sum -c -
fi
chmod +x "$TOOL"

if ! command -v file >/dev/null 2>&1; then
    echo "appimagetool needs the file(1) command. Install the file package and rerun." >&2
    exit 1
fi

# The workflow installs fontconfig, xkbcommon, and wayland. FemtoVG also
# needs the OpenGL and EGL headers. The driver itself stays on the host.
if ! pkg-config --exists gl || ! pkg-config --exists egl; then
    echo "installing OpenGL and EGL headers"
    if command -v sudo >/dev/null 2>&1 && sudo -n true 2>/dev/null; then
        SUDO=sudo
    elif [ "$(id -u)" -eq 0 ]; then
        SUDO=
    else
        echo "OpenGL and EGL development files are required (libgl, libegl)." >&2
        exit 1
    fi
    $SUDO apt-get update
    $SUDO apt-get install -y libgl1-mesa-dev libegl1-mesa-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev
fi

cd "$ROOT"
cargo build --locked --release
BIN="$ROOT/target/release/yoin"
test -x "$BIN"

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" \
    "$APPDIR/usr/share/applications" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
    "$APPDIR/usr/share/doc/yoin" \
    "$APPDIR/assets" "$APPDIR/languages"

cp "$BIN" "$APPDIR/usr/bin/yoin"
cp -a "$ROOT/languages/." "$APPDIR/languages/"
cp -a "$ROOT/assets/icon.png" "$ROOT/assets/icon.svg" "$ROOT/assets/tray-dark.png" "$ROOT/assets/tray-light.png" "$APPDIR/assets/"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$ROOT/README.md" "$APPDIR/usr/share/doc/yoin/"
cp "$PACK/BUNDLED.txt" "$APPDIR/usr/share/doc/yoin/BUNDLED.txt"

copy_library() (
    lib="$1"
    [ -f "$lib" ] || exit 1
    base="$(basename "$lib")"
    case "$base" in
        libc.so*|libm.so*|libdl.so*|libpthread.so*|librt.so*|libresolv.so*|libutil.so*|ld-linux*) exit 0 ;;
        libGL.so*|libEGL.so*|libGLdispatch.so*|libGLX.so*|libOpenGL.so*|libGLESv2.so*|libGLX_mesa.so*|libEGL_mesa.so*|libglapi.so*|libdrm.so*|libgbm.so*|libgallium*.so*) exit 0 ;;
        # Keep the host Mesa and font configuration matched to their libraries.
        libwayland-*.so*|libfontconfig.so*) exit 0 ;;
    esac
    cp -L "$lib" "$APPDIR/usr/lib/$base"
)
linked_libraries() {
    LC_ALL=C ldd "$1" | awk '$2 == "=>" { if ($3 == "not") bad=1; else print $3 } END { exit bad }'
}
# winit opens the session libraries dynamically, so ldd on yoin alone misses them.
linked_libraries "$BIN" > "$WORK/libraries"
for name in libxkbcommon.so.0 libxkbcommon-x11.so.0 libX11.so.6 libX11-xcb.so.1 libXcursor.so.1 libXi.so.6 libXrandr.so.2; do
    library="$(ldconfig -p | awk -v name="$name" '$1 == name && /x86-64/ {print $NF; exit}')"
    if [ -z "$library" ]; then
        echo "Missing required session library $name" >&2
        exit 1
    fi
    printf '%s\n' "$library" >> "$WORK/libraries"
    linked_libraries "$library" >> "$WORK/libraries"
done
while IFS= read -r lib; do
    copy_library "$lib"
done < "$WORK/libraries"
ls -1 "$APPDIR/usr/lib" > "$APPDIR/usr/share/doc/yoin/LIBS.txt"

cp "$PACK/AppRun" "$APPDIR/AppRun"
chmod +x "$APPDIR/AppRun" "$APPDIR/usr/bin/yoin"
cp "$PACK/yoin.desktop" "$APPDIR/yoin.desktop"
cp "$PACK/yoin.desktop" "$APPDIR/usr/share/applications/yoin.desktop"
cp "$ROOT/assets/icon.png" "$APPDIR/yoin.png"
cp "$ROOT/assets/icon.png" "$APPDIR/.DirIcon"
cp "$ROOT/assets/icon.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/yoin.png"

OUT="$DIST/yoin-x86_64.AppImage"
SUM="$OUT.sha256"
rm -f "$OUT" "$OUT.zsync" "$SUM"
cd "$DIST"
case "$channel" in
    stable) UPDATE="gh-releases-zsync|yrmuq|yoin|latest|yoin-x86_64.AppImage.zsync" ;;
    prerelease)
        version=$(sed -n 's/^version = "\([0-9][0-9]*\.[0-9][0-9]*\.[1-9][0-9]*\)"$/\1/p' "$ROOT/Cargo.toml")
        test -n "$version"
        UPDATE="zsync|https://yrmuq.github.io/yoin/appimage/prerelease/yoin-x86_64.AppImage.zsync"
        ;;
    test) UPDATE= ;;
esac
if [ -n "$UPDATE" ]; then
    ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" -u "$UPDATE" "$APPDIR" "$OUT"
    sh "$ROOT/packaging/release/tool.sh" embedded "$OUT" "$UPDATE"
    test -s "$OUT.zsync"
    size="$(wc -c < "$OUT" | tr -d ' ')"
    digest="$(sha1sum "$OUT" | cut -d ' ' -f 1)"
    header="$(LC_ALL=C sed '/^$/q' "$OUT.zsync")"
    printf '%s\n' "$header" | grep -Fx "Filename: $(basename "$OUT")"
    printf '%s\n' "$header" | grep -Fx "Length: $size"
    printf '%s\n' "$header" | grep -Fx "SHA-1: $digest"
    sha256sum "$(basename "$OUT")" "$(basename "$OUT.zsync")" > "$SUM"
else
    ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" "$APPDIR" "$OUT"
    test ! -e "$OUT.zsync"
    if LC_ALL=C grep -aFq 'zsync|' "$OUT"; then
        echo "Test AppImage contains an update target" >&2
        exit 1
    fi
    sha256sum "$(basename "$OUT")" > "$SUM"
fi
chmod +x "$OUT"
sha256sum --check "$(basename "$SUM")"
