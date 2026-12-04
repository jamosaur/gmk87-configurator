#!/usr/bin/env bash
# Builds the macOS package, on a Mac: target/packaging/GMK87-configurator-<version>-macos.dmg
#
# The app inside runs on both Apple silicon and Intel Macs. It is signed "ad hoc" only: it has
# no Apple developer signature and is not notarised, so the first time it is opened macOS
# refuses, and it has to be opened once with right-click > Open (or allowed under System
# Settings > Privacy & Security). Everything this script writes stays under target/.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)
out="$root/target/packaging"
stage="$out/dmg"
app="$stage/GMK87 configurator.app"

built=()
for target in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$target"
    MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --target "$target" --manifest-path "$root/Cargo.toml"
    built+=("$root/target/$target/release/gmk87-asset-editor")
done

rm -rf "$stage"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/gmk87-configurator" "${built[@]}"
sed "s/@VERSION@/$version/g" "$root/packaging/macos/Info.plist" > "$app/Contents/Info.plist"

# The icon in the sizes macOS asks for.
icons="$out/icon.iconset"
rm -rf "$icons"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$root/packaging/macos/icon-1024.png" --out "$icons/icon_${size}x${size}.png" > /dev/null
    sips -z "$((size * 2))" "$((size * 2))" "$root/packaging/macos/icon-1024.png" --out "$icons/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns -o "$app/Contents/Resources/icon.icns" "$icons"

codesign --force --deep --sign - "$app"

ln -s /Applications "$stage/Applications"
package="$out/GMK87-configurator-$version-macos.dmg"
rm -f "$package"
# hdiutil sizes the image from the folder and comes out too small for a program this large
# ("No space left on device"), so the size is given: the folder plus room for the file system.
size=$(( $(du -sm "$stage" | cut -f1) + 40 ))
hdiutil create -volname "GMK87 configurator" -srcfolder "$stage" -fs HFS+ -size "${size}m" -ov -format UDZO "$package"
echo "$package"
