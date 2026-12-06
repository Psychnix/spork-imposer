#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Imports the vendored C sources of spork-barcode from the libzint release archive (ADR-0018).
# Usage: import.sh <zint-X-src.tar.gz>
# Checks the archive against the SHA-256 below, then copies only the files the build needs:
# no file or raster output modules, no embedded fonts, no tests, tools or build files.
# After an update: adjust version and hash here, rerun, compare the source list in ../build.rs
# with backend/CMakeLists.txt of the new release, and update README.md.
set -euo pipefail

ZINT_VERSION=2.16.0
ZINT_SHA256=37e767afada2403bb9ae49b93a19eb0a9e944a0c278d9f23522746b3d08a3c4b

[ $# -eq 1 ] || { echo "usage: $0 <zint-src.tar.gz>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)

echo "$ZINT_SHA256  $1" | sha256sum -c - >/dev/null || { echo "checksum mismatch: $1" >&2; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar xzf "$1" -C "$tmp"
src="$tmp/zint-$ZINT_VERSION-src"
[ -d "$src/backend" ] || { echo "unexpected archive layout" >&2; exit 1; }

rm -rf "$here/zint"
mkdir -p "$here/zint/backend"
cp "$src/LICENSE" "$src/README" "$here/zint/"

# Encoders, common code and the vector/buffer output (zint_symbol -> rectangles).
for f in 2of5 2of5inter 2of5inter_based auspost aztec bc412 channel codabar codablock code \
         code1 code11 code128 code128_based code16k code49 common composite dmatrix dotcode \
         dxfilmedge eci filemem general_field gridmtx gs1 hanxin imail large library mailmark \
         maxicode medical output pdf417 plessey postal qr reedsol rss telepen ultra upcean \
         vector; do
  cp "$src/backend/$f.c" "$here/zint/backend/"
done

# Headers of the files above. zintconfig.h is the fixed version header of the release;
# the excluded raster/file modules (bmp, pcx, tif, emf, raster_font) bring their own.
for f in aztec big5 channel_precalcs code1 code128 code49 common composite dmatrix \
         dmatrix_trace eci eci_sb filemem gb18030 gb2312 gbk general_field gridmtx gs1 \
         gs1_lint hanxin iso3166 iso4217 ksx1001 large maxicode output pdf417 pdf417_tabs \
         pdf417_trace qr reedsol reedsol_logs rss sjis zfiletypes zint zintconfig; do
  cp "$src/backend/$f.h" "$here/zint/backend/"
done

echo "imported libzint $ZINT_VERSION into $here/zint"
