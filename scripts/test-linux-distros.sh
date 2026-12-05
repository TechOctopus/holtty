#!/usr/bin/env bash
# Build the Linux release archive on Rocky 9 (glibc 2.34 — oldest glibc image in testbox, matching
# RHEL/Rocky/Alma 9; GitHub Actions release.yml builds on Debian 11 / glibc 2.31) and verify it
# across Linux distributions via testbox.
#
# Usage:
#   scripts/test-linux-distros.sh [DISTRO ...]
# Default distros: rocky-9 alma-9 ubuntu-22.04 debian-12 ubuntu-24.04 debian-13 fedora-44 arch opensuse-tumbleweed
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
T="${TESTBOX:-$HOME/testbox/bin/testbox}"
[ -x "$T" ] || { echo "testbox not found at $T" >&2; exit 1; }

OUT="$ROOT/target/bench/distros-glibc234"
mkdir -p "$OUT"

if [ "$#" -gt 0 ]; then
  DISTROS=("$@")
else
  DISTROS=(rocky-9 alma-9 ubuntu-22.04 debian-12 ubuntu-24.04 debian-13 fedora-44 arch opensuse-tumbleweed)
fi

BUILD_BOX="tb-holtty-rocky9"
if ! "$T" ls | awk 'NR>1 {print $1}' | grep -qx "$BUILD_BOX"; then
  echo "==> Creating Rocky 9 (glibc 2.34) build container ($BUILD_BOX)..."
  "$T" new "$BUILD_BOX" rocky-9 --cpu 6 --memory 6GiB --disk 25GiB --ttl 12h
  "$T" sh "$BUILD_BOX" -- bash -c 'set -euo pipefail
    dnf install -y -q dnf-plugins-core epel-release
    dnf config-manager --set-enabled crb
    dnf install -y -q gcc gcc-c++ make clang pkgconf-pkg-config curl ca-certificates git tar gzip \
      libxkbcommon-devel libxkbcommon-x11-devel wayland-devel vulkan-headers vulkan-loader-devel \
      libxcb-devel libX11-devel fontconfig-devel freetype-devel openssl-devel libzstd-devel binutils
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
  '
fi

echo "==> Syncing workspace sources into $BUILD_BOX:/src..."
"$T" sh "$BUILD_BOX" -- bash -c 'mkdir -p /src && find /src -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +'
tar -C "$ROOT" --exclude='./target' --exclude='./dist' --exclude='./.git' -cf - . \
  | "$T" sh "$BUILD_BOX" -- tar -C /src -xf -

