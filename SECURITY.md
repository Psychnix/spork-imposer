# Security policy

## Reporting a vulnerability
Please do **not** report vulnerabilities in public issues, discussions or pull requests.

Report them privately on GitHub: tab **Security** → **Report a vulnerability**, or directly at <https://github.com/Psychnix/spork-imposer/security/advisories/new>. Only the project maintainers can see the report.

Helpful details:
- the affected component (desktop app, command line, hotfolder service, worker) and the version or commit;
- the operating system;
- steps to reproduce, with a sample file if needed. Please send only files you may share, and no real customer data;
- the impact, as far as known.

## What matters most
Spork Imposer reads PDF, image and job files from others and runs unattended as a hotfolder service. Of particular interest are:
- memory errors or code execution when reading crafted files;
- reading or writing outside the configured folders;
- network access nobody configured, and credentials or personal data in logs and diagnostic packages.

Please also report vulnerabilities in bundled libraries (for example PDFium, qpdf, zlib, libjpeg, libzint) to the respective project. What matters here is the version we ship.

## Process
- Spork Imposer is currently maintained by one person. Receipt is confirmed as soon as possible.
- The vulnerability is discussed and fixed in the private advisory, which is then published. On request, you are credited there as the reporter.

## Supported versions
There is no release yet. Until then, only the current state of `main` is fixed. From the first release on, this section lists which versions receive fixes.
