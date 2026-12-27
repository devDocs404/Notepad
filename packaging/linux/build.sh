#!/usr/bin/env bash
# Builds the Linux packages of the new app into dist/next/:
#   Notepad-next-<version>-linux-<arch>.deb
#   Notepad-next-<version>-linux-<arch>.AppImage
# For the computer it runs on (x86_64 or aarch64). Needs cargo, curl, binutils and dpkg-deb. The two AppImage
# tools are fetched on the first run (fixed version, hash checked) and kept in .tools/appimage.
# The packages run on systems with the same or a newer glibc than this one: build on an old one.
# Usage: packaging/linux/build.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
. packaging/common.sh
trap 'echo "packaging/linux/build.sh failed in line $LINENO" >&2' ERR

arch=$(uname -m)
case $arch in
  x86_64)
    deb_arch=amd64
    tool_sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
    ;;
  aarch64)
    deb_arch=arm64
    tool_sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
    ;;
  *) echo "no package for $arch" >&2; exit 1 ;;
esac

# fetch <url> <sha256> <file>
fetch() {
  [ -f "$3" ] && echo "$2  $3" | sha256sum --check --status && return
  curl --fail --silent --show-error --location --proto '=https' --output "$3" "$1"
  echo "$2  $3" | sha256sum --check --quiet || { rm -f "$3"; echo "$1 has changed: hash mismatch" >&2; return 1; }
}

cargo build --release --locked -p np-desktop
exe=$target/release/notepad-next
mkdir -p "$dist"
name=$dist/Notepad-next-$version-linux-$arch
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# ---- the files as they are installed
root=$work/root
install -Dm755 "$exe" "$root/usr/bin/notepad-next"
install -Dm644 packaging/linux/$id.desktop "$root/usr/share/applications/$id.desktop"
install -d "$root/usr/share/metainfo" "$root/usr/share/icons/hicolor/256x256/apps"
sed "s/@VERSION@/$version/; s/@DATE@/$(date -u +%F)/" packaging/linux/$id.metainfo.xml > "$root/usr/share/metainfo/$id.metainfo.xml"
icon_png "$root/usr/share/icons/hicolor/256x256/apps/$id.png"
chmod -R u=rwX,go=rX "$root"

# ---- AppImage
tools=.tools/appimage
mkdir -p $tools
fetch "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage" $tool_sha "$tools/appimagetool-$arch"
fetch "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch" $runtime_sha "$tools/runtime-$arch"
chmod +x "$tools/appimagetool-$arch"
app=$work/Notepad.AppDir
cp -a "$root" "$app"
ln -s usr/bin/notepad-next "$app/AppRun"
ln -s usr/share/applications/$id.desktop "$app/$id.desktop"
ln -s usr/share/icons/hicolor/256x256/apps/$id.png "$app/$id.png"
ln -s $id.png "$app/.DirIcon"
# Unpacks itself instead of mounting, as a build machine often has no FUSE.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$arch "$tools/appimagetool-$arch" --no-appstream --runtime-file "$tools/runtime-$arch" "$app" "$name.AppImage"

# ---- .deb
install -Dm644 LICENSE "$root/usr/share/doc/notepad-next/copyright"
glibc=$(objdump -T "$exe" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n 1)
[ -n "$glibc" ] || { echo "no glibc version in $exe" >&2; exit 1; }
size=$(du -sk "$root/usr" | cut -f 1)
# The libraries are loaded while the app runs, so nothing but this list names them.
install -d "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<END
Package: notepad-next
Version: $version
Architecture: $deb_arch
Maintainer: devDocs404 <noreply@github.com>
Installed-Size: $size
Depends: libc6 (>= $glibc), libgcc-s1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0
Recommends: xdg-utils, xdg-desktop-portal, libglib2.0-bin, curl
Section: editors
Priority: optional
Homepage: https://github.com/devDocs404/Notepad
Description: Edit text files and view documents
 A small and fast text editor with tabs and a Markdown preview. It also shows
 tables, Word documents, images and PDF files. This is a preview version.
END
dpkg-deb --root-owner-group --build "$root" "$name.deb"

ls -l "$name".*
