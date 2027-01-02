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
   A test that needs private access goes beside the code, in its own file, not
   in an inline `mod tests { ... }` block that grows the source file. For a
   module in `foo.rs`, declare `#[cfg(test)] #[path = "foo_tests.rs"] mod tests;`
   (the file sits next to `foo.rs`); for a module in `foo/mod.rs`, declare
   `#[cfg(test)] mod tests;` and put the tests in `foo/tests.rs`. A plain
   `mod tests;` inside `foo.rs` looks for `foo/tests.rs`, not a sibling file. A test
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
   renderer-owned component. Renderers implement elements only; no renderer
   realizes a component
   ([ADR 0018](docs/architecture/0018-vocabulary-and-layers.md)). What the
   operating system draws (tray, menu bar, file dialogs, alerts,
   notifications, share sheet) is a platform service, not a component, and a
   UI of native controls is a renderer of its own. A component that needs
   something no element offers is promoted to an element by
   [ADR 0015](docs/architecture/0015-component-promotion-process.md). A component should also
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
   changes. Apply it once the change is ready: adding a label starts the run
   again, removing one starts nothing. A new push or label replaces the running
   run. A change of documents only skips the compile jobs; documents that a
   build or test reads count as code. The one check to look at is `ci-result`.
   A green pull request without the label has not run the macOS tests, so it
   can still turn `main` red.
   The run on `main` leaves out the browser jobs that the pull request passed,
   without a rerun, on exactly the same files. Every night, and when started by
   hand, the workflow runs every job.
   The two checks of [the crates for crates.io](#before-a-release) do not
   depend on this label.

6. **No new component until the conformance checks can fail.**
   No new component is added until the checks of the baselines step of
   [issue #1166](https://github.com/mikbry/ui/issues/1166) can fail: the style
   comparison fails when a requested component has no measurement, the native
   capture reaches the requested state or fails, hiding the target makes the
   components check fail, and the browser and terminal scripts run in CI.
   The rest of that step (comparable captures, the inventory of rendering
   paths, the performance measurements) does not hold new components back.
   Until then, fixes, tests, documents and moves are still welcome.

## Before you push

rustup picks the Rust version from [`rust-toolchain.toml`](rust-toolchain.toml),
so your lints equal CI's. A new version is a pull request of its own.

Run what CI runs, with the same flags (`--locked`, warnings denied):

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --all-targets --locked -- -D warnings`
- `cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --locked`
- on macOS, CI adds `--exclude mikui-py` to both the clippy and the test command
- for a change under `crates/web`: `wasm-pack test --headless --chrome crates/web --locked`

The full job list is in [`.github/workflows/ci.yml`](.github/workflows/ci.yml).
The per-crate feature combinations are the legs of
[`.github/scripts/test-legs.mjs`](.github/scripts/test-legs.mjs).
`node .github/scripts/run-test-legs.mjs --group <name>` runs the legs of one
group. On Linux, CI also installs headers for the `graphics` group and runs
display and accessibility tests after it.

## Before a release

Two checks try what a user of crates.io gets. Neither uploads anything, and
neither needs a token.

- `node scripts/check-publish.mjs` rehearses the publication: one
  `cargo publish --dry-run` of every published crate, which compiles each from
  its package.
- `node scripts/check-outside-project.mjs` makes a project outside the
  repository from the packages alone, builds it and opens its windows: one for
  the first program of `README.md` and one for each example that the package of
  `mikui` lists. It needs a display and a GPU adapter. With `--minimum` it opens nothing: it compiles
  the project with the `rust-version` of `Cargo.toml` and the newest
  dependencies that the manifests allow. The job `msrv` runs that.

Both take `--allow-dirty` to pack changes that are not committed.

CI runs them as the jobs `publish-rehearsal` and `outside-project` (Linux, macOS
and Windows) when a change can change a package: a `Cargo.toml`, `Cargo.lock`,
`build.rs` or `rust-toolchain.toml`, `crates/mikui/renderer.rs`,
`crates/mikui/examples/`, these checks and their fixtures, or the workflow. `.github/scripts/changes.mjs` has the list,
and reads the diff of a pull request and of a push to `main` alike. A release
changes the version in the manifests, so it runs both by itself. Add the label
`ci:packages` to run them for another change of code; a change of documents
only still skips them.

The `mikui` package brings the examples that
`crates/mikui/examples/examples.toml` lists, each a program complete in one file.
To add one, write the file, list it in `examples.toml`, add its path to `include`
in `crates/mikui/Cargo.toml`, and add to
`crates/mikui/tests/fixtures/outside-project/main.rs` its module and what its
window must show.
