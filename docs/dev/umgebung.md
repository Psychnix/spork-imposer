# Entwicklungsumgebung

> Stand 2026-12-06 (M1). Was wo gebaut und getestet wird, und wie die Cloud-Umgebung eingerichtet ist.

## Werkzeuge
- **Rust:** Version fest in `rust-toolchain.toml` (1.100.1, mit clippy und rustfmt). `rustup` installiert sie beim ersten `cargo`-Aufruf im Repo.
- **C/C++-Compiler:** GCC oder Clang (Linux, macOS), MSVC (Windows). CMake ist nicht nötig: qpdf, zlib, libjpeg und libzint baut die `cc`-Crate aus den Quellen im Repo (ADR-0018).
- **Testwerkzeuge:** `cargo-nextest`, `cargo-deny`; `qpdf` als Kommandozeilenwerkzeug nur zum Prüfen von Ausgaben (`qpdf --check`), nie gelinkt.
- **PDFium:** `cargo xtask fetch-pdfium` lädt die fest gewählte Version der vorgebauten PDFium-Binaries (`spork_render::pdfium::RELEASE`), prüft die SHA-256-Summe und entpackt sie nach `vendor/pdfium/<plattform>/` (nicht im Git). Ohne PDFium überspringen die Tests des Render-Workers sich mit einer Meldung; ist `SPORK_REQUIRE_PDFIUM` gesetzt (so in der CI), schlagen sie fehl.
- **Fixtures:** `cargo xtask gen-fixtures` erzeugt die Test-PDFs mit QR-Codes nach `fixtures/generated/` (nicht im Git, `fixtures/README.md`). Das QR-Orakel braucht sie und PDFium. Ohne sie überspringt es sich mit einer Meldung; ist `SPORK_REQUIRE_FIXTURES` gesetzt (so in der CI), schlägt es fehl.
- **Mindestversionen:** `.cargo/config.toml` setzt `MACOSX_DEPLOYMENT_TARGET=13.0`; Windows baut für `x86_64-pc-windows-msvc` (1.5).

## Cloud-Umgebung „Spork Imposer“
- **Netz:** eingeschränkt. Erreichbar sind die Standardliste der Paketmanager (crates.io, rustup, Ubuntu-Spiegel, GitHub einschließlich Release-Downloads) und zusätzlich `www.ijg.org` (Quellen von libjpeg). Alles andere ist gesperrt. Git und `gh api` laufen über einen eigenen GitHub-Proxy.
- **Variablen:** keine.
- **Setup-Skript** (läuft als root, bevor Claude startet):
  - Systempakete für die Toolkit-Kandidaten: X11/Wayland, xkbcommon, Fontconfig, Mesa (OpenGL, EGL, Vulkan über lavapipe), dazu `xvfb` für Oberflächentests und `qpdf`.
  - Rust-Toolchain aus `rust-toolchain.toml`.
  - `cargo-nextest` und `cargo-deny` als fest gepinnte Release-Binaries mit SHA-256-Prüfung.
  - eine persönliche Regel des Projektinhabers in `~/.claude/CLAUDE.md`.
- Das Skript ändert man in den Einstellungen der Umgebung. Neue Systempakete gehören dorthin, nicht in eine Hook-Datei im Repo.

## Was wo getestet wird
| Was | Cloud-Umgebung (Linux) | CI bei jedem PR | Rechner von Projektinhaber und Mac-Tester |
|---|---|---|---|
| Build, Unit- und Property-Tests | ja | Linux, Windows, macOS | – |
| `qpdf`-Build ohne CMake | ja | Linux, Windows (MSVC), macOS | – |
| Oberflächentests (headless, Bild-Snapshots) | ja, unter `xvfb` mit Mesa | alle drei, soweit die Runner es zulassen | – |
| Bildrate, Zeit bis zum ersten Bild | nur Software-Rendering, Untergrenze | nur Untergrenze (keine GPU) | **echte Werte**: Windows 10 beim Projektinhaber, macOS beim Mac-Tester |
| Screenreader (Narrator/NVDA, VoiceOver, Orca), IME, HiDPI | nein (kein Desktop) | nur Abfragen über den Bedienhilfen-Baum | **ja**, von Hand |
| Windows 10, Gatekeeper, Installation | nein | nein (Windows Server, Apple Silicon) | **ja** |

## Häufige Befehle
```bash
cargo build --workspace
cargo xtask fetch-pdfium
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo xtask check-deps
cargo xtask check-headers
```

Messungen (Start der Worker, Thumbnails der 1.024-Seiten-Fixture) laufen nur auf Aufruf und in der CI, die sie in die Zusammenfassung des Laufs schreibt:
```bash
cargo xtask gen-fixtures --only book-1024
cargo nextest run -p spork-cli -p spork-render-worker --run-ignored only -E 'test(/^measure_/)' --no-capture
```

Der Canvas-Benchmark (Pan, Zoom, Bildlauf der Übersicht, `dispatch` bis Bild; 64 Nutzen, 200 Marken) ist ein eigenes Programm und prüft seine Budgets selbst; ein Wert über dem Budget beendet es mit Fehler:
```bash
cargo bench -p spork-app --bench canvas --profile measure
```

Der Beispielsatz für Abnahmepunkt 2 entsteht nur auf Aufruf. Er enthält ein ausgeschossenes PDF je Funktion von M5, eine `LIESMICH.md` mit Prüfhinweisen und liegt danach in `target/tmp/beispiele-m5/`:
```bash
cargo xtask gen-fixtures
cargo test -p spork-cli --test examples -- --ignored
```

Lange Läufe für den Nightly-Lauf heißen `nightly_…`, zum Beispiel der Speichertest mit 100.000 Datensätzen (Spec VDP, Anforderung 7, nur Linux):
```bash
cargo nextest run -p spork-cli --cargo-profile measure --run-ignored only -E 'test(/^nightly_/)' --no-capture
```
