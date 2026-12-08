#!/usr/bin/env bash
# Build a Linux AppImage for DeviceLab.
#
#   scripts/package/build-appimage.sh --version V [--out DIR]
#
# Requires appimagetool (and its runtime) on PATH. The AppDir uses the same
# binary, desktop entry and icon as the deb and rpm packages.
set -euo pipefail

repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
version=""
out="$repo_root/dist"

while (($#)); do
    case "$1" in
        --version) version=${2:?--version needs a value}; shift 2 ;;
        --out) out=${2:?--out needs a value}; shift 2 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done
[[ -n $version ]] || { echo "--version is required" >&2; exit 2; }
command -v appimagetool >/dev/null || { echo "appimagetool not found on PATH" >&2; exit 3; }

binary="$repo_root/target/release/devicelab"
[[ -x $binary ]] || { echo "missing $binary; build the release binary first" >&2; exit 2; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
appdir="$work/DeviceLab.AppDir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" \
    "$appdir/usr/share/icons/hicolor/256x256/apps"

install -m 755 "$binary" "$appdir/usr/bin/devicelab"
install -m 644 "$repo_root/packaging/linux/devicelab.desktop" \
    "$appdir/usr/share/applications/devicelab.desktop"
install -m 644 "$repo_root/assets/branding/icon-256.png" \
    "$appdir/usr/share/icons/hicolor/256x256/apps/devicelab.png"
cp "$appdir/usr/share/icons/hicolor/256x256/apps/devicelab.png" "$appdir/devicelab.png"
cp "$appdir/usr/share/applications/devicelab.desktop" "$appdir/devicelab.desktop"
ln -s usr/bin/devicelab "$appdir/AppRun"

mkdir -p "$out"
ARCH=$(uname -m) appimagetool --no-appstream "$appdir" \
    "$out/devicelab-$version-linux-$(uname -m).AppImage"
