#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Assembles the command-line package of a preview release (plan 9.7 and 10.7): the programs,
# PDFium, the notes for testers and every license text the package needs.
#
# Usage: assemble.sh <out-dir> <bin-dir> <pdfium-dir> <pdfium-lib> <notices-dir> [<exe-suffix>]
#   <bin-dir>     folder with spork and spork-render-worker (release build)
#   <pdfium-dir>  vendor/pdfium/<platform> from `cargo xtask fetch-pdfium`
#   <pdfium-lib>  library path inside <pdfium-dir>, e.g. lib/libpdfium.so
#   <notices-dir> third-party notices of the Rust crates from cargo-about: DRITTSOFTWARE.html
#                 (spork) and, if it differs, DRITTSOFTWARE-render-worker.html
set -euo pipefail

if [ $# -lt 5 ]; then
  echo "usage: $0 <out-dir> <bin-dir> <pdfium-dir> <pdfium-lib> <notices-dir> [<exe-suffix>]" >&2
  exit 2
fi
out=$1
bin=$2
pdfium=$3
lib=$4
notices=$5
exe=${6:-}
root=$(cd "$(dirname "$0")/../.." && pwd)

mkdir -p "$out/lizenzen/pdfium" "$out/lizenzen/schriften" "$out/lizenzen/bibliotheken"

# Programs: the render worker and PDFium lie next to spork (ADR-0005, ADR-0014).
cp "$bin/spork$exe" "$bin/spork-render-worker$exe" "$out/"
cp "$pdfium/$lib" "$out/"

# Notes for testers, our license, the notices of the Rust crates.
cp "$root/packaging/cli/LIESMICH.txt" "$out/"
cp "$root/LICENSE" "$out/lizenzen/spork-imposer-GPL-3.0.txt"
test -f "$notices/DRITTSOFTWARE.html"
cp "$notices"/DRITTSOFTWARE*.html "$out/"

# PDFium (separate library next to the worker).
cp "$pdfium/LICENSE" "$pdfium/VERSION" "$out/lizenzen/pdfium/"
if [ -d "$pdfium/licenses" ]; then
  cp -r "$pdfium/licenses" "$out/lizenzen/pdfium/"
fi

# Native libraries built into spork (ADR-0018) and the barcode library.
vendor="$root/crates/spork-qpdf/vendor"
cp "$vendor/qpdf/LICENSE.txt" "$out/lizenzen/bibliotheken/qpdf-LICENSE.txt"
cp "$vendor/qpdf/NOTICE.md" "$out/lizenzen/bibliotheken/qpdf-NOTICE.md"
cp "$vendor/zlib/LICENSE" "$out/lizenzen/bibliotheken/zlib-LICENSE.txt"
cp "$vendor/libjpeg/README" "$out/lizenzen/bibliotheken/libjpeg-README.txt"
cp "$root/crates/spork-barcode/vendor/zint/LICENSE" "$out/lizenzen/bibliotheken/zint-LICENSE.txt"

# Fonts embedded in spork for marks, cut plans and reports.
fonts="$root/resources/fonts"
cp "$fonts/inter/LICENSE.txt" "$out/lizenzen/schriften/Inter-OFL.txt"
cp "$fonts/jetbrains-mono/OFL.txt" "$out/lizenzen/schriften/JetBrainsMono-OFL.txt"
cp "$fonts/noto-sans-arabic/OFL.txt" "$out/lizenzen/schriften/NotoSansArabic-OFL.txt"
cp "$fonts/noto-sans-hebrew/OFL.txt" "$out/lizenzen/schriften/NotoSansHebrew-OFL.txt"

ls -lR "$out"
