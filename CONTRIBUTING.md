# Contributing to mikui

This file lists the rules a pull request is reviewed against. The reasons
behind the design live in the [architecture decision records](docs/architecture/README.md);
read the index first, and use the terms of
[ADR 0018](docs/architecture/0018-vocabulary-and-layers.md) (element,
headless, component, tree component, renderer-owned component, renderer,
backend) in code, documents and pull requests. CI cost and GPU validation
notes: [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md).

## Rules

1. **Tests sit where their access level says.**
   A test that needs private access goes beside the code, in a sibling file of
   the module (`mod tests;` in the module, or `#[path = "..._tests.rs"]`), not
   in an inline `mod tests { ... }` block that grows the source file. A test
   that uses only the public API goes in the crate's `tests/` folder. Browser
   tests for the Web renderer go in `crates/web/tests/`; they run with
   `wasm-pack test --headless --chrome crates/web` and in the
   `wasm32-browser-tests` CI job. This is the convention for new tests; much of
   the existing code still uses inline blocks, and it moves to sibling files
   as those files are touched (in a move-only pull request, see rule 2).

2. **A pull request either moves code or changes it, not both.**
   A move (a rename, a split, a file relocation) keeps behaviour identical and
   is reviewed as a move. A behaviour change does not also move code. A
   reviewer cannot see a change hidden inside a move, so mixing the two makes
   both unreviewable. If a change needs a move first, send the move first.

3. **A component enters as a tree component.**
   It lowers into the shared tree: its headless state and named parts live in
   `mikui-core`, and its recipe in `mikui-style` once recipes exist. The three
   renderers then get it without knowing it by name. It does not enter as a
   renderer-owned component. See
   [ADR 0018](docs/architecture/0018-vocabulary-and-layers.md) and
   [ADR 0015](docs/architecture/0015-component-promotion-process.md). Whether
   a renderer may ever realize a component itself is to be settled with the
   revision of ADR 0018; until then, do not add one. A component should also
   enter with its registry entry, but the registry is only proposed
   ([ADR 0021](docs/architecture/0021-catalogue-registry.md)) and is not
   written yet, so follow ADR 0015 for now.

4. **A defect fix lands with a test that failed before.**
   The pull request shows the test failing on `main` and passing on the
   branch, for example by quoting both runs or by pushing the test as its own
   first commit. A fix without such a test does not show that the defect was
   the one fixed, and does not stop it returning.

5. **Add the `ci:full-matrix` label when the change could behave differently
   off Linux.**
   Without the label, a pull request runs only the Linux legs of the `fmt` and
   `test` matrices and skips the `windows-uia` job. With it (and always on a
   push to `main`), the macOS legs of `fmt` and `test` run too, and
   `windows-uia` runs if the pull request also changes code. Clippy runs on
   Linux and macOS either way. Add the label for changes to platform code
   (the windowing, input, accessibility and clipboard paths), macOS- or
   Windows-specific paths, crate renames or moves, and workflow or toolchain
   changes. Apply it once the change is ready; applying or removing it
   re-runs CI. A green pull request without the label has not run the macOS
   tests, so it can still turn `main` red.

6. **No new component until the conformance checks can fail.**
   Until the baselines step of
   [issue #1166](https://github.com/mikbry/ui/issues/1166) is done, no new
   component is added. That step makes the style comparison fail when a
   component has no measurement, makes the native capture reach the requested
   state or fail, and runs the browser and terminal scripts in CI. Until
   then, fixes, tests, documents and moves are still welcome.

## Before you push

Run what CI runs, with the same flags (`--locked`, warnings denied):

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets --locked -- -D warnings`
  (on macOS CI also adds `--exclude mikui-py`)
- `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --locked`
- for a change under `crates/web`: `wasm-pack test --headless --chrome crates/web`

The full job list, with the per-crate feature combinations, is in
[`.github/workflows/ci.yml`](.github/workflows/ci.yml).
