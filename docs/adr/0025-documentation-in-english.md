# ADR-0025: Documentation in English, user interface in German and English

## Status
Accepted

## Date
2026-12-10

## Context
Until now, plan, specs, ADRs and status were written in German; code, identifiers and commit messages in English (plan 0.2, row "Sprache"). The repository is public and the project addresses users and contributors beyond German-speaking countries, who cannot read most of the documentation.

On 2026-12-10 the project owner decided: documentation is written in English from now on. The software stays German for now, but English must be a complete language pack that a user can switch to; missing English texts may be added step by step.

State at the time of the decision:
- Fluent messages (`resources/i18n/de`, `resources/i18n/en`) exist in both languages; a test keeps their messages and variables in step (`languages_have_the_same_messages_and_variables`).
- The CLI has `--lang de|en`; the app setting `language` (system language, Deutsch, English) and live switching are specified (`docs/specs/ui/shell.md` 11, `docs/specs/session-rpc.md` 10).
- English is missing for the names of the built-in library assets (presets, marks, templates), for a few hard-coded texts (for example the start error of the viewer in `app/`), and for many labels in the UI specs, which give the German label and only sometimes the English one.
- About 110,000 words of plan and specs are German.

## Decision
1. **Documentation is English.** This applies at once to `README.md`, `SECURITY.md`, `CLAUDE.md`, `docs/STATUS.md`, the ADR index and the ADR template, and to every new document: ADRs, specs, user and developer documentation. Pull request and issue texts are English as well.
2. **Existing German documents are translated step by step**, always one whole file at a time, so that no file mixes two languages. Until a file is translated, small edits follow the language of the file. A file is translated when a milestone revises it substantially, or earlier on request. Order:
   1. user-facing documents (the user manual is written in English first; German follows in M13);
   2. the specs of the milestone about to start, before that milestone begins;
   3. plan chapters and the remaining ADRs.
   Specs under review at a hold point are not translated during that review. The status archive (`docs/status-archive/`) stays German as a historical record.
3. **Translation is mechanical work** for Sonnet subagents. Terms follow the glossary (plan 12.3, German and English). Opus checks every translated spec and plan chapter against the original: the meaning must not change. File names stay as they are, so links do not break.
4. **User interface:** German stays the reference language: texts are written in German first. English is a complete, switchable language pack: setting `language` in the app, `--lang` in the CLI, the default follows the system language (`session-rpc.md` 10).
   - Every new user-visible text gets its German and English wording in the same change (Definition of Done 9.6); the Fluent parity test enforces this for message files.
   - Known English gaps are closed step by step: a milestone that works on an area closes the gaps there. Open gaps are listed in `docs/STATUS.md` under "Later".
   - Where a UI spec gives only the German label, the English text follows the glossary; a missing term goes into the glossary first.
   - M13 keeps its goal of 100 % German and English keys, checked in CI.
5. Code, identifiers, comments and commit messages stay English, as before.

## Consequences
- The front door of the project (README, security policy, contributor instructions, status) is readable for an international audience.
- During the transition the documentation is in two languages; searches may need both. The glossary maps the terms.
- Translating the plan and the specs costs Sonnet tokens and an Opus check per file; the risk of a changed meaning is covered by that check.
- The UI implementation in Block B has to produce English texts alongside the German ones even where the specs name only the German label.

## Alternatives/Fallback
- **Translate everything at once:** rejected. It would interrupt the review at hold point 3, and loading the whole plan into one context is against the project rules.
- **Keep German documentation:** rejected by the project owner.
- **Bilingual documents:** rejected; every change would have to be made twice.

## References
- [ADR-0008](0008-i18n-fluent.md) (Fluent)
- [00-index.md](../plan/00-index.md) 0.2 (decisions)
- [09-qualitaet-ci-release.md](../plan/09-qualitaet-ci-release.md) 9.6 (Definition of Done)
- [10-meilensteine.md](../plan/10-meilensteine.md) M13 (translation, 100 % keys)
- [12-risiken-glossar.md](../plan/12-risiken-glossar.md) 12.3 (glossary)
