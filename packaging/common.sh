# Shared by the build scripts of macOS and Linux: `. packaging/common.sh` from the repository's folder.
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/np-desktop/Cargo.toml | head -n 1)
[ -n "$version" ] || { echo "no version in crates/np-desktop/Cargo.toml" >&2; exit 1; }
target=${CARGO_TARGET_DIR:-target}
dist=dist/next
id=io.github.devdocs404.notepad

# icon_png <out>: the 256 pixel picture in the app's icon, which is a PNG file inside the .ico.
icon_png() {
  local ico=assets/Notepad.ico count i at
  count=$(od -An -tu2 -j4 -N2 "$ico")
  for ((i = 0; i < count; i++)); do
    at=$((6 + 16 * i))
    # A width of 0 means 256; then come the size and the place of the picture.
    if [ $(($(od -An -tu1 -j$at -N1 "$ico"))) -eq 0 ]; then
      dd if="$ico" of="$1" bs=1 skip=$(($(od -An -tu4 -j$((at + 12)) -N4 "$ico"))) count=$(($(od -An -tu4 -j$((at + 8)) -N4 "$ico"))) 2>/dev/null
      [ "$(dd if="$1" bs=1 skip=1 count=3 2>/dev/null)" = PNG ] && return
    fi
  done
  echo "no 256 pixel PNG in $ico" >&2
  return 1
}
