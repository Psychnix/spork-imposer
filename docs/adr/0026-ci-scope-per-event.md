# ADR-0026: CI scope per event

## Status
Accepted

## Date
2026-12-10

## Context
A full CI run costs about 102 job minutes (measured on the run after the merge of PR #8: test package 53, build and tests on four systems 42, lint, notices and byte comparison 7). Every push to a pull request repeats it; M7a alone had six. The repository is public, so GitHub-hosted standard runners should not count against a quota (plan 9.5), but the project owner wants the project to stay well inside its Actions quota anyway and asked for fewer full runs on 2026-12-10.

His first idea was to run the pipeline only on every second pull request. That does not work here: the ruleset "Protect Main" requires six checks (lint, tests on Ubuntu, Windows, macOS and CachyOS, byte comparison), so a pull request without them cannot be merged, and if they were skipped by a condition the pull request could be merged untested. An error would also show up one pull request late and be blamed on the wrong one. The cost also depends on the number of pushes, not of pull requests.

## Decision
1. **The test package is built by its own workflow `package.yml`**, not by `ci.yml`: after every merge to `main`, on a pull request that carries the label `package`, and by hand (`workflow_dispatch`). The jobs `notices` and `spike` move there unchanged. They are not required checks. This saves 57 of 102 minutes per push (53 for the packages, 4 for the notices).
2. **Pull requests that only change documentation skip building and testing.** A job `changes` in `ci.yml` lists the files of the pull request; if all of them are under `docs/`, Markdown files in the repository root or license files, the build and test steps are skipped. For the test matrix the skip is done per step, not per job: a skipped matrix job reports under its unexpanded name and the required checks `Test (…)` would stay pending. Jobs with a fixed name (`Test (cachyos)`, the byte comparison) are skipped as a whole and count as passed. Lint always runs. In any doubt (no pull request, API error, empty list) everything runs.
3. **Only runs on `main` write the Rust build cache** (`save-if` of `Swatinem/rust-cache`), so that pull request branches do not push the cache of `main` out of the repository's cache quota. Pull request runs still read it.
4. **Working rule:** review findings are collected and fixed together, checked locally, and pushed once per round (`CLAUDE.md`).

## Consequences
- A typical code push costs about 45 instead of 102 job minutes; documentation-only pushes cost almost nothing.
- Tests on Windows and macOS stay on every code pull request. The new Windows start path of the shell is only compiled by the CI so far, and a failure should show before the merge.
- Testers get the package of a pull request only after the label `package` is set (or `gh workflow run package.yml --ref <branch>`); every merge to `main` produces one without asking. While the label is set, every push to the pull request builds the package again.
- The first pull requests after this change show whether the skip of documentation-only pull requests reports all required checks as expected; if not, the checks stay pending and the pull request needs a code change or the fallback below.

## Alternatives/Fallback
- Every second pull request: rejected, see context.
- Windows and macOS tests only on `main` or nightly: rejected for now. It would also need a changed ruleset.
- One aggregate check as the only required check (job with `if: always()` that needs all others): would allow skipping whole jobs. It needs a ruleset change by the owner and stays the fallback if the per-step skip causes trouble.
- Fallback for the whole decision: put `notices` and `spike` back into `ci.yml` and remove the `changes` job.

## References
- [Plan 9.5 CI](../plan/09-qualitaet-ci-release.md)
- `.github/workflows/ci.yml`, `.github/workflows/package.yml`
