# Windows UI Automation attachment for #605

The retained [WGPU fixture](../../../crates/wgpu/examples/windows_uia.rs)
owns one hidden winit window. It attaches
[`WindowsAccessibility`](../../../crates/wgpu/src/app/windows_accessibility/uia.rs)
on the event thread, creates the renderer on that HWND, then shows the
window. The existing `WgpuApp` event loop and AppKit owner are unchanged.

## Window contract

- AccessKit's `SubclassingAdapter` installs the `WM_GETOBJECT` handler and
  tracks native window focus. Activation returns a complete cached tree,
  initially just window 0. No callback needs to borrow the runtime.
- The owner fences actions, applies validated input and reconciles state
  before `WgpuApp::update_owner_frame` finishes its walk. Use `change` for
  host changes or `invalidate` before changing the core through an alias.
  Forward resize, scale, focus, modifier and keyboard events to `window_event`.
- Project the walk's post-scroll layout after filtering by visible frames.
  A visible child of an omitted wrapper moves to its nearest retained
  ancestor. View, Card and ScrollArea map to groups. Text maps to Label,
  with the value supplying the UIA name. An optional status Text is a
  polite live region. Only enabled built-in buttons with current local
  handlers, keyboard routes and matching hits get Focus and Invoke.
  Editing, password values, custom controls and scroll patterns are excluded.
- Bounds come from the walk's transformed, clipped rectangles. The ratio
  of physical client size to scene viewport includes DPI and UI zoom.
  The Windows adapter adds the current client origin via `ClientToScreen`
  for each screen query, including after a move.
- `redraw` commits a staged `NativeProjection` only after successful
  presentation with matching metrics and tree version. Raise UIA events
  after releasing all owner and mailbox borrows. A failed frame exposes
  an empty root and preserves the previous ID allocation. Successful omission
  or tree replacement retires IDs permanently within this window.
- Each attachment has its own single pending request slot. Native callbacks
  enqueue and wake the window. The owner checks the tree incarnation,
  revision, epoch, current geometry, advertised actions and fresh routes
  before calling the focus or local action path. Busy or invalidated slots
  reject requests. Drop the attachment on close while the HWND still exists.
  Drop fences the slot before the subclass and provider state are released.

## Manifest and policy review

In `crates/wgpu/Cargo.toml`, the new non-default `windows-accessibility`
feature activates `dep:mikui-a11y`, `dep:accesskit` and
`dep:accesskit_windows`. The Windows dependency table declares all three
optional, using `../a11y`, `=0.24.1` and `=0.34.0` respectively.
The `windows_uia` example requires the feature. The only lockfile change
is two dependency references on `mikui-wgpu`. Direct use of the locked
adapter provides the HWND subclass, COM providers, UIA events and screen
conversion without local unsafe code. No new packages or policy exceptions.

Compared locked normal/build trees against the base checkout on x86_64
Windows GNU and MSVC, x86_64 Linux GNU, arm64 macOS and wasm32. Defaults
were unchanged. On Windows the feature adds the local a11y crate and four
registry packages, `accesskit 0.24.1`, `accesskit_consumer 0.38.0`,
`accesskit_windows 0.34.0` and `uuid 1.26.1`. The existing `windows 0.62.2`
graph gains UIA support. Checked both feature trees and filtered Cargo
metadata. No AccessKit wrapper, AppKit adapter or Unix adapter enters this
graph. Explicitly enabling the feature on macOS selects the shared local
a11y dependency only. Linux and Wasm trees stay unchanged.

## Validation on Apple Silicon

For each of `x86_64-pc-windows-gnu` and `x86_64-pc-windows-msvc`, set
`target` and run the following from the repository root. The GNU library
build used LLVM's dlltool under the target-prefixed executable name.

```sh
cargo build --locked -p mikui-wgpu --target "$target" --features windows-accessibility --lib
cargo check --locked -p mikui-wgpu --target "$target" --lib
cargo check --locked -p mikui-wgpu --target "$target" --features windows-accessibility --all-targets
cargo clippy --locked -p mikui-wgpu --target "$target" --features windows-accessibility --all-targets -- -D warnings
cargo deny --manifest-path crates/wgpu/Cargo.toml --locked --target "$target" --features windows-accessibility check
```

Both library builds, feature-off checks, all-target checks, strict Clippy
and cargo-deny passed. The fixture and Windows-only tests were cross-checked
without linking an executable. The portable owner tests run in ordinary
`cargo test --locked -p mikui-wgpu --lib windows_accessibility`.
In a separate local test copy, the mapper and locked consumer 0.38.0 also
accepted successive complete trees, focus, hide/restore and empty-root
updates. At 150% DPI and 125% UI zoom the first button measured 67.5
physical pixels high. Injecting a Press into the owner updated the counter.

Host validation used locked builds, formatting, strict all-target Clippy,
all-target tests and doc tests. The workspace run included Python and
excluded the three mutually exclusive backend showcase packages per the
root manifest. The workspace group passed 3,681 tests and 14 doc tests,
with 5 tests and 8 doc tests ignored. Each showcase passed its own locked
Clippy and test run. The Linux x86_64 library check with the feature enabled
passed, as did 11 macOS accessibility tests with both owner features enabled.
Cargo 1.100.1 still reports pre-existing unused manifest dependencies.

## Windows desktop acceptance remains open

No interactive Windows runner was available on the build host. On an
unlocked Windows desktop, run the following in Windows PowerShell.

```powershell
cargo test --locked -p mikui-wgpu --features windows-accessibility --lib windows_accessibility
cargo build --locked -p mikui-wgpu --features windows-accessibility --example windows_uia
.\docs\reports\native-a11y-605\windows-uia.ps1
```

The [client smoke](windows-uia.ps1) checks the real provider's names,
role, disabled state, screen bounds, focus, Invoke effect, runtime IDs,
removal and shutdown. It requires the default debug output path or an
explicit `-Executable`. It has not been run here.

For separate Narrator acceptance, launch the example with
`cargo run --locked -p mikui-wgpu --features windows-accessibility --example windows_uia`.
Record the OS build, reader version, display scale and observed speech.
Navigate the group and buttons, verify disabled state and Tab/Shift+Tab
focus, activate Increment and listen for the count change. Toggle the
counter out and back, move between monitors, resize, close and reopen.
Check focus, bounds, stale elements and announcements again. A successful
programmed UIA client run alone cannot establish screen-reader acceptance.
