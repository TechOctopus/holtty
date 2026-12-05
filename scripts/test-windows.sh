#!/usr/bin/env bash
# Cross-compile Holtty for Windows (x86_64-pc-windows-msvc via cargo-xwin) and test the resulting
# holtty.exe, holtty-core unit tests, and holtty-app.exe under Wine64 inside a testbox container —
# works without KVM/VT-x. Pass --vm when /dev/kvm is enabled to also test inside a Windows 11 VM.
#
# Usage:
#   scripts/test-windows.sh [--release] [--vm] [--clean]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
T="${TESTBOX:-$HOME/testbox/bin/testbox}"
NAME="tb-holtty-win"
PROFILE="debug"
CARGO_FLAGS=""
USE_VM=0
CLEAN=0

for arg in "$@"; do
  case "$arg" in
    --release) PROFILE="release"; CARGO_FLAGS="--release" ;;
    --vm) USE_VM=1 ;;
    --clean) CLEAN=1 ;;
    -h|--help) sed -n '2,8p' "$0"; exit 0 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

[ -x "$T" ] || { echo "testbox not found at $T" >&2; exit 1; }

if [ "$CLEAN" -eq 1 ]; then
  "$T" rm "$NAME" 2>/dev/null || true
  exit 0
fi

# Provision reusable Windows cross-build + Wine container once.
if ! "$T" ls | awk 'NR>1 {print $1}' | grep -qx "$NAME"; then
  echo "==> Creating reusable Windows cross-build + Wine container ($NAME)..."
  "$T" new "$NAME" ubuntu-24.04 --cpu 6 --memory 6GiB --disk 25GiB --ttl 24h
  "$T" sh "$NAME" -- bash -c 'set -euo pipefail
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq clang lld llvm curl ca-certificates pkg-config build-essential \
      wine wine64 xvfb xdotool imagemagick libgl1-mesa-dri mesa-vulkan-drivers fonts-dejavu-core
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --default-toolchain stable --target x86_64-pc-windows-msvc
    export PATH="$HOME/.cargo/bin:$PATH"
    XWIN_VER=$(curl -fsSL https://api.github.com/repos/rust-cross/cargo-xwin/releases/latest | grep -oE "\"tag_name\": \"v[^\"]+\"" | head -1 | cut -d\" -f4)
    curl -fsSL "https://github.com/rust-cross/cargo-xwin/releases/download/${XWIN_VER}/cargo-xwin-${XWIN_VER}.x86_64-unknown-linux-musl.tar.gz" | tar -xz -C "$HOME/.cargo/bin"
  '
fi

echo "==> Syncing workspace sources into $NAME:/src..."
"$T" sh "$NAME" -- bash -c 'mkdir -p /src && find /src -mindepth 1 -maxdepth 1 ! -name target -exec rm -rf {} +'
tar -C "$ROOT" --exclude='./target' --exclude='./dist' --exclude='./.git' -cf - . \
  | "$T" sh "$NAME" -- tar -C /src -xf -

echo "==> Cross-compiling Windows ($PROFILE): holtty-core tests, holtty.exe, holtty-app.exe..."
"$T" sh "$NAME" -- bash -c "set -euo pipefail
  cd /src
  export PATH=\"\$HOME/.cargo/bin:\$PATH\"
  WINE=\$(command -v wine64 || command -v wine || echo /usr/lib/wine/wine64)
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=\"\$WINE\"
  export WINEDEBUG=-all
  export WINEPREFIX=/root/.wine-holtty
  mkdir -p \"\$WINEPREFIX/drive_c/windows/system32\"

  # Wine 9.0 leaves pdh.dll!PdhEnumObjectsW as an aborting stub, which sysinfo calls on Windows.
  # Build a tiny test-only pdh.dll shim inside the Wine prefix (never shipped) so sysinfo falls back
  # cleanly to GetSystemTimes under Wine, letting unit tests, holtty.exe, and holtty-app.exe run.
  cat >/tmp/pdh_shim.c <<'EOF'
#define EXP __declspec(dllexport)
#define PDH_NO_DATA 0x800007D5u
EXP unsigned int __stdcall PdhEnumObjectsW(void *a, void *b, void *c, void *d, unsigned int e, int f) { return PDH_NO_DATA; }
EXP unsigned int __stdcall PdhOpenQueryW(void *a, unsigned long long b, void *c) { return PDH_NO_DATA; }
EXP unsigned int __stdcall PdhCloseQuery(void *a) { return 0; }
EXP unsigned int __stdcall PdhAddEnglishCounterW(void *a, void *b, unsigned long long c, void *d) { return PDH_NO_DATA; }
EXP unsigned int __stdcall PdhRemoveCounter(void *a) { return 0; }
EXP unsigned int __stdcall PdhCollectQueryData(void *a) { return PDH_NO_DATA; }
EXP unsigned int __stdcall PdhGetFormattedCounterValue(void *a, unsigned int b, void *c, void *d) { return PDH_NO_DATA; }
EXP unsigned int __stdcall PdhGetFormattedCounterArrayW(void *a, unsigned int b, void *c, void *d, void *e) { return PDH_NO_DATA; }
EOF
  clang --target=x86_64-pc-windows-msvc -c /tmp/pdh_shim.c -o /tmp/pdh_shim.obj
  lld-link /dll /noentry /out:\"\$WINEPREFIX/drive_c/windows/system32/pdh.dll\" /tmp/pdh_shim.obj
  export WINEDLLOVERRIDES='pdh=n'

  echo '--- Building holtty-cli + holtty-app (with self-update) for x86_64-pc-windows-msvc ---'
  cargo xwin build $CARGO_FLAGS --target x86_64-pc-windows-msvc -p holtty-cli -p holtty-app --features holtty-app/self-update

  echo '--- Running holtty-core + holtty-app (self-update) Windows unit tests under Wine ---'
  cargo xwin test --target x86_64-pc-windows-msvc -p holtty-core --no-fail-fast
  cargo xwin test --target x86_64-pc-windows-msvc -p holtty-app --features self-update --no-fail-fast

  echo '--- Running holtty.exe under Wine ---'
  BIN=/src/target/x86_64-pc-windows-msvc/$PROFILE
  ls -lh \"\$BIN/holtty.exe\" \"\$BIN/holtty-app.exe\"
  \"\$WINE\" \"\$BIN/holtty.exe\" --version
  \"\$WINE\" \"\$BIN/holtty.exe\"
  \"\$WINE\" \"\$BIN/holtty.exe\" --json | head -c 400; echo

  echo '--- Smoke-testing holtty-app.exe under Wine + Xvfb ---'
  export DISPLAY=:91 XDG_RUNTIME_DIR=/tmp
  Xvfb :91 -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 &
  XPID=\$!
  sleep 1.5
  WINEDEBUG=err+module \"\$WINE\" \"\$BIN/holtty-app.exe\" >/tmp/win-app.log 2>&1 &
  APID=\$!
  W=''
  for _ in \$(seq 160); do
    W=\$(xdotool search --onlyvisible --name Holtty 2>/dev/null | head -1 || true)
    [ -n \"\$W\" ] && break
    kill -0 \$APID 2>/dev/null || break
    sleep 0.1
  done
  if [ -n \"\$W\" ]; then
    echo \"holtty-app.exe window opened under Wine (id=\$W)\"
    sleep 4
    import -window root /tmp/win-app.png 2>/dev/null || true
    kill -0 \$APID 2>/dev/null && echo 'holtty-app.exe still running after 4s' || echo 'holtty-app.exe exited'
  else
    echo 'holtty-app.exe did not open a window under Wine (D3D11/DirectWrite limitation or error); log:'
    cat /tmp/win-app.log | head -30 || true
  fi
  kill \$APID 2>/dev/null || true
  kill \$XPID 2>/dev/null || true
"

OUT="$ROOT/target/bench/windows"
mkdir -p "$OUT"
"$T" pull "$NAME" "/src/target/x86_64-pc-windows-msvc/$PROFILE/holtty.exe" "$OUT/holtty.exe"
"$T" pull "$NAME" "/src/target/x86_64-pc-windows-msvc/$PROFILE/holtty-app.exe" "$OUT/holtty-app.exe"
"$T" pull "$NAME" /tmp/win-app.png "$OUT/win-app.png" 2>/dev/null || true
"$T" pull "$NAME" /tmp/win-app.log "$OUT/win-app.log" 2>/dev/null || true
echo "==> Windows binaries pulled to $OUT"
ls -lh "$OUT/holtty.exe" "$OUT/holtty-app.exe"

if [ "$USE_VM" -eq 1 ]; then
  if [ ! -e /dev/kvm ]; then
    echo "ERROR: --vm requested, but /dev/kvm is unavailable (enable VT-x in BIOS)." >&2
    exit 1
  fi
  VM="tb-holtty-winvm"
  "$T" rm "$VM" 2>/dev/null || true
  "$T" windows "$VM" --size medium --ttl 2h
  "$T" push "$VM" "$OUT/holtty.exe" 'C:\Users\Public\holtty.exe'
  "$T" push "$VM" "$OUT/holtty-app.exe" 'C:\Users\Public\holtty-app.exe'
  "$T" sh "$VM" -- 'C:\Users\Public\holtty.exe'
  "$T" rm "$VM"
fi
