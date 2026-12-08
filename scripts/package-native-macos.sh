#!/usr/bin/env bash
set -euo pipefail

if [[ "$(uname -s)" != Darwin ]]; then
  echo "Build the native macOS application on macOS with Xcode Command Line Tools." >&2
  exit 1
fi
case "${1:-aarch64-apple-darwin}" in
  aarch64-apple-darwin) target=aarch64-apple-darwin; arch=arm64 ;;
  x86_64-apple-darwin) target=x86_64-apple-darwin; arch=x86_64 ;;
  *) echo "Usage: $0 [aarch64-apple-darwin|x86_64-apple-darwin]" >&2; exit 2 ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root/native"
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo build --release --locked --target "$target" -p sevenpaws-app -p sevenpaws-ui
version="$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml | head -n 1)"
[[ -n "$version" ]]
release="$root/native/target/$target/release"
out="$release/bundle"
mkdir -p "$out"
stage="$(mktemp -d "$out/.macos-stage.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/7paws.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$release/7paws" "$release/7paws-settings" "$app/Contents/MacOS/"
cp "$root/native/macos/Info.plist" "$app/Contents/Info.plist"
plist="$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set CFBundleShortVersionString $version" "$plist"
/usr/libexec/PlistBuddy -c "Set CFBundleVersion $version" "$plist"
/usr/libexec/PlistBuddy -c "Set LSMinimumSystemVersion $MACOSX_DEPLOYMENT_TARGET" "$plist"
plutil -lint "$plist"

iconset="$stage/7paws.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$root/assets/app-icon.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$root/assets/app-icon.png" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/7paws.icns"
for binary in 7paws 7paws-settings; do
  actual="$(lipo -archs "$app/Contents/MacOS/$binary")"
  [[ "$actual" == "$arch" ]] || { echo "Wrong architecture for $binary: $actual" >&2; exit 1; }
done
codesign --force --sign - --identifier com.qoder.7paws.settings "$app/Contents/MacOS/7paws-settings"
codesign --force --sign - --identifier com.qoder.7paws "$app/Contents/MacOS/7paws"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
[[ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$plist")" == com.qoder.7paws ]]
ditto "$app" "$out/7paws.app"
ditto -c -k --sequesterRsrc --keepParent "$app" "$out/7paws_${version}_${arch}-native-app.zip"
image="$stage/image"
mkdir -p "$image"
ditto "$app" "$image/7paws.app"
ln -s /Applications "$image/Applications"
hdiutil create -volname 7paws -srcfolder "$image" -ov -format UDZO "$out/7paws_${version}_${arch}-native.dmg"
echo "Native macOS bundle: $out"
