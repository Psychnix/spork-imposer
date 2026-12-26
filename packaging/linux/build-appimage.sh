#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the Linux test AppImage from the assembled test package of the CI job "package".
#   build-appimage.sh <package dir> <tools dir> <output file>
# <tools dir> comes from fetch-appimage-tools.sh. Nothing is downloaded here.
set -euo pipefail

pkg=${1:?usage: build-appimage.sh <package dir> <tools dir> <output file>}
tools=${2:?usage: build-appimage.sh <package dir> <tools dir> <output file>}
out=${3:?usage: build-appimage.sh <package dir> <tools dir> <output file>}
here=$(cd "$(dirname "$0")" && pwd)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
appdir="$work/SporkImposer.AppDir"
doc="$appdir/usr/share/doc/spork-imposer"

# The programs look for the render worker, PDFium, spork and the test PDF next to themselves.
mkdir -p "$appdir/usr/bin" "$doc"
for file in spork spork-app spork-render-worker spork-prototype libpdfium.so \
  book-1024.pdf; do
  cp "$pkg/$file" "$appdir/usr/bin/"
done
cp -r "$pkg/resources" "$appdir/usr/bin/"
cp -r "$pkg/lizenzen" "$doc/"
cp "$pkg/README.txt" "$pkg/CHECKLIST.md" "$pkg"/DRITTSOFTWARE-*.html "$doc/"
mkdir -p "$doc/lizenzen/appimage-laufzeit"
cp "$tools"/lizenzen/* "$doc/lizenzen/appimage-laufzeit/"

install -m 755 "$here/AppRun" "$appdir/AppRun"
cp "$here/spork-imposer-test.desktop" "$here/spork-imposer.svg" "$appdir/"
mkdir -p "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/scalable/apps"
cp "$here/spork-imposer-test.desktop" "$appdir/usr/share/applications/"
cp "$here/spork-imposer.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/"

# No update information and no AppStream check: this is a test package, not a release.
ARCH=x86_64 "$tools/appimagetool/AppRun" --no-appstream \
  --runtime-file "$tools/runtime-x86_64" "$appdir" "$out"
chmod +x "$out"
