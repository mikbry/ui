# Windows UI Automation attachment for #605

The retained [WGPU fixture](../../../crates/wgpu/examples/windows_uia.rs)
owns one hidden winit window. It attaches
[`WindowsAccessibility`](../../../crates/wgpu/src/app/windows_accessibility/uia.rs)
on the event thread, creates the renderer on that HWND, then shows the
window. The existing `WgpuApp` event loop and AppKit owner are unchanged.

## Window contract

- The [window subclass](../../../crates/wgpu/src/app/windows_accessibility/subclass.rs)
  forwards `WM_GETOBJECT` and native focus changes to the
  [AccessKit 0.34 adapter](https://docs.rs/accesskit_windows/0.34.0/accesskit_windows/struct.Adapter.html).
  Activation returns the complete cached tree, initially just window 0.
  Conversion to `LRESULT` and UIA event delivery happen on the window thread
  with the adapter borrow released, so nested messages can run safely.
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
  presentation with matching metrics and tree version. It checks every
  advertised action again against live semantics, focus order, hit entries,
  action IDs and weak pointers to the registered closures. The registry
  can change without a tree revision. A failed frame exposes
  an empty root and preserves the previous ID allocation. Successful omission
  or tree replacement retires IDs permanently within this window.
- Each attachment has its own single pending request slot. Native callbacks
  enqueue and post a redraw message under the same lock used to close the
  slot. Only the window thread requests a redraw and dispatches input.
  It checks the tree incarnation, revision, epoch, current geometry,
  advertised actions and fresh routes before dispatch.

### Provider and request lifetime

AccessKit's [action implementation](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/windows/src/node.rs#L916-L949)
constructs the request under a tree read lock and releases the lock before
calling the host. A callback can therefore arrive after a new publication.
For each projected node we retain its AccessKit ID while the advertised
actions and handler binding stay the same. A route change gets a fresh
AccessKit ID even if the source and projection IDs survive. The inbox admits
only advertised (AccessKit ID, action) pairs in the installed tree. An old
request cannot acquire a replacement handler or occupy its slot.

The [stock subclass](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/windows/src/subclass.rs)
marks the window destroyed but retains its adapter until drop. We use
[SetWindowSubclass](https://learn.microsoft.com/en-us/windows/win32/api/commctrl/nf-commctrl-setwindowsubclass)
on the creating thread and hold a reference for the registration and each
active callback. On [WM_NCDESTROY](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-ncdestroy)
or earlier owner drop, teardown closes the inbox permanently, clears pending
work and blocks new activations. It replaces the tree under AccessKit's
[write lock](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/windows/src/adapter.rs#L482-L490)
with a private root at the reserved ID `u64::MAX`. This waits for active
bounds readers and removes even the old root for providers that upgraded
their weak context before teardown. The adapter and cached activation are
released, the subclass is removed and
[UIA's raised-event map is cleared](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiareturnrawelementprovider)
before forwarding destruction. Later drop skips the old HWND.

## Manifest and policy review

The non-default `windows-accessibility` feature selects `mikui-a11y`,
`accesskit 0.24.1`, `accesskit_windows 0.34.0` and `windows 0.62.2` on
Windows. The repair adds one direct reference to the already locked
`windows` crate for the subclass and UIA calls, including the
`Win32_UI_Shell` bindings. Unsafe calls are confined to the subclass
module. No new packages or policy exceptions were added.

Compared locked normal/build package sets against `d8de5f07` with defaults
and with the feature enabled on x86_64 Windows GNU and MSVC, x86_64 Linux
GNU, arm64 macOS and wasm32. All ten comparisons were unchanged. The
Windows feature selects neither a winit accessibility wrapper nor the
AppKit or Unix adapters.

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
without linking an executable. The native teardown test creates a hidden
window, activates AccessKit, holds its provider result and a pending action
across `DestroyWindow`, then checks retirement before dropping the owner.
It has not run on Windows here.

All seven portable owner tests passed with
`cargo test --locked -p mikui-wgpu --lib windows_accessibility`. They
include delivery after a same-node handler change, registry withdrawal or
replacement during presentation at unchanged revision, and close during
presentation. A separate macOS test copy ran these seven tests plus
the mapper, action callback and an `accesskit_consumer 0.38.0` regression.
All ten passed. An unchanged button retained its ID, rebinding removed the
old target, and the teardown update removed both the old root and the
current button. This copy excluded the Win32 subclass and used a test
wake callback.

Using Rust 1.100.1, the locked workspace build, formatting, strict all-target
Clippy, all-target tests and doc tests passed. The workspace group included
Python and excluded the three mutually exclusive backend showcase packages
per the root manifest. It passed 3,684 tests and 14 doc tests, with 5 tests
and 8 doc tests ignored. Each showcase passed its own locked build,
all-target Clippy and test run. The native showcase ran one test, while
the console and web showcases had no tests. The Linux x86_64 feature
check and 14 accessibility tests with both owner features enabled on
macOS also passed. Cargo still reports unused manifest dependencies.
Workspace `cargo deny --locked --all-features check` and `cargo audit`
passed under the existing policy. Audit reported three allowed warnings
for `rustix 1.0.8` (RUSTSEC-2026-0486) and the yanked releases
`owned_ttf_parser 0.25.1` and `pin-project-lite 0.2.17`.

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
