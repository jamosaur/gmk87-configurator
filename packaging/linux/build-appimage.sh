#!/usr/bin/env bash
# Builds the Linux package: target/packaging/GMK87-configurator-<version>-<arch>.AppImage
#
# An AppImage is the AppImage project's small start-up program ("runtime") followed by a
# squashfs image of the app's folder. This script makes the image with mksquashfs and joins
# the two; it runs nothing it downloads. The runtime is fetched once from
# https://github.com/AppImage/type2-runtime, or taken from the file named in APPIMAGE_RUNTIME.
# Everything this script writes stays under target/packaging.
#
# The program loads the desktop's own Wayland/X11, xkbcommon and graphics libraries when it
# starts, so none are put in the package. It needs the C library of the machine it was built
# on or a newer one, so build on the oldest system the package should run on.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)
arch=$(uname -m)
out="$root/target/packaging"
appdir="$out/AppDir"
id=gmk87-configurator

cargo build --release --manifest-path "$root/Cargo.toml"

rm -rf "$appdir"
install -Dm755 "$root/target/release/gmk87-asset-editor" "$appdir/usr/bin/$id"
install -Dm644 "$root/packaging/linux/$id.desktop" "$appdir/usr/share/applications/$id.desktop"
install -Dm644 "$root/packaging/icon.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/$id.svg"
install -Dm644 "$root/packaging/icon-256.png" "$appdir/usr/share/icons/hicolor/256x256/apps/$id.png"
ln -s "usr/share/applications/$id.desktop" "$appdir/$id.desktop"
ln -s "usr/share/icons/hicolor/256x256/apps/$id.png" "$appdir/$id.png"
ln -s "$id.png" "$appdir/.DirIcon"
ln -s "usr/bin/$id" "$appdir/AppRun"

runtime=${APPIMAGE_RUNTIME:-"$out/runtime-$arch"}
if [ ! -s "$runtime" ]; then
    curl -fsSL -o "$runtime" "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-$arch"
fi

image="$out/app.squashfs"
mksquashfs "$appdir" "$image" -root-owned -noappend -comp zstd -quiet -no-progress

package="$out/GMK87-configurator-$version-$arch.AppImage"
cat "$runtime" "$image" > "$package"
chmod +x "$package"
rm "$image"
echo "$package"
