#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Downloads the pinned AppImage tools into <dir> and checks their SHA-256:
#   <dir>/appimagetool/AppRun   appimagetool, unpacked (runs without FUSE)
#   <dir>/runtime-x86_64        the AppImage runtime that becomes part of every AppImage
#   <dir>/lizenzen/             licence texts of the runtime and what it links statically
# Used by CI only; the programs themselves never download anything.
set -euo pipefail

dir=${1:?usage: fetch-appimage-tools.sh <dir>}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

TOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
TOOL_SHA256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_TAG=20251108
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/$RUNTIME_TAG/runtime-x86_64
RUNTIME_SHA256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

fetch() {
  curl --fail --silent --show-error --location --retry 3 --output "$2" "$1"
}

verify() {
  echo "$2  $1" | sha256sum --check --strict --quiet
}

mkdir -p "$dir/lizenzen"
cd "$dir"

fetch "$TOOL_URL" appimagetool.AppImage
verify appimagetool.AppImage "$TOOL_SHA256"
chmod +x appimagetool.AppImage
rm -rf squashfs-root appimagetool
./appimagetool.AppImage --appimage-extract >/dev/null
mv squashfs-root appimagetool
rm appimagetool.AppImage

fetch "$RUNTIME_URL" runtime-x86_64
verify runtime-x86_64 "$RUNTIME_SHA256"

# The runtime is MIT licensed and links musl, libfuse, squashfuse, zstd and zlib statically
# (its LICENSE file names them); their licence texts go into every AppImage.
fetch "https://raw.githubusercontent.com/AppImage/type2-runtime/$RUNTIME_TAG/LICENSE" lizenzen/type2-runtime-MIT.txt
# git.musl-libc.org refuses CI runners; the text is kept in the repository (licenses/README.md).
cp "$here/licenses/musl-COPYRIGHT.txt" lizenzen/musl-COPYRIGHT.txt
fetch https://raw.githubusercontent.com/libfuse/libfuse/master/LGPL2.txt lizenzen/libfuse-LGPL-2.1.txt
fetch https://raw.githubusercontent.com/vasi/squashfuse/master/LICENSE lizenzen/squashfuse-LICENSE.txt
fetch https://raw.githubusercontent.com/facebook/zstd/dev/LICENSE lizenzen/zstd-BSD-3-Clause.txt
fetch https://raw.githubusercontent.com/madler/zlib/master/LICENSE lizenzen/zlib-LICENSE.txt
