<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Translation

Spork Imposer reads all texts of the interface, the command line and the service from Fluent files
in `resources/i18n/<lang>/*.ftl`. German (`de`) is the base language, English (`en`) ships
complete with every release. Other languages come from the community.

## Files

| File | Texts |
|---|---|
| `app.ftl` | The preview viewer |
| `canvas.ftl` | The canvas: view modes, overlays, tools |
| `commands.ftl` | Commands, menus and shortcuts |
| `cutdata.ftl` | Cut data exports |
| `expr.ftl` | Errors in expressions, text templates and page ranges |
| `gallery.ftl` | The component gallery |
| `hotfolder.ftl` | The hotfolder service and its tray program |
| `inspector.ftl` | The inspector |
| `issues.ftl` | Findings of the checks |
| `library.ftl` | Names of the built-in library assets and templates |
| `panels.ftl` | The panels |
| `report.ftl` | The job report |
| `session.ftl` | Session messages and history entries |
| `settings.ftl` | The settings page |
| `suggest.ftl` | Imposition suggestions |
| `ui.ftl` | Shell, dialogs, onboarding |

A message id is the same in every language. Variables (`{ $name }`) and attributes (`.tooltip`)
stay as they are in German; only the text around them is translated.

### Names of built-in library assets

The built-in assets in `resources/library` keep their German `name` in the file. `library.ftl`
has one message per asset: `library-` and the asset id, with every character a Fluent id cannot
hold (such as `.`) replaced by `-`. `mark.bleed` becomes `library-mark-bleed`,
`press.digital-33x48.3` becomes `library-press-digital-33x48-3`.

The app and the command line show the message of the current language for built-in assets. A
language without the message shows the name from the file. Assets in team and user folders keep
the names they were given, and so do marks once they are copied into a job. The JSON output of
the command line keeps the name from the file.

When a built-in asset is added, renamed or removed, change `library.ftl` in every language. The
German message must equal the name in the file.

## Checks

The tests of `spork-i18n` and `spork-library` run in CI and fail when:

- a message or variable exists in one language and not in another;
- a message has different attributes in two languages;
- a message has no value and no attributes;
- an English text equals its German one, unless every word outside `{ }` is on the list of words
  that are the same in both languages (`SAME_IN_BOTH` in `crates/spork-i18n/src/lib.rs`: names,
  units, codes and technical terms);
- a built-in asset or template has no name in a language, its German name differs from the
  file, or `library.ftl` names an asset that does not exist.

Run them locally:

```bash
cargo nextest run -p spork-i18n -p spork-library
```

A word that is rightly the same in English and German goes on the list in the same change.

## Weblate

Translations from the community go through Hosted Weblate, which is free for libre projects.

- **Components:** one component per `.ftl` file, with the file format "Fluent", the file mask
  `resources/i18n/*/<file>.ftl` and the base file `resources/i18n/de/<file>.ftl`.
- **Base language:** German. English is translated in the repository by the maintainers, like
  German, and Weblate shows it as a further language.
- **Workflow:** Weblate commits to its own branch and opens one pull request per batch against
  `main`. The checks above run on it like on any other pull request. A maintainer reviews and
  merges it.
- **New languages:** a new language folder `resources/i18n/<lang>/` comes from Weblate with the
  first batch. The language ships in a release once its interface and messages are 90 %
  translated and reviewed. The maintainers then add it to `Lang` in `crates/spork-i18n` and to
  the file list there; until then it stays in the repository and is not offered in the settings.
- **Setup:** creating the Weblate project and connecting it to the repository needs the
  project owner's account. It is done once, before the first community language.

## Style

- Texts address the user directly and stay short. Terms follow the glossary
  (`docs/plan/12-risiken-glossar.md` section 12.3).
- English uses British spelling, as the existing files do (colour, centre).
- Units and codes (mm, pt, CMYK, PDF/X-4) are not translated.