echo "==> Building glibc 2.34 release archive..."
"$T" sh "$BUILD_BOX" -- bash -c 'set -euo pipefail
  cd /src
  export PATH="$HOME/.cargo/bin:$PATH"
  VERSION=$(sed -n "s/^version = \"\(.*\)\"/\1/p" Cargo.toml)
  cargo build --release -p holtty-app -p holtty-cli --features holtty-app/self-update
  D="dist/holtty-${VERSION}-linux-x86_64"
  rm -rf dist
  install -Dm755 target/release/holtty-app "$D/bin/holtty-app"
  install -Dm755 target/release/holtty "$D/bin/holtty"
  install -Dm644 packaging/linux/holtty.desktop "$D/share/applications/holtty.desktop"
  install -Dm644 assets/icon.svg "$D/share/icons/hicolor/scalable/apps/holtty.svg"
  for png in assets/icon/png/*.png; do
    size=$(basename "$png" .png)
    install -Dm644 "$png" "$D/share/icons/hicolor/${size}x${size}/apps/holtty.png"
  done
  install -Dm644 README.md LICENSE -t "$D/share/doc/holtty"
  tar -C dist -czf "dist/holtty-${VERSION}-linux-x86_64.tar.gz" "holtty-${VERSION}-linux-x86_64"
  echo "Max GLIBC holtty-app: $(objdump -T "$D/bin/holtty-app" | grep -o "GLIBC_[0-9.]*" | sort -uV | tail -1)"
  echo "Max GLIBC holtty:     $(objdump -T "$D/bin/holtty" | grep -o "GLIBC_[0-9.]*" | sort -uV | tail -1)"
  ls -lh "dist/holtty-${VERSION}-linux-x86_64.tar.gz" "$D/bin/"
'

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml")
ARCHIVE="$OUT/holtty-${VERSION}-linux-x86_64.tar.gz"
"$T" pull "$BUILD_BOX" "/src/dist/holtty-${VERSION}-linux-x86_64.tar.gz" "$ARCHIVE"

test_one() {
  local DISTRO=$1
  local LABEL="${DISTRO#images:}"
  LABEL="${LABEL//\//-}"
  local D="$OUT/$LABEL"
  mkdir -p "$D"
  local NAME="tb-h-${LABEL//[^a-zA-Z0-9]/-}"
  "$T" rm "$NAME" >/dev/null 2>&1 || true
  "$T" new "$NAME" "$DISTRO" --size medium --ttl 2h >"$D/new.log" 2>&1 || { echo "$LABEL | CREATE FAILED"; return 0; }
  local sh_="$T sh $NAME -- sh -c"
  $sh_ '. /etc/os-release; echo "$PRETTY_NAME"; (ldd --version 2>&1 || true) | head -1' >"$D/os.txt" 2>&1 || true
  "$T" push "$NAME" "$ARCHIVE" /root/holtty.tar.gz >/dev/null
  $sh_ 'command -v tar >/dev/null || dnf install -y -q tar >/dev/null 2>&1; mkdir -p ~/.local && tar -xzf /root/holtty.tar.gz -C ~/.local --strip-components=1' >"$D/install.txt" 2>&1 || true
  $sh_ '~/.local/bin/holtty >/tmp/cli.out 2>&1; echo "exit=$?"' >"$D/cli.txt" 2>&1 || true
  $sh_ 'ldd ~/.local/bin/holtty-app 2>&1 | grep -E "not found|version" || echo "ok"' >"$D/ldd-before.txt" 2>&1 || true

  case "$LABEL" in
    ubuntu*|debian*|mint*) PKG='export DEBIAN_FRONTEND=noninteractive; apt-get update -qq && apt-get install -y -qq xvfb xdotool mesa-vulkan-drivers libvulkan1 libxkbcommon-x11-0 imagemagick fontconfig fonts-dejavu-core >/dev/null' ;;
    fedora*) PKG='dnf install -y -q xorg-x11-server-Xvfb xdotool mesa-vulkan-drivers vulkan-loader libxkbcommon-x11 ImageMagick dejavu-sans-fonts >/dev/null' ;;
    rocky*|alma*|centos*) PKG='dnf install -y -q dnf-plugins-core epel-release >/dev/null && dnf config-manager --set-enabled crb >/dev/null 2>&1 || true; dnf install -y -q xorg-x11-server-Xvfb xdotool mesa-vulkan-drivers vulkan-loader libxkbcommon-x11 ImageMagick dejavu-sans-fonts >/dev/null' ;;
    arch) PKG='echo "Server = https://geo.mirror.pkgbuild.com/\$repo/os/\$arch" > /etc/pacman.d/mirrorlist; pacman -Sy --noconfirm --needed xorg-server-xvfb xdotool vulkan-swrast vulkan-icd-loader libxkbcommon-x11 imagemagick ttf-dejavu >/dev/null' ;;
    opensuse*) PKG='zypper -q -n in xorg-x11-server-Xvfb xdotool libvulkan_lvp libvulkan1 libxkbcommon-x11-0 ImageMagick dejavu-fonts >/dev/null' ;;
  esac
  $sh_ "$PKG" >"$D/pkg.txt" 2>&1 || true
  $sh_ 'ldd ~/.local/bin/holtty-app 2>&1 | grep -E "not found|version" || echo "ok"' >"$D/ldd-after.txt" 2>&1 || true
  $sh_ 'export DISPLAY=:9 XDG_RUNTIME_DIR=/tmp; Xvfb :9 -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 &
    for _ in $(seq 100); do [ -S /tmp/.X11-unix/X9 ] && break; sleep 0.1; done
    ~/.local/bin/holtty-app >/tmp/app.log 2>&1 & A=$!
    T0=$(date +%s%N); W=
    for _ in $(seq 400); do W=$(xdotool search --onlyvisible --pid $A 2>/dev/null | head -1); [ -n "$W" ] && break; kill -0 $A 2>/dev/null || break; sleep 0.05; done
    T1=$(date +%s%N)
    if [ -n "$W" ]; then echo "window $(( (T1 - T0) / 1000000 ))ms"; xdotool windowsize $W 1280 800; xdotool windowmove $W 0 0; xdotool windowfocus $W; else echo "NO WINDOW"; fi
    sleep 10
    if kill -0 $A 2>/dev/null; then echo "running"; else wait $A; echo "EXITED=$?"; fi
    import -window root /tmp/shot.png 2>/dev/null && echo "shot"
    kill $A 2>/dev/null || true' >"$D/app.txt" 2>&1 || true
  "$T" pull "$NAME" /tmp/shot.png "$D/shot.png" >/dev/null 2>&1 || true
  "$T" pull "$NAME" /tmp/app.log "$D/app.log" >/dev/null 2>&1 || true
  "$T" rm "$NAME" >/dev/null 2>&1 || true
  echo "$LABEL | $(head -1 "$D/os.txt") | $(sed -n 2p "$D/os.txt") | cli=$(tr -d '\n' <"$D/cli.txt") | ldd=$(tr '\n' ' ' <"$D/ldd-after.txt") | app=$(tr '\n' ' ' <"$D/app.txt")"
}

export -f test_one
export ROOT T OUT ARCHIVE
printf '%s\n' "${DISTROS[@]}" | xargs -P 4 -I{} bash -c 'test_one "$@"' _ {} | tee "$OUT/summary.txt"
