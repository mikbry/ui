# Generic Dialog DOM validation (#597, after #816)

The local implementation adds `mikui_web::dialog::{WebDialogLayer, WebDialog,
WebDialogCloseRequest}`, an isolated `examples/dialog-dom` host, and a trusted
Chrome input harness. Sheet's focus queries are factored into a private helper
with the same behavior; existing widget renderers, default styles and shared-tree
schemas are unchanged. Dialog's focus CSS targets only its owned Close button.

## Completed local checks

43 effective checks passed with two jobs, no incremental compilation and no
profile debug information. The final workspace test run passed **3,489 tests**
with **13 ignored**, zero failures. Rust/Clippy was 1.100.1; the separate MSRV
compile used the actual Rust 1.87.0 compiler. WGPU all-feature tests were compiled,
without claiming GPU execution. Browser/WASM test binaries were compiled only.

| Scope | Checks passed |
| --- | --- |
| Workspace | Locked tests, build, strict all-target Clippy; macOS Python and three backend-pinned showcases excluded |
| Showcases | Console, web and native: tests/build/strict Clippy separately |
| Compatible features | Core, runtime, text, web, Console, vector2d, vector2d-wgpu all-feature tests separately |
| WGPU | Default/no-default tests, no-default strict Clippy, all-feature test compilation |
| Bindings | C web/Console; bridge web/Console/WGPU/WGPU+Slug/no-backend; interpreter-linked Python parity |
| Other native | Web all-feature strict Clippy, Dialog example strict Clippy, workspace doctests, strict web rustdoc |
| WASM | Dialog build/package/strict Clippy; web/core test compilation |
| MSRV/hygiene | Rust 1.87 Dialog all-target compile, workspace formatting, diff whitespace; Node syntax checks also passed |

Every Cargo validation uses `--locked`. The environment is:

```sh
export CARGO_TARGET_DIR="$PWD/target/dialog-dom-build"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
```

Strict Clippy adds `--all-targets -- -D warnings`, with `msrv = "1.87"` in the
scoped Clippy configuration. The installed rustup compiler and WASM std are used
for WASM builds; the system Homebrew compiler lacks WASM std. The release-matched
wasm-bindgen 0.2.130 package is local to the validation directory. Exact command
arrays, exit codes and elapsed times are retained locally under
`target/dialog-validation/{results,final-results,effective-results}.json`, with
per-command logs beside them. Cargo artifacts stay in this worktree's scoped
`target/dialog-dom-build/` and `target/dialog-dom-msrv/`. Other worktrees were
not changed. No AGENTS.md was present in this worktree or its readable parents.

## Full Chrome verification

Two fresh Chrome 158 processes on macOS arm64 passed all ten scenario groups
using the locked Rust/WASM build and matching wasm-bindgen version.
Each run recorded 47 events, including 44 trusted events, 26 of which had
their default action prevented. The
[historical checksums and test results](../measurement-history.md) bind both
runs to the same inputs. A capture listener records cancellation after
native event dispatch. The CDP driver sends the Shift bit for reverse Tab and preserves WASM
generation values as JavaScript BigInts.

The harness exercises native Enter and Space opening, both Tab directions,
actual and invalidated openers, explicit close controls, Escape handling, held
dismissal across reentry, stale generation and queued close rejection, nested and
foreign overlays, owned backdrop gestures, live focus repair, empty fallback,
Chrome accessibility roles and names, narrow viewport bounds and teardown.
The report counts trusted browser input separately from host API and mutation
checks. Physical assistive technology was outside this browser fixture.

The coding sandbox denied access to a Chrome startup library. Both
passing runs used full Chrome directly on the same host. See the [fixture
instructions](../../../examples/dialog-dom/README.md) to reproduce them.
