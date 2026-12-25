# Windows UI Automation attachment for #605

The retained [WGPU fixture](../../../crates/wgpu/examples/windows_uia.rs)
owns one hidden winit window. It attaches
[`WindowsAccessibility`](../../../crates/wgpu/src/app/windows_accessibility/uia.rs)
on the event thread, creates the renderer on that HWND, then shows the
window. The existing `WgpuApp` event loop and AppKit owner are unchanged.

## Window contract

- The [window subclass](../../../crates/wgpu/src/app/windows_accessibility/subclass.rs)
  initializes UIA before handling `WM_GETOBJECT`, returns the
  [root provider](../../../crates/wgpu/src/app/windows_accessibility/subclass/provider.rs)
  for the active HWND and forwards native focus changes to the AccessKit
  consumer tree. Before the first presentation the tree contains just
  window 0. Returning a provider and raising events can reenter the
  window procedure. Both happen on the window thread with locks released.
- The owner fences actions, applies validated input and reconciles state
  before `WgpuApp::update_owner_frame` finishes its walk. Use `change` for
  host changes or `invalidate` before changing the core through an alias.
  Forward resize, scale, focus, modifier and keyboard events to `window_event`.
- Project the walk's post-scroll layout after filtering by visible frames.
  A visible child of an omitted wrapper moves to its nearest retained
  ancestor. View, Card and ScrollArea map to groups. Ordinary Text maps to
  Label, with the value supplying the UIA name. Heading variants map to
  AccessKit Heading and expose the UIA text control type, name and heading
  level independently of their font size. An optional status Text is a
  polite live region. Only enabled built-in buttons with current local
  handlers, keyboard routes and matching hits get Focus and Invoke.
  The built-in Progress leaf maps to a named, nonfocusable ProgressBar.
  Only determinate indicators offer the read-only RangeValue pattern.
  Changes to the exact value and maximum raise their respective property
  events. Entering or leaving indeterminate changes pattern availability.
  A retained pattern must resolve the current provider and range on each call.
  Editing, password values, other custom controls and scroll patterns are excluded.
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

A projected node keeps its AccessKit ID while its actions and handler
binding stay the same. A route change gets a fresh ID. A failed frame
empties the tree and a successful retry can reuse the previous numeric
ID. Each staged frame allocates a fresh admissions map, which also
identifies that publication.

Invoke and Focus capture a strong reference to this map under the tree
read lock. They release the lock before entering the inbox. Under the
inbox lock, the callback checks allocation identity with `Arc::ptr_eq`,
checks the advertised ID and action, reserves the slot and posts the wake.
A delayed request from a previous frame cannot occupy the slot or wake
the window, even if the new map has identical contents. Publication fences
the inbox, updates the tree and its map together under the write lock,
then installs the map in the inbox. Publication and teardown release each
lock before taking the next. UIA notifications run after both are released.

The [change handler](../../../crates/wgpu/src/app/windows_accessibility/subclass/provider/events.rs)
compares each surviving parent's ordered child IDs. Replacing a button
changes that list even if focus stays elsewhere. After publishing the
tree and installing the routes, the owner calls
[UiaRaiseStructureChangedEvent](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiaraisestructurechangedevent)
with `ChildrenInvalidated` on that parent. Unchanged lists produce no
structure event. Delivery stops if a callback closes the window.

