#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Imports the vendored C/C++ sources of spork-qpdf from upstream release archives (ADR-0018).
# Usage: import.sh <qpdf-X.tar.gz> <zlib-X.tar.gz> <jpegsrc.vX.tar.gz>
# Checks each archive against the SHA-256 below, then copies only the files the build needs.
# After an update: adjust versions and hashes here, rerun, compare the source lists in
# build.rs with qpdf's libqpdf/CMakeLists.txt and the config headers in ../config with
# qpdf-config.h.in, and update README.md.
set -euo pipefail

QPDF_VERSION=12.4.2
QPDF_SHA256=8a58af5b6141319287c1883bec8bd1bd545b7567b7fc5e6ce5d25a1c85f36397
ZLIB_VERSION=1.3.2
ZLIB_SHA256=bb329a0a2cd0274d05519d61c667c062e06990d72e125ee2dfa8de64f0119d16
JPEG_VERSION=9f
JPEG_SHA256=04705c110cb2469caa79fb71fba3d7bf834914706e9641a4589485c1f832565b

[ $# -eq 3 ] || { echo "usage: $0 <qpdf.tar.gz> <zlib.tar.gz> <jpegsrc.tar.gz>" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)

check() { echo "$2  $1" | sha256sum -c - >/dev/null || { echo "checksum mismatch: $1" >&2; exit 1; }; }
check "$1" "$QPDF_SHA256"
check "$2" "$ZLIB_SHA256"
check "$3" "$JPEG_SHA256"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tar xzf "$1" -C "$tmp"
tar xzf "$2" -C "$tmp"
tar xzf "$3" -C "$tmp"
q="$tmp/qpdf-$QPDF_VERSION"
z="$tmp/zlib-$ZLIB_VERSION"
j="$tmp/jpeg-$JPEG_VERSION"

rm -rf "$here/qpdf" "$here/zlib" "$here/libjpeg"

# qpdf: public and private headers, library sources, license files, CMake list for reference.
mkdir -p "$here/qpdf/include" "$here/qpdf/libqpdf"
cp -R "$q/include/qpdf" "$here/qpdf/include/"
cp -R "$q/libqpdf/qpdf" "$q/libqpdf/sph" "$here/qpdf/libqpdf/"
cp "$q"/libqpdf/*.cc "$q"/libqpdf/*.c "$q/libqpdf/CMakeLists.txt" "$here/qpdf/libqpdf/"
rm -f "$here/qpdf/libqpdf/QPDFCrypto_openssl.cc" "$here/qpdf/libqpdf/QPDFCrypto_gnutls.cc"
cp "$q/LICENSE.txt" "$q/NOTICE.md" "$here/qpdf/"

# zlib: library sources and headers (the gz* file API is not compiled).
mkdir -p "$here/zlib"
for f in adler32 compress crc32 deflate infback inffast inflate inftrees trees uncompr zutil; do
  cp "$z/$f.c" "$here/zlib/"
done
cp "$z"/*.h "$z/LICENSE" "$z/README" "$here/zlib/"

# libjpeg (IJG): library sources (LIBSOURCES + jmemnobs) and headers; README holds the license.
mkdir -p "$here/libjpeg"
for f in jaricom jcapimin jcapistd jcarith jccoefct jccolor jcdctmgr jchuff jcinit jcmainct \
         jcmarker jcmaster jcomapi jcparam jcprepct jcsample jctrans jdapimin jdapistd jdarith \
         jdatadst jdatasrc jdcoefct jdcolor jddctmgr jdhuff jdinput jdmainct jdmarker jdmaster \
         jdmerge jdpostct jdsample jdtrans jerror jfdctflt jfdctfst jfdctint jidctflt jidctfst \
         jidctint jquant1 jquant2 jutils jmemmgr jmemnobs; do
  cp "$j/$f.c" "$here/libjpeg/"
done
for f in jerror jmorecfg jpeglib jdct jinclude jmemsys jpegint jversion; do
  cp "$j/$f.h" "$here/libjpeg/"
done
cp "$j/README" "$here/libjpeg/"

echo "imported qpdf $QPDF_VERSION, zlib $ZLIB_VERSION, libjpeg $JPEG_VERSION into $here"
