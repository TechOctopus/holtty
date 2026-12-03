#!/bin/sh
# Makes Holtty.app from built binaries: bundle.sh <holtty-app> <holtty> <version> <out-dir>
# The release workflow passes universal binaries; for your own Mac,
#   cargo build --release -p holtty-app -p holtty-cli
#   packaging/macos/bundle.sh target/release/holtty-app target/release/holtty 0.1.0 target/release
# The `holtty` command goes inside the app, at Holtty.app/Contents/MacOS/holtty.
set -eu

app_bin=$1
cli_bin=$2
version=$3
out=$4
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
app=$out/Holtty.app

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$app_bin" "$app/Contents/MacOS/holtty-app"
cp "$cli_bin" "$app/Contents/MacOS/holtty"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"

# The icon set: assets/icon/macos holds every size iconutil wants, named as it wants them.
iconset=$(mktemp -d)/Holtty.iconset
mkdir -p "$iconset"
for png in "$root"/assets/icon/macos/*.png; do
    cp "$png" "$iconset/icon_$(basename "$png")"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Holtty.icns"
rm -rf "$(dirname "$iconset")"

# Ad-hoc signed, which Apple silicon needs to run it at all. A Developer ID signature and notarization would
# also spare people Gatekeeper's warning on first open.
codesign --force --sign - "$app/Contents/MacOS/holtty"
codesign --force --sign - "$app"
echo "$app"