The [AccessKit 0.34 Windows provider](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/windows/src/node.rs#L1132-L1155)
can resolve a removed fragment's root from a still-live context. Replacing
the tree with a private root therefore did not retire every path to the
HWND. The attachment now owns the COM interfaces for the projected roles.
Each call upgrades a weak reference, takes a read lock and verifies the
calling object's identity against the live tree. This also rejects an old
fragment if a failed frame is retried with the same numeric ID. Screen
conversion and [host provider lookup](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiahostproviderfromhwnd)
stay inside the read guard. Missing bounds, failed conversion and retired
providers return `UIA_E_ELEMENTNOTAVAILABLE`.

At [WM_NCDESTROY](https://learn.microsoft.com/en-us/windows/win32/winmsg/wm-ncdestroy)
or earlier owner drop, teardown closes the inbox and takes the write lock.
That drains current readers and removes the entire window tree, including
the HWND and all COM registrations. Even a caller already holding a strong
context reference then finds no live window. The owner removes the
subclass and [clears UIA's raised-event map](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcoreapi/nf-uiautomationcoreapi-uiareturnrawelementprovider)
before forwarding destruction. Later drop skips the old HWND.

### Nullable COM results

UIA expects `S_OK` and a null interface pointer for a missing
[navigation target](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcore/nf-uiautomationcore-irawelementproviderfragment-navigate),
[unsupported pattern](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcore/nf-uiautomationcore-irawelementprovidersimple-getpatternprovider),
[absent focus](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcore/nf-uiautomationcore-irawelementproviderfragmentroot-getfocus) or
[missed hit test](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcore/nf-uiautomationcore-irawelementproviderfragmentroot-elementproviderfrompoint).
Only the HWND root has a [host provider](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationcore/nf-uiautomationcore-irawelementprovidersimple-get_hostrawelementprovider)
in this fragment. Its virtual children return null.

In the locked `windows 0.62.2` bindings the generated provider vtables
write an interface only on `Ok`. On `Err(Error::empty())`, the locked
`windows-result 0.4.1` returns HRESULT zero and leaves the slot untouched.
The projected Rust caller starts with zeroed storage, which hides this bug. The
[nullable entries](../../../crates/wgpu/src/app/windows_accessibility/subclass/provider/nullable.rs)
reject a missing output address with `E_POINTER` and use a raw pointer
write to initialize the slot before forwarding to the generated method.
This avoids reading uninitialized storage or constructing a null Rust
interface. The generated code still transfers owned interfaces on success
and propagates failures such as `UIA_E_ELEMENTNOTAVAILABLE`.
A sixth entry, the selection container of a selection item, is wrapped the
same way. It is null for a radio row, which the checkbox test checks.

## Open overlays (#1339)

The elements of an open overlay have their own control types, patterns,
relations and events. They are decided on every platform in
[elements](../../../crates/graphics/src/app/retained_accessibility/elements.rs),
translated to AccessKit nodes by the
[mapping](../../../crates/graphics/src/app/windows_accessibility/mapping.rs) and
served by the provider. A pattern method resolves the live provider under the
read lock, checks that the element still has the pattern and releases the lock
before a press enters the inbox. A relation names only providers of the
published tree; its `SAFEARRAY` holds its own references. Menu, tooltip,
live-region and selection events compare presented frames, so an empty tree
after a resize or a failed frame raises none of them. The list of overlays and
their limits is in the
[overlay report](../overlay-accessibility-1339/README.md).

## Manifest and policy review

The non-default `windows-accessibility` feature selects `mikui-a11y`,
`accesskit 0.24.1`, `accesskit_consumer 0.38.0`, `windows 0.62.2` and
`windows-core 0.62.2` on Windows. The consumer and COM bindings were
already locked. All Win32 calls stay within the subclass module.
No new packages or policy exceptions were added.

Compared locked normal/build graphs against `a727df36` on x86_64 Windows
GNU and MSVC, x86_64 Linux GNU, arm64 macOS and wasm32. All five default
graphs matched, including features. With `windows-accessibility` enabled,
the non-Windows graphs also matched. On Windows the only package removed
from the WGPU graph was `accesskit_windows 0.34.0`. It remains locked
for other workspace consumers.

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
without linking an executable. The [native tests](../../../crates/wgpu/src/app/windows_accessibility/subclass/tests.rs)
retain the actual root and child COM interfaces and a strong context
through `DestroyWindow`. A second subclass checks the HRESULTs during
`WM_NCDESTROY`, after the adapter invalidates the tree. The test repeats
fragment-root, hit-test, bounds, focus, host-provider and handle queries
after destruction and after dropping the owner and context. Other cases
cover owner drop, stale Invoke and parent invalidation on unfocused
replacement. The nullable test calls all five vtable entries with a fresh
non-null sentinel and checks both the HRESULT and the output pointer.
The delayed callback test holds Invoke and Focus requests across an empty
frame, compares the returned runtime ID arrays and checks that only fresh
requests enqueue and wake.

The `windows-uia` job runs eighteen exact test names and checks the passing
count because libtest accepts a filter that matches nothing. The Progress case
retains a read-only range across value and maximum changes, checks pattern
withdrawal while indeterminate and rejects stale calls after replacement
and destruction. Cross-compiling these tests does not exercise HWND or COM.

A temporary macOS probe used the three generated vtables from the locked
bindings with stub providers returning `Error::empty()`. All five original
entries returned `S_OK` and left the non-null sentinel unchanged. With the
nullable wrappers, all five returned `S_OK` and wrote null. The probe used
stand-ins for unrelated Win32 types and made no Windows API calls.

A separate macOS probe with the locked AccessKit consumer compared the
child lists of a group across two updates. An unchanged button caused no
invalidation. Replacing the button ID changed the group once, removed
the old node and redirected the hit test to the replacement. This probe
did not exercise COM or UIA event delivery.

Using Rust 1.100.1, the locked debug and release workspace builds, formatting,
strict all-target Clippy, all-target tests and doc tests passed. The workspace group included
Python and excluded the three mutually exclusive backend showcase packages
per the root manifest. It passed 3,685 tests and 14 doc tests, with 5 tests
and 8 doc tests ignored. This includes all eight portable Windows owner
tests covering delayed callbacks and presentation interleavings. Each
showcase passed its own locked build, all-target Clippy and test run.
The native showcase ran one test, while the console and web showcases
had no tests. The Linux x86_64 feature check and 15 accessibility tests
with both owner features enabled on macOS also passed. Cargo still
reports unused manifest dependencies.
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
removal and shutdown. It focuses Rebind increment, subscribes to
`ChildrenInvalidated` on Increment's parent and switches Increment's
handler while it is unfocused. It checks retirement, changed runtime ID
and the replacement handler's effect. It requires the default debug output
path or an explicit `-Executable`. It has not been run here.

For separate Narrator acceptance, launch the example with
`cargo run --locked -p mikui-wgpu --features windows-accessibility --example windows_uia`.
Record the OS build, reader version, display scale and observed speech.
Navigate the group and buttons, verify disabled state and Tab/Shift+Tab
focus, activate Increment and listen for the count change. Toggle the
counter out and back, move between monitors, resize, close and reopen.
Check focus, bounds, stale elements and announcements again. A successful
programmed UIA client run alone cannot establish screen-reader acceptance.
