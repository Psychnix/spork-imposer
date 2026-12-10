Spork Imposer – CI test package
===============================

This package is built after every merge to main and, on request (label
"package" on the pull request), for a pull request, so that the current state
can be tried out. It is not a release: file formats, commands and the user
interface still change.


Programs
--------
spork                The command line with everything that works so far:
                     analyse, impose, check, export JDF/XJDF/CIP3, cut data,
                     proofs and job reports ("spork --help").
spork-app            The viewer with the real engine: open a PDF, choose a
                     template, look at the imposed sheets, export the PDF.
                     A plain window without the final design.
spork-prototype      The design prototype: the planned user interface with
                     fixed example data. It does not read or write files.
spike-egui           The toolkit benchmark of milestone 1 (PRUEFLISTE.md).
spork-render-worker  Helper program for previews, started by spork and
                     spork-app.
pdfium (library)     PDF rendering for the helper program.

Keep all files in one folder: spork-app and spork find the helper program,
PDFium and each other next to themselves.

Also included: book-1024.pdf (test PDF), PRUEFLISTE.md (checklist of the
toolkit benchmark, German), DRITTSOFTWARE-<program>.html (the Rust libraries
in each program) and lizenzen/ (license texts).


Try it
------
  spork-app book-1024.pdf
  spork-app --lang en book-1024.pdf
  spork template list
  spork info book-1024.pdf
  spork impose --template template.booklet-saddle book-1024.pdf -o booklet.pdf
  spork --lang en --help

On Windows add .exe, on macOS and Linux start with ./ in front of the name.
"spork-app --check book-1024.pdf" runs the whole viewer pipeline without a
window and prints one line per step.

Windows: the programs are not signed. SmartScreen asks on the first start
("More info" → "Run anyway").
macOS: not signed either. Run once in the unpacked folder:
  xattr -dr com.apple.quarantine .
The programs need macOS 13 or later.
Linux: the minimum glibc version is in the CI summary under
"Systemvoraussetzungen linux-x64".


Linux AppImage
--------------
Without arguments the AppImage starts the design prototype. A program name as
the first argument starts that program instead:
  ./Spork-Imposer-Test-*.AppImage spork-app
  ./Spork-Imposer-Test-*.AppImage spork-app --check /path/to/file.pdf
  ./Spork-Imposer-Test-*.AppImage spork --help
  ./Spork-Imposer-Test-*.AppImage spike-egui
If FUSE is missing, put --appimage-extract-and-run before the program name.
This file and the license texts are inside the AppImage under
usr/share/doc/spork-imposer/.


License
-------
Spork Imposer is licensed under the GNU General Public License, version 3 or
later (lizenzen/spork-imposer-GPL-3.0.txt). The included libraries and fonts
are under their own licenses (DRITTSOFTWARE-*.html and lizenzen/).
