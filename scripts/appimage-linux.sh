#!/bin/sh
# Builds GrytRS-<version>-linux-<arch>.AppImage from the tarball scripts/bundle-linux.sh makes. Local only.
# Usage: scripts/appimage-linux.sh <GrytRS-*.tar.gz> [out dir]. Fetches appimagetool 1.9.1 once into the out dir, pinned by sha256.
set -eu
tarball=${1:?path to the tarball from bundle-linux.sh}
out=${2:-target/bundle}
root=$(cd "$(dirname "$0")/.." && pwd)
arch=$(uname -m)
case "$arch" in
  x86_64) sha=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 ;;
  aarch64) sha=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158 ;;
  *) echo "no pinned appimagetool for $arch" >&2; exit 1 ;;
esac
tool="$out/appimagetool-$arch.AppImage"
mkdir -p "$out"
if [ ! -x "$tool" ]; then
  curl -fsSL -o "$tool" "https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-$arch.AppImage"
  echo "$sha  $tool" | sha256sum -c - || { rm -f "$tool"; exit 1; }
  chmod +x "$tool"
fi

name=$(basename "$tarball" -portable.tar.gz)
dir="$out/$name.AppDir"
rm -rf "$dir"
mkdir -p "$dir/usr/bin"
tar -C "$dir/usr/bin" --strip-components=1 -xzf "$tarball"
cp "$root/crates/gryt-desktop/assets/icon-macos.png" "$dir/chat.gryt.rs.png"
cat > "$dir/chat.gryt.rs.desktop" <<'D'
[Desktop Entry]
Type=Application
Name=GrytRS
Exec=gryt-desktop %U
Icon=chat.gryt.rs
Terminal=false
Categories=Network;
MimeType=x-scheme-handler/gryt;
D
cat > "$dir/AppRun" <<'R'
#!/bin/sh
exec "$(dirname "$(readlink -f "$0")")/usr/bin/gryt-desktop" "$@"
R
chmod +x "$dir/AppRun"
# The runtime reads zstd and gzip, not xz. These come after the tool's own -b 128K, and mksquashfs goes by the last one.
ARCH=$arch "$tool" --appimage-extract-and-run --comp zstd \
  --mksquashfs-opt -Xcompression-level --mksquashfs-opt 22 --mksquashfs-opt -b --mksquashfs-opt 1M "$dir" "$out/$name.AppImage"
rm -rf "$dir"
echo "$out/$name.AppImage"
