# AGENTS.md

## Constraints

- `wmf-core` and `wmf-wasm` are `#![no_std]`; never introduce `std`
  dependencies.
- All in-code text (comments, log messages, error messages) must be English.
- When adding new WMF terms, add them to the `words` list in
  `.vscode/cspell.json` so cSpell accepts them.

## Build & Test

- Day-to-day checks: `make test`, `make lint`, `make fmt`
- Full suite before a PR: `make ci-suite`
- `make compare samples="<dir>..."` converts real WMF files with `master` and
  the working tree and reports how the SVGs differ; run it for every change
  that can affect the output (see `scripts/compare/README.md`)
- See `README.md` for the development requirements
- Integration tests live in `core/tests/` with `core/tests/mod.rs` as the
  entry point.
- `wasm/tests/` holds browser tests that are compiled only for `wasm32`, so
  `make test` does not run them.

## Releases

- Main branch: `master` (direct pushes are forbidden; changes land via PR)
- Merging a version bump to `master` triggers a release. Read "Releasing" in
  `README.md` before changing the version.
