#!/usr/bin/env bash
# Packs target/release/locus and sidecar/bin/sidecar into the two Linux downloads, each with a
# .sha256, in dist/:
#   locus-<version>-linux-x64.tar.gz     bin/, lib/ and share/, ready to unpack into ~/.local
#   locus-<version>-linux-x64.AppImage   the same files as one program
# Used by release-linux.yml; it also runs on any x64 Linux after the two programs are built:
#   scripts/ci/package-linux.sh <version>
set -euo pipefail
cd "$(dirname "$0")/../.."
version=${1:?usage: package-linux.sh <version>}
name=locus-$version-linux-x64

# The programs must start on the oldest system Locus supports (Ubuntu 22.04, glibc 2.35) with the
# libraries every desktop has. Nothing is bundled, so a new dependency must be a decision.
allowed='^(ld-linux-x86-64|lib(c|m|gcc_s|dl|pthread|rt|resolv|fontconfig|freetype|xcb|xkbcommon|xkbcommon-x11|X11|X11-xcb|wayland-client))\.so'
for exe in target/release/locus sidecar/bin/sidecar; do
  extra=$(readelf -d "$exe" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | grep -vE "$allowed" || true)
  if [ -n "$extra" ]; then
    echo "$exe needs libraries that not every desktop has:" $extra >&2
    exit 1
  fi
  glibc=$(readelf -V "$exe" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n 1 || true)
  if [ "$(printf '%s\n' "$glibc" GLIBC_2.35 | sort -V | tail -n 1)" != GLIBC_2.35 ]; then
    echo "$exe needs $glibc; build it on Ubuntu 22.04" >&2
    exit 1
  fi
done

rm -rf stage/linux
root=stage/linux/$name
# Locus finds the sidecar next to its own file, so the two share a folder that is not on PATH.
install -D -m 755 -t "$root/lib/locus" target/release/locus sidecar/bin/sidecar
mkdir -p "$root/bin"
ln -s ../lib/locus/locus "$root/bin/locus"
install -D -m 644 -t "$root/share/applications" installer/linux/locus.desktop
install -D -m 644 crates/app/assets/app-icon.svg "$root/share/icons/hicolor/scalable/apps/locus.svg"
install -D -m 644 -t "$root/share/doc/locus" LICENSE THIRD_PARTY_LICENSES.md

mkdir -p dist
tar -C stage/linux --sort=name --owner=0 --group=0 --numeric-owner -czf "dist/$name.tar.gz" "$name"

appdir=stage/linux/AppDir
mkdir -p "$appdir"
cp -a "$root" "$appdir/usr"
ln -s usr/bin/locus "$appdir/AppRun"
ln -s usr/share/applications/locus.desktop "$appdir/locus.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/locus.svg "$appdir/locus.svg"
ln -s locus.svg "$appdir/.DirIcon"

# appimagetool, and the small program at the start of every AppImage that mounts the rest.
tools=.ci-tools/downloads
mkdir -p "$tools"
fetch() { # file, sha256, url
  if ! echo "$2  $tools/$1" | sha256sum --check --status 2>/dev/null; then
    curl -fsSL --retry 3 -o "$tools/$1" "$3"
    echo "$2  $tools/$1" | sha256sum --check --quiet
  fi
}
fetch appimagetool-1.9.1 ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
  https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
fetch runtime-20251108 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
  https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
chmod +x "$tools/appimagetool-1.9.1"
# --appimage-extract-and-run: works without FUSE (containers, CI).
ARCH=x86_64 "$tools/appimagetool-1.9.1" --appimage-extract-and-run --no-appstream \
  --runtime-file "$tools/runtime-20251108" "$appdir" "dist/$name.AppImage"

cd dist
for f in "$name.tar.gz" "$name.AppImage"; do
  sha256sum "$f" > "$f.sha256"
done
ls -l
