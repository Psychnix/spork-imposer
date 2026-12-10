#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copies every license text a package of Spork Imposer programs needs into <out-dir>/lizenzen:
# our license, PDFium, the native libraries built into spork (ADR-0018) and the embedded fonts.
# Used by the preview release (packaging/cli/assemble.sh) and the CI test package, so both
# list the same files.
#
# Usage: licenses.sh <out-dir> <pdfium-dir>
#   <pdfium-dir>  vendor/pdfium/<platform> from `cargo xtask fetch-pdfium`
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <out-dir> <pdfium-dir>" >&2
  exit 2
fi
out=$1/lizenzen
pdfium=$2
root=$(cd "$(dirname "$0")/.." && pwd)

mkdir -p "$out/pdfium" "$out/schriften" "$out/bibliotheken"

cp "$root/LICENSE" "$out/spork-imposer-GPL-3.0.txt"

# PDFium (separate library next to the render worker).
cp "$pdfium/LICENSE" "$pdfium/VERSION" "$out/pdfium/"
if [ -d "$pdfium/licenses" ]; then
  cp -r "$pdfium/licenses" "$out/pdfium/"
fi

# Native libraries built into spork (ADR-0018) and the barcode library.
vendor="$root/crates/spork-qpdf/vendor"
cp "$vendor/qpdf/LICENSE.txt" "$out/bibliotheken/qpdf-LICENSE.txt"
cp "$vendor/qpdf/NOTICE.md" "$out/bibliotheken/qpdf-NOTICE.md"
cp "$vendor/zlib/LICENSE" "$out/bibliotheken/zlib-LICENSE.txt"
cp "$vendor/libjpeg/README" "$out/bibliotheken/libjpeg-README.txt"
cp "$root/crates/spork-barcode/vendor/zint/LICENSE" "$out/bibliotheken/zint-LICENSE.txt"

# Fonts embedded in the programs (marks, cut plans, reports, user interface).
fonts="$root/resources/fonts"
cp "$fonts/inter/LICENSE.txt" "$out/schriften/Inter-OFL.txt"
cp "$fonts/jetbrains-mono/OFL.txt" "$out/schriften/JetBrainsMono-OFL.txt"
cp "$fonts/noto-sans-arabic/OFL.txt" "$out/schriften/NotoSansArabic-OFL.txt"
cp "$fonts/noto-sans-hebrew/OFL.txt" "$out/schriften/NotoSansHebrew-OFL.txt"
