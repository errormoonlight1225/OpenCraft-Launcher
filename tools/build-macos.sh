#!/usr/bin/env bash
# Build the universal macOS app (x86_64 for 10.12+, arm64 for 11+) and zip it
# into dist/OpenCraftLauncher-macos-universal.zip. Used by the release workflow;
# works on both Intel and Apple Silicon runners (the other slice cross-builds).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep -A3 'macro_rules! ocl_version' src/main.rs | grep -oE '"[^"]+"' | tr -d '"')
# Beta builds prioritize iteration speed. Avoid whole-graph ThinLTO for both
# slices, retaining optimized release code and the stable channel's profile.
if [[ "$VERSION" == *-beta* ]]; then
  export CARGO_PROFILE_RELEASE_LTO=false
fi

for target in x86_64-apple-darwin aarch64-apple-darwin; do
  deployment=11.0
  if [[ "$target" == x86_64-* ]]; then deployment=10.12; fi
  echo "::group::Build $target (macOS $deployment)"
  start=$SECONDS
  MACOSX_DEPLOYMENT_TARGET="$deployment" cargo build --locked --release --target "$target"
  echo "::endgroup::"
  echo "$target built in $((SECONDS-start))s"
done

APP="dist/Open Craft Launcher.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/opencraft-launcher" \
  target/x86_64-apple-darwin/release/opencraft-launcher \
  target/aarch64-apple-darwin/release/opencraft-launcher
SHORT=$(echo "$VERSION" | cut -d. -f1-3)
sed -e "s/@SHORT_VERSION@/$SHORT/g" -e "s/@VERSION@/$VERSION/g" assets/macos/Info.plist > "$APP/Contents/Info.plist"
ICONSET=$(mktemp -d)/icon.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256; do
  sips -z $s $s assets/icon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  d=$((s*2)); sips -z $d $d assets/icon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/icon.icns"
codesign --force --deep --sign - "$APP"
lipo -info "$APP/Contents/MacOS/opencraft-launcher"
otool -l target/x86_64-apple-darwin/release/opencraft-launcher | grep -A3 -E "LC_VERSION_MIN_MACOSX|LC_BUILD_VERSION" | head -8
(cd dist && ditto -c -k --keepParent "Open Craft Launcher.app" OpenCraftLauncher-macos-universal.zip)
rm -rf "$APP"
