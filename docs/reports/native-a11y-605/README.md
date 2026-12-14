# Native accessibility platform vetting for #605

The [Linux AT-SPI attachment](linux-atspi.md) documents the opt-in retained
host, system requirements and an isolated libatspi client check.

The [Windows UI Automation attachment](windows-uia.md) records the subsequent
opt-in dependency decision, retained WGPU fixture and Windows acceptance steps.

Follow-up after merged #774: the [isolated owned AppKit node proof](appkit-node.md)
now exercises native element attachment, queries, Press routing and teardown
without an adapter dependency. It preserves the dependency decision and
production/physical-AT gates in this earlier #763 report. Reproduce the new
proof with `python3 docs/reports/native-a11y-605/appkit-node-validate.py`.

2026-12-12, against `0254eb5e8b36f31297f42d0cd139eaf82e52630e`.
Disposition: **report and reproducible dependency fixtures; no platform adapter
candidate**. Continue the existing public
[#605](https://github.com/mikbry/ui/issues/605). No production manifest,
lockfile, policy, projection, AppKit probe or WGPU ownership changes are needed
for this report. Nothing here establishes assistive-technology acceptance.

## Decision and prerequisite status

[#56](https://github.com/mikbry/ui/issues/56) is closed as completed.
[#741](https://github.com/mikbry/ui/pull/741) merged the
[`NativeProjection`](../../../crates/a11y/src/native.rs) seam; it is present in
this checkout. The issue's old #56 blocker is historical. The remaining
blockers are the platform boundary, dependency policy and real AT acceptance.

The current AccessKit [macOS manifest](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/macos/Cargo.toml)
and both Darwin trees show that the adapter **still adds `objc2 0.5.2` even
without winit**. It cannot implement newly owned macOS window/input accessibility
under the owner's requirement in
[#676](https://github.com/mikbry/ui/issues/676). The existing WGPU Metal-side
`objc2 0.6.4` allowance does not authorize another AppKit-side path.
The native crate's existing handwritten FFI suggests a compatible route,
but it does not supply an accessibility bridge. No small source addition can
attach the real rendered snapshot, execute focus/actions and prove element
lifetime without integration into ownership paths excluded from this task.

AccessKit remains a candidate for compatible Windows/Unix shells, with
platform-specific gates. The newly resolved Unix graph fails the existing
advisory policy. Reusing the already locked Bevy graph would conceal that
failure: Bevy's enabled `accesskit_winit` has no Unix adapter in this checkout.
No dependency is promoted and no exception is proposed here. Even an already
locked common/platform crate would create a new library dependency edge when
adopted by Mikui; the isolated fixtures do not authorize that change.

## Upstream release and package evidence

Current means the non-yanked stable registry releases checked on 2026-12-12,
not an unversioned `latest` documentation page. Upstream's
[0.34.3 wrapper release](https://github.com/AccessKit/accesskit/releases/tag/accesskit_winit-v0.34.3)
is dated December 6 and updates the platform adapter family. The package
archives identify revision
[`6d0a5fef`](https://github.com/AccessKit/accesskit/tree/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8).
Common 0.25.2 identifies
[`f3026222`](https://github.com/AccessKit/accesskit/tree/f3026222559c7f5f46d8f25cb7404de68eb149f0).
Run `vet.py` to extract the corresponding older revisions from the locked archives.

| Package | Workspace lock / isolated baseline | Current fixture | License | Declared Rust floor, baseline → current |
| --- | --- | --- | --- | --- |
| accesskit | 0.24.1 | 0.25.2 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_consumer | 0.38.0 | 0.39.3 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_winit | 0.33.2 | 0.34.3 | Apache-2.0 | 1.85 → 1.87 |
| accesskit_macos | 0.26.3 | 0.27.3 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_windows | 0.34.0 | 0.35.3 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_ios | 0.1.2 | 0.3.0 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_android | 0.7.5 (fixture only) | 0.10.0 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_unix | 0.22.1 (fixture only) | 0.24.2 | MIT OR Apache-2.0 | 1.85 → 1.87 |
| accesskit_atspi_common | 0.19.1 (fixture only) | 0.21.2 | MIT OR Apache-2.0 | 1.85 → 1.87 |

Baseline means the locked wrapper's compatible platform family, not that every
platform crate is already in the workspace lock. Both independent fixture
locks began with the workspace lock, retained compatible transitive versions,
then resolved the additional platforms. Direct exact pins constrain the
wrapper's selected family. The fixture's common feature also enables the
consumer to inspect a future mapper/consumer pair; a wrapper alone does not
always need the consumer on unsupported platforms.

The upstream [common release](https://github.com/AccessKit/accesskit/releases/tag/accesskit-v0.25.2)
includes a password-content disclosure fix. The
[consumer release](https://github.com/AccessKit/accesskit/releases/tag/accesskit_consumer-v0.39.3)
fixes subtree graft retention. A successful RustSec scan of the old lock is
not evidence that these behavioral fixes are present. Do not extend the old
family to expose password contents. Text editing/password support is outside
the proposed initial button/text/group boundary in either implementation.

All 18 selected AccessKit-family archives across the two fixtures are checked
against their independent Cargo.lock SHA-256 checksums. `vet.py` records
the checksums, published VCS paths/revisions, package features and absence of
custom Cargo build targets. This verifies package identity and declared build
surface, not every unsafe implementation. Android's `embedded-dex` includes
prebuilt Java bytecode; absence of a build script does not make it Rust-only.
No upstream source or binary is vendored here.

All family licenses fit [`deny.toml`](../../../deny.toml). The complete fixture
license, source and ban checks pass with existing policy; only the Unix
advisory checks fail. Upstream [MIT](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/LICENSE-MIT)
and [Apache](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/LICENSE-APACHE)
texts and source copyright notices still need appropriate distribution
packaging if dependencies are adopted. License metadata is not notice
packaging evidence. The fixtures select none of common's optional PyO3,
Serde, schema or enum integrations. `uuid 1.26.1` is mandatory even in the
common crate. Declared MSRVs fit Mikui's 1.87, including every package in the
resolved fixtures with declared floors; no declared floor above 1.87 was
observed. This is metadata evidence, not a platform MSRV build.

## Verified target and feature boundaries

Every row is based on `cargo tree --locked -e normal,build`, its feature tree,
and `cargo metadata --locked --filter-platform TARGET`. Both Darwin
architectures are inspected independently. These are dependency resolution
checks, **not cross compilation or OS execution**. See the generated
`target/605-vetting/summary.json` for selected package versions and
additions relative to Cargo.lock.

| Target / fixture selection | Baseline → current observations | Decision |
| --- | --- | --- |
| arm64 and x86_64 macOS, `macos-direct` | 12 registry packages in each; macOS adapter → consumer/common + hashbrown + `objc2 0.5.2`, Foundation/AppKit 0.2.2 | Passes cargo-deny; fails #676 ownership constraint |
| Both macOS targets, `winit` | 37 registry packages in each; wrapper and locked winit 0.30.13 add windowing around the same macOS adapter | Removing winit alone cannot remove adapter-side objc2 |
| Windows MSVC x86_64, `winit` | Windows adapter → consumer/common, `windows 0.62.2`, windows-core and Win32 UIA/COM/GDI/message features | Policy compatible; HWND/message/notification lifecycle and NVDA/Narrator untested |
| Linux GNU x86_64, `winit` | Wrapper/common; **no accesskit_unix** | Incomplete graph, no AT-SPI support; intentionally only a resolution control, missing winit X11/Wayland selection for compilation |
| Linux, `unix-async` | Unix 0.22.1 → 0.24.2, AT-SPI common 0.19.1 → 0.21.2; atspi 0.29.0, zbus 5.12.0 → 5.19.0, async executor/channel/task stack | Fails unmaintained advisory policy |
| Linux, `unix-tokio` | Selects Tokio instead of AccessKit's async executor; D-Bus still enables its own async-io machinery | Same policy failure; selecting Tokio does not remove all async-io packages |
| iOS arm64, `winit` | iOS 0.1.2 → 0.3.0, UIKit/Foundation + objc2; current adds text-input support | Graph/policy inspected only; UIKit ownership and device VoiceOver require separate acceptance |
| Android arm64, `android-game` | Android 0.7.5 → 0.10.0; JNI, embedded DEX, winit GameActivity; baseline has JNI 0.21.1 and 0.22.4, current only 0.22.4 | Graph/policy inspected only; activity/Java lifetime and TalkBack untested |
| Wasm, `off` | No registry packages | No native dependency leakage |
| Wasm, explicit `common`/`winit`/`wrapper-defaults` | Only common/consumer dependencies survive the fixture's target gates; no winit or native adapter | Resolution control, not a browser accessibility implementation |
| Every target, `off` | No registry packages | Native features default off in the fixture |

The wrapper [manifest](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/winit/Cargo.toml)
still accepts `winit ^0.30.5`; the fixture pins 0.30.13, matching the workspace.
Default features enable Unix accessibility, async-io, raw handles 0.6, X11
and Wayland. Choose `default-features = false`, raw handle `rwh_06` and
exactly one Unix executor when attaching a compatible shell. Never compile
both `rwh_05`/`rwh_06` or both executor features. Fixture `--all-features`
is used only for dependency/policy enumeration, never an executable build.
Android accessibility is optional and requires GameActivity in the current
wrapper. iOS is a target dependency when the wrapper is selected.
Other supported Unix variants and other architectures require their own
target checks before support claims; Linux results do not prove BSD support.

Metadata's `packages` list is not the selected build graph. The reproducer
walks `resolve.root` edges and records metadata-only packages separately:
metadata can still unify some target/build features differently from the
normal/build tree, even with `--filter-platform`. It verifies every selected
tree package exists in the filtered metadata. Only forward tree membership
is used for absence claims. Full trees and feature traces remain in the
generated evidence directory, rather than relying on unmatched inverse queries.

Workspace forward trees independently confirm `mikui-native` has zero external
dependencies on both Darwin targets; `mikui-wgpu` has no AccessKit but has
winit-side objc2 0.5.2 and WGPU/Metal-side objc2 0.6.4. `mikui-a11y` and
`mikui-web` on Wasm have no AccessKit. The Bevy Linux selection reaches the
wrapper without `accesskit_unix`. Lock presence is not adapter attachment.

## Advisory policy result

Online RustSec refresh: **1,641 advisories**, database commit
`9af89d8dc6de67777f9d58b78106c8add835ea2b`, last updated
2026-12-11 09:57:40 +01:00. Tools: cargo-deny 0.19.6, cargo-audit 0.22.1.
No new ignores, license exceptions or source allowances were used.

| Scope | cargo-deny | cargo-audit |
| --- | --- | --- |
| Existing workspace, all features for graph checks | Pass; existing duplicates, unused allowances and yanked warnings | Exit 0, zero vulnerabilities; existing rustix unsound warning and two yanked versions |
| Either isolated fixture, all features | **Exit 1: three unmaintained advisories**; licenses/sources/bans pass | Exit 0, zero vulnerabilities; three unmaintained warnings; baseline also rustix unsound warning |
| Each Darwin direct, Windows wrapper, iOS wrapper, Android GameActivity and Wasm common selection | Pass | Full fixture lock audited separately; not misrepresented as a target-only audit |
| Either Linux executor selection | **Exit 1: unmaintained** | Exit 0 does not override cargo-deny |

The new runtime chain is `accesskit_unix → atspi/zbus → zvariant`,
`zvariant_derive` and `zbus_names`. Versions 5.15.1 / 5.15.1 / 4.3.5 are
rejected by [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html),
[0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) and
[0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html).
They describe the standalone crates' migration into zbus 6, with no patched
standalone versions. The current
[Unix manifest](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/unix/Cargo.toml)
requires zbus 5.19. Neither a lock update within that major nor a different
executor establishes migration. This runtime D-Bus chain cannot inherit the
existing build-time Wayland XML exceptions.

Existing [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html)
affects rustix's xattr buffer initialization (patched >=1.1.6). The baseline
fixture preserves workspace rustix 1.0.8; current resolves 1.1.6 through the
new zbus requirement. Workspace yanked warnings are owned_ttf_parser 0.25.1
and pin-project-lite 0.2.17; fixture locks retain only the latter.
The three existing ignores in deny/audit remain scoped as documented there.
No reachability exploit analysis, advisory waiver or clean-audit claim is made.

## Bridge architecture and ownership

Use the existing pipeline: canonical AppTree + the actual rendered layout →
`AccessTree` → one window's `NativeProjection` → platform conversion →
native API. No extra layout pass or alternate application/focus tree.
The current WGPU walk applies scroll offsets to its local `LayoutResult`,
handles transforms separately, and does not return that coherent result in
`WalkOutput`. WgpuApp owns current focus and dispatch. A test-only tree in a
new window would bypass those unresolved production handoffs.

A future compatible AccessKit mapper can copy the projection's native `u64`
IDs directly into AccessKit node IDs, including root 0. Its first full update
must include `Tree` root metadata, every node and explicit `focus`; subsequent
full updates still rebuild children and carry current focus. Use the
[versioned common API](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/accesskit/src/lib.rs)
and test successive updates against the actual consumer before attachment.

| Projection data | Proposed AccessKit mapping | Handwritten AppKit boundary |
| --- | --- | --- |
| Synthetic Window | Window/root metadata | Attach to the real window's hierarchy; avoid a duplicate AXWindow |
| StaticText | Label, with its text name | AXStaticText with native text/name semantics |
| Group / Generic | Group / GenericContainer | Useful AXGroup or transparently exposed children for an ignored layout wrapper; verify traversal |
| Button / Press | Button / Click, only with host Press route | AXButton / executable accessibilityPerformPress |
| Focus | Explicit tree focus plus gated Focus action | Observed focused element and validated focus setter route |
| ScrollView / TextField / Image / table roles | Corresponding roles exist; missing values/ranges/relationships remain gaps | Do not imply scrolling, editing, alternatives or full table navigation from role alone |

Copy supplied names/descriptions, enabled state and ordered children rather
than applying DOM-only ARIA naming rules. Unknown future roles/actions require
an explicit fallback and must not advertise an executable route by default.
The role table is a proposed mapping, not implemented consumer/AX evidence.

| Responsibility | Owner / required contract |
| --- | --- |
| Semantic identity and actions | Runtime/AppTree remains authoritative; custom hints install no executable action |
| Geometry and visible membership | Existing layout/walker owner publishes one revision including scroll, transforms and clipping; adapter never recomputes it |
| Projection IDs | `NativeProjection`, one per tree/window lifetime; preserve complete runtime index+generation; reserved native root 0; never recycle retired IDs |
| Native attachment and platform objects | Window/view owner, attached before native exposure; no WGPU device/surface ownership |
| Keyboard focus, IME session and activation execution | Existing application/input owner; accessibility requests enter its same validated routes |
| AX/UIA/AT-SPI queries and notifications | Adapter consumes immutable owned snapshots and queues requests; no capture of `Rc<RefCell<AppTree>>` in cross-thread handlers |
| Acceptance and issue closure | #605 owner assigns implementation/review and records actual AT observations; presently no assignee is recorded publicly |

Omission retires an ID even if the source node survives hide/show. Removal,
arena reuse, stale generation and a closed window must never retarget an old
request. `NativeNodeId` is local, so every request also needs a non-reused
window/session identity and attachment epoch. An activation epoch fences
queued callbacks from a previous activation. Use an owned request envelope
such as `(window_session, attachment_epoch, activation_epoch, target, action)`;
this is a proposed host contract, not an API implemented here.
Snapshot revision orders publication, but need not reject all actions merely
because a harmless metadata revision changed. Always revalidate against the
latest advertised and live state before execution.

Activation lifecycle:

1. Attach while the view/window is valid and before showing it. Register one
   adapter; keep a full owned initial snapshot available without borrowing the
   mutable runtime from an arbitrary callback thread.
2. On activation, supply a complete root/children/focus snapshot. If using the
   wrapper's queued initial-tree request, explicitly handle its placeholder
   period and answer with a full tree. On deactivation stop expensive updates
   if desired, retain identity, fence old work, and send a fresh full tree on
   reactivation. Platform APIs differ; do not assume macOS sends the Unix
   deactivation callback.
3. Publish complete snapshots first. Rebuild all parent children lists on
   removal and the empty root transition. Notify only after the new state is
   queryable and Rust borrows are released; callbacks can reenter queries.
4. On Focus/Press, validate session/epoch, call `resolve_request` with fresh
   same-tree semantics and actual host routes, release borrows, revalidate and
   enter the input owner's route. Press maps to AccessKit Click only if
   executable. The callback acknowledges accepted/rejected routing according
   to the platform contract; it must not claim completion for dropped work.
5. After execution, publish observed focus/state. Tab order is not current
   focus; AX navigation focus is not automatically keyboard/IME focus. A Focus
   route must perform the existing focus, caret, IME and scroll-into-view
   transitions. Handle host window focus independently; use root fallback when
   current semantic focus is absent, stale, disabled or omitted.
6. On close, fence delivery first, detach hooks while the view exists, invalidate
   native elements and pending notifications, then release adapter/view objects
   on their owner thread. Reopening gets a fresh session; no old token survives.

The [winit source](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/winit/src/lib.rs)
requires attachment before first visibility and event forwarding before
application handling. Its direct handlers are platform-thread-dependent.
For synchronous initial-tree delivery use a safe immutable snapshot cache,
not a blocking round trip that can deadlock the UI thread. A mixed handler
can deliver actions/deactivation through the existing event-loop proxy.

| Platform | Thread and integration constraints from current upstream source |
| --- | --- |
| macOS | [Adapter](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/macos/src/adapter.rs) construction and actions are main-thread-bound; view focus updates are separate from semantic focus; returned queued notifications must be raised. [SubclassingAdapter](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/macos/src/subclass.rs) changes the view class and must precede showing, focusing and KVO; this is not a harmless opaque pointer attachment |
| Windows | [Adapter](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/windows/src/adapter.rs) initializes UIA before handling WM_GETOBJECT; actions may come off the HWND owner thread; upstream strongly recommends raising queued UIA events on the window thread, without holding locks needed by a reentrant WM_GETOBJECT handler |
| Unix | [Adapter](https://github.com/AccessKit/accesskit/blob/6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8/adapters/unix/src/adapter.rs) invokes all handlers from another thread; queue to application owner and retain a safe snapshot for activation. Publish inner/outer window bounds and window focus through its API; AT-SPI/D-Bus availability is a live integration gate |
| iOS / Android | UIKit main-thread and Activity/JNI attachment requirements belong to their host owners; target graphs alone establish none of their lifecycle or AT behavior |

## Native macOS alternative

Proposed boundary: a narrow accessibility attachment owned by the future
AppKit view owner, consuming `NativeSnapshot` plus host geometry/focus and
posting owned requests. Keep it separate from the window/input ABI and from
the WGPU renderer. Do not alter the current window or surface probes to
create a substitute application. A main-thread capability makes attachment,
queries, mutation and destruction non-Send/non-Sync; a separate thread-safe
wake/request sender carries no native pointers or runtime borrows.

Apple documents [NSAccessibilityElement for drawn controls](https://developer.apple.com/documentation/appkit/nsaccessibilityelement-swift.class)
and [custom-control protocols and notifications](https://developer.apple.com/library/archive/documentation/Accessibility/Conceptual/AccessibilityMacOSX/ImplementingAccessibilityforCustomControls.html).
An implementation would need these concrete pieces:

- An audited Objective-C element subclass/selector table for role, name,
  parent/children, enabled/focused state, frame, hit test and executable press.
  Bind only the required framework symbols with handwritten FFI; audit BOOL,
  struct returns and selector encodings on arm64 and x86_64, including Intel
  stret rules. Prevent Rust panic/Objective-C exception unwinding across FFI.
- A retained element registry keyed by the existing native IDs. Keep surviving
  objects stable, invalidate omitted/removed elements immediately, prevent
  parent/child/Rust retain cycles, and make retained stale objects harmless.
  Host window/attachment identity must be checked before accessing view state.
- Explicit embedding of the projection's synthetic window root into the
  existing NSWindow/content-view accessibility hierarchy. Avoid exposing a
  second AXWindow for the same real window. Root identity/focus fallback is a
  logical contract; it is not permission to forge an OS window object.
- Point-space conversion from the rendered logical coordinates through UI
  scale, scroll, transforms and clip to view/window/screen space. Use AppKit
  view/window conversions and screen information rather than a global Y flip;
  verify multiple displays and 1×/2× backing. Native hit testing must agree.
- Change notifications for hierarchy, focus, names/state and geometry where
  required. Publish state before notifying, avoid holding runtime borrows and
  coalesce only changes that preserve observable semantics. Host embedding
  must not replace the host's responder chain or accessibility children.

This avoids a new external library, but transfers ABI, lifecycle, role mapping
and notification maintenance to Mikui. It is an architecture candidate only.
AccessKit supplies much of that implementation on compatible shells; it
cannot be made acceptable for the owned macOS boundary by disabling defaults,
renaming a feature, copying only its public types, or silently vendoring its
macOS crate. Both approaches still require the same rendered snapshot and
input-owner handoffs and physical AT acceptance.

## Required acceptance, separate from builds

No VoiceOver, NVDA, Narrator, Orca or TalkBack session was performed here.
Apple's [Accessibility Inspector guidance](https://developer.apple.com/documentation/accessibility/accessibility-inspector)
describes inspection as supplementary evidence. An inspector tree, mapper
test, cargo check or successful window probe cannot establish useful AT.

Before a limited macOS claim, record OS/AT versions, arm64/physical Intel
hardware, display scales, owned/embedded host and exact screen/control
inventory. Exercise reading order and names/roles/enabled state; VoiceOver
navigation and hit test; one real press with exactly one runtime action;
keyboard and accessibility focus/IME handoff; hidden/removed/reused IDs;
empty/multiple roots; scroll/resize/scale/display changes; deactivate/reactivate;
close/reopen and delayed old requests; teardown with client-retained elements.
Capture observed announcements and failures, not just expected output.

The first claim should cover static text, groups and executable buttons only
when those paths are actually attached. Text value/selection/password privacy,
image alternatives, toggle/expanded state, open overlays, table semantics and
virtualization need additional canonical metadata and separate AT evidence.
Do not announce scrolling/editing actions merely because the role exists.
Windows needs actual NVDA/Narrator UIA tests; Unix needs Orca on the declared
X11/Wayland compositor and an accessible D-Bus session; mobile acceptance is
separate. Rosetta does not prove physical Intel AT behavior.

## Exact follow-up in the existing issue

The following is a **local proposed update**, not a posted comment or edited
issue. Proposed title: `feat(native): attach the neutral accessibility projection
to platform adapters and verify assistive technology`.

- [ ] Mark #56 satisfied and #741 shipped; link this report as the dependency
  review. Keep #605 open for attachment and real AT proof.
- [ ] Assign a #605 implementation owner and a native accessibility reviewer.
  Coordinate the view attachment lifetime with #676's owner; retain its no-objc2
  requirement for new owned macOS code.
- [ ] Agree the existing WGPU/input owners' revisioned post-scroll geometry,
  current-focus, host-action and session-fenced request handoffs. Review this
  contract before touching runtime ownership or replacing any focus route.
- [ ] Choose the first macOS boundary: handwritten NSAccessibility attachment,
  initially static text/groups/buttons, with an ABI/lifetime ledger and main-thread
  lifecycle tests on both Darwin architectures. Do not add accesskit_macos under
  the current owner constraint. No AppKit probe modification is part of this step.
- [ ] For compatible Windows/Unix AccessKit work, choose a separately gated
  adapter feature and pinned family. Preserve feature-off/Wasm graphs; select
  raw handles 0.6 and one Unix executor. Resolve the three Unix maintenance
  advisories upstream or obtain an explicit, reviewed project policy decision
  in #605 before dependency promotion; do not add silent ignores.
- [ ] Test successive full updates with a real AccessKit consumer if that mapper
  is chosen: multiple/empty roots, omissions/restoration, generation reuse,
  removal, focus fallback, disabled/custom route gating and metadata changes.
  For handwritten AppKit, test equivalent native hierarchy/object identity.
- [ ] Prove activation/deactivation, event-before-application ordering,
  reentrancy, window/activation fences, close/reopen, retained stale elements,
  geometry conversion, and the actual focus/press host routes.
- [ ] Repeat target dependency/policy checks and declared-MSRV/platform builds
  for the selected production graph. Package the selected licenses/notices.
  Complete the package-aware locked tests/builds/strict Clippy with separated
  showcases and feature legs.
- [ ] Record the physical AT matrix above and publish only the supported scope.
  Close #605 only when its chosen native adapter is attached to the real app
  and that acceptance is recorded. Keep missing text/overlay/platform coverage
  explicit within this issue's follow-up; this report creates no new issue.

## Reproduction and validation

From the repository root, with Cargo, cargo-deny, cargo-audit and Python 3.11+:

```sh
python3 docs/reports/native-a11y-605/vet.py
python3 docs/reports/native-a11y-605/validate.py
```

`vet.py --offline` reproduces against already fetched packages and the local
advisory DB; freshness must then be stated separately. Online mode refreshes
the DB. Both fixtures have independent `[workspace]` sections and checked-in
locks. Each manifest pins one AccessKit family and its optional features.
The minimal `src/main.rs` files give Cargo a binary target for dependency
resolution. Keep the two lockfiles to reproduce exact versions and verify
archive checksums. After initial resolution, Cargo runs with `--locked`.
`vet.py` compares hashes before and after the run to verify that the root
lockfile and policy files stayed unchanged. It reports policy failures in
the summary.

Generated `target/605-vetting/` contains exact commands, full forward/feature
trees, filtered metadata and full policy/audit diagnostics.
Its `summary.json` retains portable package sets, target policy results and
archive provenance. `target/605-validation/` retains host logs and command
results. Validation uses two build jobs, debug info zero in dev/test/release,
and incremental compilation disabled. Primary backend showcases and Python
run separately to preserve the workspace's mutually exclusive feature rules.

All **55 host validation steps passed** on macOS 15.7.3 arm64, Rust/Cargo
1.100.1. The generated command matrix matched the executed commands.
For a new run, inspect `commands.json`, `results.json` and the per-step logs
in `target/605-validation/`.

| Check | Result |
| --- | --- |
| Workspace all-target tests, excluding the three showcases and Python | 3,303 passed, zero failed, two existing profile tests ignored |
| Workspace doctests under the same package boundary | 11 passed, zero failed, eight existing ignored |
| Workspace dev and release builds; strict all-target Clippy | Pass |
| Console, web and native showcases; Python default feature selection, each separately | All-target tests, dev/release builds and strict all-target Clippy pass; Python's default test files execute zero tests |
| WGPU no-default; native-showcase no-default + wgpu | Tests and strict all-target Clippy pass |
| Core/runtime/text/web/console/vector2d/vector2d-wgpu, all features per package | Tests and strict all-target Clippy pass |
| C console/web and facade web/console/wgpu/wgpu+slug/no-default, each separately | Tests and strict all-target Clippy pass |
| WGPU all features, including gpu-tests | Compile-only tests pass; no Vulkan/Lavapipe test execution |
| Formatting and diff whitespace | Pass |

The host run includes all 25 existing `mikui-a11y` tests; it adds no new
projection tests. Native Rust execution does not execute wasm-only browser
tests. No optional Bevy/gamepad feature execution, embedded-interpreter Python
parity, fixture cross-compilation, workspace MSRV build, manual ignored
profile execution or AT session is claimed. Both fixture families' 33 target/
feature selections were checked independently of this host build matrix.
An offline replay reproduced all 66 selected package sets, archive checks and
target policy outcomes; its advisory freshness is inherited from the online
refresh recorded above.
