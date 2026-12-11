<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Checklist for real computers

For the project owner (Windows 10) and Mac testers. The CI computers have no graphics card, no screen reader and no input method, so the values and behaviour below can only be checked by hand. The checklist takes over from the toolkit checklist of milestone 1; the toolkit spike it was written for is gone (ADR-0013). Steps 1 to 15 are about `spork-app`, steps 16 to 19 about `spork-prototype`.

## Preparation
1. Download the package for your system from the CI run of the pull request (page "Checks" → "Package" → "Artifacts"; the Package workflow runs after every merge to main and for pull requests with the label `package`): `spork-test-windows-x64`, `spork-test-macos-arm64` (Apple silicon M1 to M4), `spork-test-macos-x64` (Intel Macs) or `spork-test-linux-x64`. On macOS and Linux the folder holds a `.tar.gz` file that you unpack once more (double click or `tar -xzf spork-test-….tar.gz`); only then the programs stay executable. The folder holds the command line `spork`, the application `spork-app`, the design prototype `spork-prototype`, the render worker, PDFium, `book-1024.pdf`, `README.txt` (what each program does), this checklist as `CHECKLIST.md` and the license texts in `lizenzen/`. Packages stay available for 30 days.
   **Linux, easier:** download the artifact `spork-test-linux-x64-appimage`, unpack it and make `Spork-Imposer-Test-<commit>-x86_64.AppImage` executable (`chmod +x`). Without arguments (also by double click) it starts the design prototype; `./Spork-Imposer-Test-*.AppImage spork-app` starts the application. If FUSE is missing, put `--appimage-extract-and-run` before the program name.
2. **Windows:** the programs are not signed. SmartScreen warns: "More info" → "Run anyway".
3. **macOS:** not signed either. Run `xattr -dr com.apple.quarantine .` once in the unpacked folder, then start by double click or `./spork-app`. The programs need macOS 13 or later.

## The application (`spork-app`)
| No. | Step | Expectation | Note |
|---|---|---|---|
| 1 | Start `spork-app book-1024.pdf` | The window opens with the title bar, the rows and the docks | How long until the first picture? |
| 2 | Keyboard only: `Tab` through all controls; `F6` and `Shift+F6` cycle the areas; the menu opens with `Alt` or `F10` (Windows, Linux) | Every control is reachable, the focus is always visible, no focus trap | What is not reachable |
| 3 | `Ctrl+K` (macOS `⌘K`), type a command, `Enter` | The command palette opens, finds the command and runs it, `Esc` gives the focus back | – |
| 4 | Settings (`Ctrl+,` or File → Settings): switch the look, the scale (100, 150, 200 %) and the language | Everything gets larger and stays sharp, text is not cut off | Clipped text, blur |
| 5 | Change the system scale (Windows: display 150 % or 200 %; Mac: a Retina monitor or "Scaled") and restart | Text is sharp, the layout is tidy | Anything odd |
| 6 | Move a panel to another dock, close the application, start it again | The same arrangement comes back | – |
| 7 | Window → New window; drag a document tab to the second monitor if there is one | The second window follows the first | Delay, errors |
| 8 | macOS only: look at the menu bar of the system, then use it: File → Open recent, View → Theme, Window → a workspace; switch the language in the settings; type in a field of the settings and press `⌘C`, `⌘V`, `⌘Z` | The window has no title row of its own. The application menu "Spork Imposer" comes first (About, Settings `⌘,`, Services, Hide, Hide Others, Show All, Quit `⌘Q`), then File to Help; Window lists the open windows. Entries that cannot run are greyed out, check marks follow the state of the job (none is left behind when a command fails), the texts change with the language at once. Shortcuts show only for Settings and Quit; every other key still works through the keymap of the shell, and in a text field `⌘C`, `⌘V` and `⌘Z` act on the text | Anything missing or doubled, a key the menu takes from a field |

## Screen reader
- **Windows:** Narrator with `Ctrl+Win+Enter`; NVDA as well if you have it.
- **macOS:** VoiceOver with `⌘F5`.
- **Linux:** Orca.

| No. | Step | Expectation |
|---|---|---|
| 9 | `Tab` and the reading keys through the window | Names of the areas, buttons and tabs are read; the window buttons have names |
| 10 | Focus a field of the settings page | The name of the field and its value are read, for example "Unit, mm" |
| 11 | Cause a message under a field (a value that does not parse) | The message is read or can be reached from the field |
| 12 | The list of workspaces on the settings page with the arrow keys | Each entry is read with its name; the buttons of a row say which workspace they belong to |

## Text entry
In the search field of the command palette and in a field of the settings page:

| No. | Step | Expectation |
|---|---|---|
| 13 | Dead keys (German keyboard): `´` then `e`, `^` then `a`, `^` then the space bar | "é", "â", "^" |
| 14 | Input method (IME), for example Japanese: `nihon` → convert → confirm | The candidate text shows at the cursor; after confirming the field holds "日本" |
| 15 | Copy and paste (`Ctrl+C`, `Ctrl+V`; macOS `⌘C`, `⌘V`) | Works |

## The design prototype (`spork-prototype`)
A clickable dummy with fixed example data and nothing behind it (spec `docs/specs/design-prototyp.md`). It shows how the interface is meant to look and feel.

| No. | Step | What to look for |
|---|---|---|
| 16 | Click through the workspaces Start, Pages, Impose and Output, switch the look in the command palette | Layout, legibility, colours, spacing |
| 17 | In Impose click a slot; then set the "Spine gap" in the inspector to `10mm + 2pt` | Whether the origin symbols are clear (hold the mouse over them); undo with `Ctrl+Z` (macOS `⌘Z`) |
| 18 | `Ctrl+K`, "Spine gap" | Jump to the field in the inspector |
| 19 | `F6` and `Shift+F6` | The focus moves through the areas |

Here your impression counts: what is unclear, what is missing, what would you arrange differently?

## Report back
Please report per system: every deviation from steps 1 to 19 with its number, and the system with version and graphics card, for example "Windows 10 22H2, Intel UHD 620, 2 monitors 100 %/150 %".
