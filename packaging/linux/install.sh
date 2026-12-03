#!/bin/sh
# Installs Holtty for the current user: the app and the `holtty` command in ~/.local/bin, the menu entry and
# the icons. Run it from an unpacked release, or from a checkout after
# `cargo build --release -p holtty-app -p holtty-cli`. Set PREFIX to install somewhere other than ~/.local.
# Installed this way, Holtty can update itself.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
if [ -x "$here/holtty-app" ]; then
    # An unpacked release: everything sits next to this script.
    bin=$here
    desktop=$here/holtty.desktop
    icons=$here/icons
    svg=$here/icons/holtty.svg
else
    root=$(cd "$here/../.." && pwd)
    bin=$root/target/release
    desktop=$here/holtty.desktop
    icons=$root/assets/icon/png
    svg=$root/assets/icon.svg
fi
[ -x "$bin/holtty-app" ] || { echo "No holtty-app in $bin: build it first." >&2; exit 1; }

prefix=${PREFIX:-$HOME/.local}
install -Dm755 "$bin/holtty-app" "$prefix/bin/holtty-app"
if [ -x "$bin/holtty" ]; then
    install -Dm755 "$bin/holtty" "$prefix/bin/holtty"
fi
install -Dm644 "$desktop" "$prefix/share/applications/holtty.desktop"
install -Dm644 "$svg" "$prefix/share/icons/hicolor/scalable/apps/holtty.svg"
for png in "$icons"/*.png; do
    size=$(basename "$png" .png)
    install -Dm644 "$png" "$prefix/share/icons/hicolor/${size}x${size}/apps/holtty.png"
done
# Let the menu pick up the new entry and icons now rather than at the next login.
command -v update-desktop-database >/dev/null && update-desktop-database "$prefix/share/applications" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "$prefix/share/icons/hicolor" 2>/dev/null || true

echo "Installed Holtty in $prefix. Open it from the menu, or run holtty-app."
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) echo "Add $prefix/bin to your PATH to run holtty and holtty-app by name." ;;
esac
