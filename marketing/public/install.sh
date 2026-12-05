#!/bin/sh
# Install Holtty on Linux, for you alone, with nothing to compile and no sudo:
#
#   curl -fsSL https://holtty.davydautech.org/install.sh | sh
#
# It downloads the latest release from GitHub, checks it against the release's SHA256SUMS, and unpacks it
# into ~/.local (HOLTTY_PREFIX=… for elsewhere): the app and the `holtty` command in ~/.local/bin, and the
# menu entry and icons. Holtty then updates itself from there. Run it again to reinstall; to remove it:
#
#   curl -fsSL https://holtty.davydautech.org/install.sh | sh -s -- --uninstall
#
# The source is marketing/public/install.sh in https://github.com/TechOctopus/holtty.

set -eu

REPO="TechOctopus/holtty"
PREFIX="${HOLTTY_PREFIX:-$HOME/.local}"

say() { printf '%s\n' "$*"; }
fail() {
  printf 'holtty: %s\n' "$*" >&2
  exit 1
}

# Everything happens in a function, so a download cut short cannot run half a script.
main() {
  if [ "${1:-}" = "--uninstall" ]; then
    uninstall
    return
  fi

  [ "$(uname -s)" = "Linux" ] || fail "this script installs the Linux build. For macOS and Windows, see https://holtty.davydautech.org/#download"
  if command -v ldd > /dev/null 2>&1 && ldd --version 2>&1 | grep -qi musl; then
    fail "prebuilt Linux releases require glibc 2.34+ (musl/Alpine is not supported by prebuilt binaries). You can build the CLI from source: cargo install --git https://github.com/$REPO holtty-cli"
  fi
  case "$(uname -m)" in
    x86_64 | amd64) platform="linux-x86_64" ;;
    *) fail "there is no build for $(uname -m) yet. You can build it from source: https://github.com/$REPO#install-a-build-from-source" ;;
  esac

  if command -v curl > /dev/null 2>&1; then
    get() { curl -fsSL --retry 3 -o "$2" "$1"; }
  elif command -v wget > /dev/null 2>&1; then
    get() { wget -q -O "$2" "$1"; }
  else
    fail "this needs curl or wget to download Holtty."
  fi
  for tool in tar sha256sum; do
    command -v "$tool" > /dev/null 2>&1 || fail "this needs $tool."
  done

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT INT TERM
  archive="holtty-$platform.tar.gz"
  base="https://github.com/$REPO/releases/latest/download"

  say "Downloading Holtty…"
  get "$base/$archive" "$tmp/$archive" || fail "could not download $base/$archive"
  get "$base/SHA256SUMS" "$tmp/SHA256SUMS" || fail "could not download the release's SHA256SUMS"
  (cd "$tmp" && grep " \*\{0,1\}$archive\$" SHA256SUMS | sha256sum -c --status -) ||
    fail "the download does not match the release's SHA256SUMS. Nothing was installed."

  # The archive is laid out like ~/.local under one folder named after the version.
  top="$(tar -tzf "$tmp/$archive" | head -n 1)"
  top="${top%%/*}"
  version="$(printf '%s' "$top" | sed -n 's/^holtty-\(.*\)-linux-.*$/\1/p')"

  mkdir -p "$PREFIX"
  tar -xzf "$tmp/$archive" -C "$PREFIX" --strip-components=1

  # Let the menu show the entry and icon now rather than at the next login.
  command -v update-desktop-database > /dev/null 2>&1 && update-desktop-database -q "$PREFIX/share/applications" 2> /dev/null || true
  command -v gtk-update-icon-cache > /dev/null 2>&1 && gtk-update-icon-cache -q "$PREFIX/share/icons/hicolor" 2> /dev/null || true

  say "Installed Holtty${version:+ $version} in $PREFIX."
  say "Open it from your app menu, or run holtty-app. The holtty command prints every reading in the terminal."
  case ":$PATH:" in
    *":$PREFIX/bin:"*) ;;
    *) say "Note: $PREFIX/bin is not on your PATH, so add it to run holtty-app and holtty by name." ;;
  esac

  if command -v ldd > /dev/null 2>&1; then
    missing="$(ldd "$PREFIX/bin/holtty-app" 2>&1 | awk '/not found/ { printf "%s ", $1 }')"
    if [ -n "$missing" ]; then
      say "Note: holtty-app needs missing shared libraries: $missing"
      if command -v apt-get > /dev/null 2>&1; then
        say "  Install with: sudo apt install libxkbcommon-x11-0 libxcb1 libvulkan1"
      elif command -v dnf > /dev/null 2>&1; then
        say "  Install with: sudo dnf install libxkbcommon-x11 libxcb vulkan-loader"
      elif command -v pacman > /dev/null 2>&1; then
        say "  Install with: sudo pacman -S libxkbcommon-x11 libxcb vulkan-icd-loader"
      elif command -v zypper > /dev/null 2>&1; then
        say "  Install with: sudo zypper install libxkbcommon-x11-0 libxcb1 libvulkan1"
      fi
    fi
  fi
}

uninstall() {
  rm -f "$PREFIX/bin/holtty-app" "$PREFIX/bin/holtty" "$PREFIX/share/applications/holtty.desktop"
  rm -f "$PREFIX"/share/icons/hicolor/*/apps/holtty.png "$PREFIX/share/icons/hicolor/scalable/apps/holtty.svg"
  rm -rf "$PREFIX/share/doc/holtty"
  command -v update-desktop-database > /dev/null 2>&1 && update-desktop-database -q "$PREFIX/share/applications" 2> /dev/null || true
  say "Removed Holtty from $PREFIX."
}

main "$@"
