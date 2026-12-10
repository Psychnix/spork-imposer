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

mkdir -p "$out"

# Programs: the render worker and PDFium lie next to spork (ADR-0005, ADR-0014).
cp "$bin/spork$exe" "$bin/spork-render-worker$exe" "$out/"
cp "$pdfium/$lib" "$out/"

# Notes for testers and the notices of the Rust crates.
cp "$root/packaging/cli/LIESMICH.txt" "$out/"
test -f "$notices/DRITTSOFTWARE.html"
cp "$notices"/DRITTSOFTWARE*.html "$out/"

# License texts: ours, PDFium, the native libraries and the fonts.
"$root/packaging/licenses.sh" "$out" "$pdfium"

ls -lR "$out"
